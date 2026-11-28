use crate::util::{output, run};
use anyhow::Result;
use std::path::{Path, PathBuf};
use std::process::Command;

/// The git binary to run. On macOS, `/usr/bin/git` is a launcher that asks
/// xcrun for the developer directory on every call: ~8 ms of a ~12 ms git
/// call, and `clove new` makes dozens. Its exec path holds the real binary,
/// so ask once and run that. Any other git (Homebrew, nix) runs as found.
pub(crate) fn bin() -> &'static Path {
    static BIN: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    BIN.get_or_init(|| resolve_bin().unwrap_or_else(|| PathBuf::from("git")))
}

fn resolve_bin() -> Option<PathBuf> {
    if !cfg!(target_os = "macos") {
        return None;
    }
    let first = std::env::split_paths(&std::env::var_os("PATH")?)
        .map(|d| d.join("git"))
        .find(|p| p.is_file())?;
    if first != Path::new("/usr/bin/git") {
        return None;
    }
    let out = Command::new(&first).arg("--exec-path").output().ok()?;
    let dir = String::from_utf8(out.stdout).ok()?;
    let real = Path::new(dir.trim()).join("git").canonicalize().ok()?;
    real.is_file().then_some(real)
}

/// `git -C <dir>` with locale and pager pinned so output is parseable.
pub fn cmd(dir: &Path) -> Command {
    let mut c = Command::new(bin());
    // Preloading stats the index from up to 20 threads; on APFS they contend
    // in the kernel and a status costs ~10x the CPU for the same wall time.
    // A repo with core.fsmonitor on would start a daemon in every clone
    // clove looks at; it holds the volume open, so the clone can't go.
    c.args(["-c", "core.preloadIndex=false", "-c", "core.fsmonitor=false"]);
    c.arg("-C").arg(dir);
    c.env("LC_ALL", "C").env("GIT_TERMINAL_PROMPT", "0");
    c
}

pub fn out(dir: &Path, args: &[&str]) -> Result<String> {
    run(cmd(dir).args(args))
}

pub(crate) fn ok(dir: &Path, args: &[&str]) -> bool {
    cmd(dir)
        .args(args)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

pub fn run_ok(dir: &Path, args: &[&str]) -> Result<()> {
    output(cmd(dir).args(args)).map(|_| ())
}

/// Absolute path of the shared `.git` directory for any worktree of a repo.
pub(crate) fn common_dir(dir: &Path) -> Result<PathBuf> {
    let s = out(dir, &["rev-parse", "--path-format=absolute", "--git-common-dir"])?;
    Ok(PathBuf::from(s))
}

pub(crate) fn head_commit(dir: &Path) -> Result<String> {
    out(dir, &["rev-parse", "HEAD"])
}

/// The commit a revision names, or None when it names none.
pub(crate) fn commit_of(dir: &Path, rev: &str) -> Option<String> {
    out(
        dir,
        &["rev-parse", "--verify", "--quiet", &format!("{rev}^{{commit}}")],
    )
    .ok()
}

/// Whether anything under any of `paths` differs between two commits: one
/// git call that lets the per-path checks after it be skipped. Same commit,
/// no call at all.
pub(crate) fn any_changed(dir: &Path, a: &str, b: &str, paths: &[&str]) -> bool {
    if paths.is_empty() {
        return false;
    }
    // Pathspec magic (`:!docs`, `:(glob)…`) from one step would apply to every
    // other step's paths here: say "changed" and let the per-path checks decide.
    if paths.iter().any(|p| p.starts_with(':')) {
        return true;
    }
    let mut args = vec!["diff", "--quiet", a, b, "--"];
    args.extend(paths);
    !ok(dir, &args)
}

/// Whether the repo runs a hook by this name (core.hooksPath respected).
pub(crate) fn has_hook(dir: &Path, name: &str) -> bool {
    use std::os::unix::fs::PermissionsExt;
    out(dir, &["rev-parse", "--git-path", &format!("hooks/{name}")])
        .ok()
        .map(|p| dir.join(p))
        .and_then(|p| p.metadata().ok())
        .is_some_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

pub(crate) fn current_branch(dir: &Path) -> Option<String> {
    out(dir, &["symbolic-ref", "--quiet", "--short", "HEAD"]).ok()
}

pub(crate) fn ref_exists(dir: &Path, r: &str) -> bool {
    ok(
        dir,
        &["rev-parse", "--verify", "--quiet", &format!("{r}^{{commit}}")],
    )
}

pub(crate) fn has_remote(dir: &Path, remote: &str) -> bool {
    ok(dir, &["remote", "get-url", remote])
}

/// `origin/main` style default base: the remote's HEAD, else the main worktree's branch.
pub(crate) fn default_base(dir: &Path) -> String {
    use crate::memo::Dep;
    let g = dir.join(".git");
    let deps = [
        Dep::file(g.join("refs/remotes/origin/HEAD")),
        Dep::git_ref(&g, "origin/main"),
        Dep::git_ref(&g, "origin/master"),
        Dep::git_ref(&g, "HEAD"),
    ];
    crate::memo::get(&format!("default-base:{}", dir.display()), &deps, || {
        find_default_base(dir)
    })
}

fn find_default_base(dir: &Path) -> String {
    if let Ok(r) = out(
        dir,
        &["symbolic-ref", "--quiet", "--short", "refs/remotes/origin/HEAD"],
    ) {
        return r;
    }
    for b in ["origin/main", "origin/master"] {
        if ref_exists(dir, b) {
            return b.to_string();
        }
    }
    current_branch(dir).unwrap_or_else(|| "HEAD".into())
}

pub(crate) fn is_dirty(dir: &Path) -> Result<bool> {
    Ok(!out(dir, &["status", "--porcelain", "--untracked-files=normal"])?.is_empty())
}

pub(crate) fn count_commits(dir: &Path, range: &str) -> Option<u32> {
    out(dir, &["rev-list", "--count", range]).ok()?.parse().ok()
}

/// Splits `origin/main` into (`origin`, `main`) when the prefix is a remote.
pub(crate) fn split_remote_ref(dir: &Path, r: &str) -> Option<(String, String)> {
    let (remote, branch) = r.split_once('/')?;
    has_remote(dir, remote).then(|| (remote.to_string(), branch.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repo() -> tempfile::TempDir {
        let t = tempfile::tempdir().unwrap();
        let d = t.path();
        run_ok(d, &["init", "--quiet", "--initial-branch=main"]).unwrap();
        std::fs::create_dir_all(d.join("a/docs")).unwrap();
        std::fs::write(d.join("a/x"), "1").unwrap();
        std::fs::write(d.join("a/docs/y"), "1").unwrap();
        let commit = |msg: &str| {
            run_ok(d, &["add", "-A"]).unwrap();
            run_ok(
                d,
                &[
                    "-c",
                    "user.name=t",
                    "-c",
                    "user.email=t@t",
                    "-c",
                    "commit.gpgsign=false",
                    "commit",
                    "-qm",
                    msg,
                ],
            )
            .unwrap();
        };
        commit("one");
        std::fs::write(d.join("a/docs/y"), "2").unwrap();
        commit("two");
        t
    }

    #[test]
    fn any_changed_sees_one_diff_and_stands_aside_for_magic() {
        let t = repo();
        let d = t.path();
        assert!(any_changed(d, "HEAD~1", "HEAD", &["a"]));
        assert!(!any_changed(d, "HEAD~1", "HEAD", &["a/x"]));
        assert!(!any_changed(d, "HEAD", "HEAD", &["a"]), "same commit");
        assert!(!any_changed(d, "HEAD~1", "HEAD", &[]));
        // One step's exclusion must not hide another step's change.
        assert!(any_changed(d, "HEAD~1", "HEAD", &["a/x", ":!a/docs", "a/docs/y"]));
    }

    #[test]
    fn has_hook_needs_an_executable_and_follows_hooks_path() {
        use std::os::unix::fs::PermissionsExt;
        let t = repo();
        let d = t.path();
        assert!(!has_hook(d, "post-checkout"));
        let hook = d.join(".git/hooks/post-checkout");
        std::fs::write(&hook, "#!/bin/sh\n").unwrap();
        assert!(!has_hook(d, "post-checkout"), "not executable");
        std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(has_hook(d, "post-checkout"));
        run_ok(d, &["config", "core.hooksPath", "elsewhere"]).unwrap();
        assert!(!has_hook(d, "post-checkout"), "core.hooksPath moves it");
    }
}
