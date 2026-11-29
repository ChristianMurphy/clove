use super::*;
use crate::events::Silent;
use crate::repo::{CloneMeta, Clove, write_json};

/// A repo with state in a temp dir and no golden image, so nothing mounts.
fn scratch() -> (tempfile::TempDir, Clove) {
    let temp = tempfile::tempdir().unwrap();
    let mut c = Clove::open(temp.path()).unwrap();
    c.state = temp.path().join("state");
    c.config.clone_root = temp.path().join("mounts");
    (temp, c)
}

/// A clone's records, with a file in its worktree, as an unmounted clone
/// leaves them. `registered`: its git admin dir exists.
fn unmounted_clone(c: &Clove, name: &str, registered: bool) {
    let wt = c.clone_worktree(name);
    std::fs::create_dir_all(&wt).unwrap();
    std::fs::write(wt.join("work.txt"), "uncommitted").unwrap();
    if registered {
        std::fs::create_dir_all(c.clone_admin(name)).unwrap();
    }
    let meta = CloneMeta {
        name: name.into(),
        branch: Some(name.into()),
        path: wt,
        mount: c.clone_mount(name),
        base: "origin/main".into(),
        golden_commit: String::new(),
        golden_generation: 1,
        created_at: 1,
        timings: vec![],
        total_ms: 0.0,
        failed_steps: vec![],
        setup_commit: None,
        forked_from: None,
        past: vec![],
        made_by: vec![],
    };
    write_json(&c.clone_dir(name).join("meta.json"), &meta).unwrap();
}

#[test]
fn rm_refuses_an_unmounted_clone_it_cannot_inspect() {
    let (_t, c) = scratch();
    unmounted_clone(&c, "parked", true);
    let err = c
        .remove("parked", &RemoveOptions::default(), &Silent)
        .unwrap_err();
    assert!(format!("{err:#}").contains("cannot safely inspect"), "{err:#}");
    let err = c
        .remove_or_defer("parked", &RemoveOptions::default(), &Silent)
        .unwrap_err();
    assert!(format!("{err:#}").contains("cannot safely inspect"), "{err:#}");
    assert!(c.clone_meta("parked").unwrap().is_some());
}

#[test]
fn gc_leaves_a_clone_being_created_alone() {
    let (_t, c) = scratch();
    let creating = {
        let _lock = c.lock().unwrap();
        [
            c.reserve_clone("plain", None).unwrap(),
            c.reserve_clone("requested", Some("req-1")).unwrap(),
        ]
    };
    // What `new` has made by the time it mounts and registers the clone.
    for name in ["plain", "requested"] {
        std::fs::create_dir_all(c.clone_mount(name)).unwrap();
        std::fs::create_dir_all(c.clone_admin(name)).unwrap();
    }
    let plan = c.gc(true).unwrap();
    for name in ["plain", "requested"] {
        assert!(!plan.iter().any(|a| a.contains(name)), "{plan:?}");
        assert!(c.clone_dir(name).is_dir());
        assert!(c.clone_mount(name).is_dir());
        assert!(c.clone_admin(name).is_dir());
    }
    // Its creator died: the slot is a leftover.
    drop(creating);
    let plan = c.gc(true).unwrap();
    for name in ["plain", "requested"] {
        assert!(
            plan.iter()
                .any(|a| a == &format!("remove half-created clone {name}")),
            "{plan:?}"
        );
        assert!(!c.clone_dir(name).exists());
        assert!(!c.clone_mount(name).exists());
        assert!(!c.clone_admin(name).exists());
    }
}

#[test]
fn gc_keeps_an_unregistered_clone_it_cannot_inspect() {
    let (_t, c) = scratch();
    unmounted_clone(&c, "orphan", false);
    let actions = c.gc(true).unwrap();
    assert!(
        actions.iter().any(|a| a.starts_with("kept clone orphan: ")),
        "{actions:?}"
    );
    assert!(c.clone_meta("orphan").unwrap().is_some());
    assert!(c.clone_worktree("orphan").join("work.txt").exists());
}

#[test]
fn abort_clone_by_request_only_rolls_back_its_own_reservation() {
    use crate::{events::Silent, history::By};

    let temp = tempfile::tempdir().unwrap();
    let mut c = Clove::open(temp.path()).unwrap();
    c.state = temp.path().join("state");
    c.config.clone_root = temp.path().join("mounts");
    {
        let _lock = c.lock().unwrap();
        c.reserve_clone("interrupted", Some("cancel-me")).unwrap();
        c.reserve_clone("conflict", Some("conflicting-admin")).unwrap();
        c.reserve_clone("other", Some("leave-me")).unwrap();
        c.reserve_clone("legacy", None).unwrap();
        assert!(c.reserve_clone("other", Some("collision")).is_err());
        std::fs::create_dir(c.request_staging("pre-publish").unwrap()).unwrap();
    }
    for name in ["interrupted", "conflict", "other", "legacy"] {
        std::fs::create_dir_all(c.clone_mount(name)).unwrap();
        std::fs::create_dir_all(c.clone_admin(name)).unwrap();
    }
    std::fs::write(
        c.clone_admin("interrupted").join("gitdir"),
        c.clone_worktree("interrupted")
            .join(".git")
            .as_os_str()
            .as_encoded_bytes(),
    )
    .unwrap();
    let unrelated = c.clone_admin("conflict").join("gitdir");
    let unrelated_gitfile = temp.path().join("plain-worktree/.git");
    std::fs::write(&unrelated, unrelated_gitfile.as_os_str().as_encoded_bytes()).unwrap();
    let err = c
        .write_admin(
            "clove-conflict",
            &c.clone_worktree("conflict"),
            temp.path(),
            "test",
        )
        .unwrap_err();
    assert!(err.to_string().contains("create Git registration"));

    assert!(c.clone_meta("interrupted").unwrap().is_none());
    c.abort_clone_by_request("cancel-me", By::OpencodeHook, &Silent)
        .unwrap();
    assert!(!c.clone_dir("interrupted").exists());
    assert!(!c.clone_admin("interrupted").exists());
    assert!(!c.clone_mount("interrupted").exists());
    c.abort_clone_by_request("conflicting-admin", By::OpencodeHook, &Silent)
        .unwrap();
    assert!(!c.clone_dir("conflict").exists());
    assert_eq!(
        std::fs::read(unrelated).unwrap(),
        unrelated_gitfile.as_os_str().as_encoded_bytes()
    );
    c.abort_clone_by_request("pre-publish", By::OpencodeHook, &Silent)
        .unwrap();
    assert!(!c.request_staging("pre-publish").unwrap().exists());
    c.abort_clone_by_request("collision", By::OpencodeHook, &Silent)
        .unwrap();
    assert_eq!(
        std::fs::read(c.clone_dir("other").join(".request")).unwrap(),
        b"leave-me"
    );
    for name in ["other", "legacy"] {
        assert!(c.clone_dir(name).is_dir());
        assert!(c.clone_admin(name).is_dir());
        assert!(c.clone_mount(name).is_dir());
    }
}
