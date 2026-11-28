//! PR attention: an open PR whose checks fail, whose review asks for
//! changes or leaves threads open, or that conflicts with its base. It rides
//! on the PR watcher's one GraphQL request per repo (see `prune`), and
//! everything here reads the cache it writes, so nothing asks GitHub.

use crate::prune::{MergeCheck, PruneCache};
use crate::repo::{CloneMeta, read_json, state_home, write_json};
use crate::util::now_unix;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Extra fields the PR lookup asks for, on each PR node.
pub const GRAPHQL_FIELDS: &str = "reviewDecision mergeable \
     commits(last: 1) { nodes { commit { statusCheckRollup { contexts(first: 50) { nodes { \
     __typename ... on CheckRun { name conclusion } ... on StatusContext { context state } } } } } } } \
     reviewThreads(first: 50) { nodes { isResolved } }";

/// One thing that needs a person or an agent on the PR.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Reason {
    ChecksFailing { jobs: Vec<String> },
    ChangesRequested,
    UnresolvedThreads { count: u32 },
    Conflicts,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Attention {
    pub reasons: Vec<Reason>,
    /// "CI failing in rust-linux; review requests changes".
    pub summary: String,
}

impl Attention {
    pub fn new(reasons: Vec<Reason>) -> Option<Self> {
        if reasons.is_empty() {
            return None;
        }
        let summary = reasons.iter().map(Reason::text).collect::<Vec<_>>().join("; ");
        Some(Self { reasons, summary })
    }

    /// What "new since last seen" compares. A failing check is tied to the
    /// PR head, so a push that fails again counts as new.
    pub fn keys(&self, head_oid: &str) -> Vec<String> {
        self.reasons
            .iter()
            .map(|r| match r {
                Reason::ChecksFailing { jobs } => format!("ci:{}:{}", short(head_oid), jobs.join(",")),
                Reason::ChangesRequested => "changes".into(),
                Reason::UnresolvedThreads { count } => format!("threads:{count}"),
                Reason::Conflicts => "conflicts".into(),
            })
            .collect()
    }
}

impl Reason {
    pub fn text(&self) -> String {
        match self {
            Reason::ChecksFailing { jobs } if jobs.is_empty() => "CI failing".into(),
            Reason::ChecksFailing { jobs } => {
                let mut shown = jobs.iter().take(3).cloned().collect::<Vec<_>>().join(", ");
                if jobs.len() > 3 {
                    shown.push_str(&format!(" +{}", jobs.len() - 3));
                }
                format!("CI failing in {shown}")
            }
            Reason::ChangesRequested => "review requests changes".into(),
            Reason::UnresolvedThreads { count } => {
                format!(
                    "{count} unresolved review thread{}",
                    if *count == 1 { "" } else { "s" }
                )
            }
            Reason::Conflicts => "merge conflicts".into(),
        }
    }
}

fn short(oid: &str) -> &str {
    &oid[..oid.len().min(12)]
}

/// Attention of one PR node of the GraphQL answer; None when it is not
/// open or nothing is wrong.
pub fn from_graphql(n: &serde_json::Value) -> Option<Attention> {
    if n["state"] != "OPEN" {
        return None;
    }
    let mut reasons = vec![];
    let contexts = n["commits"]["nodes"][0]["commit"]["statusCheckRollup"]["contexts"]["nodes"].as_array();
    let mut jobs: Vec<String> = vec![];
    for c in contexts.into_iter().flatten() {
        let failed = match c["__typename"].as_str() {
            Some("CheckRun") => matches!(
                c["conclusion"].as_str(),
                Some("FAILURE" | "TIMED_OUT" | "ACTION_REQUIRED" | "STARTUP_FAILURE")
            ),
            Some("StatusContext") => matches!(c["state"].as_str(), Some("FAILURE" | "ERROR")),
            _ => false,
        };
        let name = c["name"]
            .as_str()
            .or_else(|| c["context"].as_str())
            .unwrap_or("?");
        if failed && !jobs.iter().any(|j| j == name) {
            jobs.push(name.to_string());
        }
    }
    if !jobs.is_empty() {
        reasons.push(Reason::ChecksFailing { jobs });
    }
    if n["reviewDecision"] == "CHANGES_REQUESTED" {
        reasons.push(Reason::ChangesRequested);
    }
    let open_threads = n["reviewThreads"]["nodes"]
        .as_array()
        .map_or(0, |t| t.iter().filter(|t| t["isResolved"] == false).count()) as u32;
    if open_threads > 0 {
        reasons.push(Reason::UnresolvedThreads { count: open_threads });
    }
    if n["mergeable"] == "CONFLICTING" {
        reasons.push(Reason::Conflicts);
    }
    Attention::new(reasons)
}

/// What the user and each agent were last shown, per clone.
#[derive(Debug, Default, Serialize, Deserialize)]
struct Seen {
    /// "<who>/<clone>" to the keys shown then.
    shown: BTreeMap<String, Vec<String>>,
}

fn seen_path(state: &Path) -> PathBuf {
    state.join("attention-seen.json")
}

/// Whether `keys` hold anything `who` (`you`, `claude`, `pi`) was not shown
/// for `clone`. With `record`, they become what it was shown, so the next
/// call says false until something changes (a reason gone and back is new).
pub fn news(state: &Path, who: &str, clone: &str, keys: &[String], record: bool) -> bool {
    let path = seen_path(state);
    let mut seen: Seen = read_json(&path).ok().flatten().unwrap_or_default();
    let id = format!("{who}/{clone}");
    let old = seen.shown.get(&id).cloned().unwrap_or_default();
    let new = keys.iter().any(|k| !old.contains(k));
    if record && old != keys {
        if keys.is_empty() {
            seen.shown.remove(&id);
        } else {
            seen.shown.insert(id, keys.to_vec());
        }
        let _ = write_json(&path, &seen);
    }
    new
}

/// A check older than this is not told to an agent: without the service
/// the cache can sit for days.
pub const HOOK_MAX_AGE_SECS: u64 = 3600;

/// The clone holding `dir`, with its repo's state folder and last PR check.
#[derive(Debug, Clone)]
pub struct Here {
    pub state: PathBuf,
    pub clone: String,
    pub check: Option<MergeCheck>,
    pub checked_at: u64,
}

/// Finds the clone `dir` is in from clove's state files alone (no git, no
/// config), for hooks that run on every prompt or tool call.
pub fn here(dir: &Path) -> Option<Here> {
    here_in(&state_home(), dir)
}

fn here_in(home: &Path, dir: &Path) -> Option<Here> {
    let dir = dir.canonicalize().ok()?;
    let repos = std::fs::read_dir(home.join("repos")).ok()?;
    for repo in repos.flatten() {
        let state = repo.path();
        let Ok(clones) = std::fs::read_dir(state.join("clones")) else {
            continue;
        };
        for c in clones.flatten() {
            let Ok(Some(m)) = read_json::<CloneMeta>(&c.path().join("meta.json")) else {
                continue;
            };
            if !dir.starts_with(&m.mount) {
                continue;
            }
            let cache: Option<PruneCache> = read_json(&state.join("prune.json")).ok().flatten();
            let checked_at = cache.as_ref().map_or(0, |c| c.checked_at);
            let check = cache.and_then(|c| c.checks.into_iter().find(|k| k.clone == m.name));
            return Some(Here {
                state,
                clone: m.name,
                check,
                checked_at,
            });
        }
    }
    None
}

/// What to tell agent `who` working in `dir`, once per change: None when
/// the clone's PR needs nothing, or nothing changed since it was told.
pub fn tell(dir: &Path, who: &str) -> Option<String> {
    tell_in(&state_home(), dir, who)
}

fn tell_in(home: &Path, dir: &Path, who: &str) -> Option<String> {
    let h = here_in(home, dir)?;
    let fresh = now_unix().saturating_sub(h.checked_at) < HOOK_MAX_AGE_SECS;
    let pr = h.check.as_ref().and_then(|c| c.pr.as_ref()).filter(|_| fresh);
    let att = pr.and_then(|p| p.attention.as_ref());
    let keys = match (pr, att) {
        (Some(p), Some(a)) => a.keys(&p.head_oid),
        _ => vec![],
    };
    if !news(&h.state, who, &h.clone, &keys, true) {
        return None;
    }
    let (pr, att) = (pr?, att?);
    Some(message(pr.number, att))
}

/// The line an agent gets.
pub fn message(number: u32, a: &Attention) -> String {
    format!(
        "clove: PR #{number} for this clone needs attention: {}. `clove prs --json` has the details.",
        a.summary
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn node(extra: serde_json::Value) -> serde_json::Value {
        let mut n = json!({"number": 42, "state": "OPEN", "headRefOid": "abc123", "title": "t", "url": "u"});
        for (k, v) in extra.as_object().unwrap() {
            n[k] = v.clone();
        }
        n
    }

    #[test]
    fn classifies_checks_reviews_threads_and_conflicts() {
        let n = node(json!({
            "reviewDecision": "CHANGES_REQUESTED",
            "mergeable": "CONFLICTING",
            "commits": {"nodes": [{"commit": {"statusCheckRollup": {"contexts": {"nodes": [
                {"__typename": "CheckRun", "name": "rust-linux", "conclusion": "FAILURE"},
                {"__typename": "CheckRun", "name": "rust-linux", "conclusion": "FAILURE"},
                {"__typename": "CheckRun", "name": "lint", "conclusion": "SUCCESS"},
                {"__typename": "CheckRun", "name": "slow", "conclusion": null},
                {"__typename": "CheckRun", "name": "old", "conclusion": "CANCELLED"},
                {"__typename": "StatusContext", "context": "buildkite/mono", "state": "ERROR"}
            ]}}}}]},
            "reviewThreads": {"nodes": [{"isResolved": false}, {"isResolved": true}, {"isResolved": false}]}
        }));
        let a = from_graphql(&n).unwrap();
        assert_eq!(
            a.reasons,
            vec![
                Reason::ChecksFailing {
                    jobs: vec!["rust-linux".into(), "buildkite/mono".into()]
                },
                Reason::ChangesRequested,
                Reason::UnresolvedThreads { count: 2 },
                Reason::Conflicts,
            ]
        );
        assert_eq!(
            a.summary,
            "CI failing in rust-linux, buildkite/mono; review requests changes; 2 unresolved review threads; merge conflicts"
        );
    }

    #[test]
    fn green_merged_and_old_cache_shapes_need_nothing() {
        let green = node(json!({
            "reviewDecision": "APPROVED",
            "mergeable": "MERGEABLE",
            "commits": {"nodes": [{"commit": {"statusCheckRollup": {"contexts": {"nodes": [
                {"__typename": "CheckRun", "name": "ci", "conclusion": "SUCCESS"}
            ]}}}}]},
            "reviewThreads": {"nodes": [{"isResolved": true}]}
        }));
        assert_eq!(from_graphql(&green), None);
        let mut merged = node(json!({"mergeable": "CONFLICTING"}));
        merged["state"] = json!("MERGED");
        assert_eq!(from_graphql(&merged), None);
        // No rollup yet (no CI), unknown mergeability.
        assert_eq!(
            from_graphql(&node(
                json!({"mergeable": "UNKNOWN", "commits": {"nodes": [{"commit": {"statusCheckRollup": null}}]}})
            )),
            None
        );
    }

    #[test]
    fn many_jobs_are_cut_in_the_summary() {
        let a = Attention::new(vec![Reason::ChecksFailing {
            jobs: ["a", "b", "c", "d", "e"].map(String::from).to_vec(),
        }])
        .unwrap();
        assert_eq!(a.summary, "CI failing in a, b, c +2");
    }

    /// A state home with one repo, one clone mounted at `<tmp>/mnt/c`, and
    /// a PR check made `age` seconds ago.
    fn home_with(pr: Option<crate::Pr>, age: u64) -> (tempfile::TempDir, PathBuf) {
        let t = tempfile::tempdir().unwrap();
        let mount = t.path().join("mnt").join("c");
        std::fs::create_dir_all(mount.join("repo").join("src")).unwrap();
        let mount = mount.canonicalize().unwrap();
        let state = t.path().join("home").join("repos").join("repo-1");
        let meta = json!({"name": "c", "branch": "feat/x", "path": mount.join("repo"), "mount": mount,
            "base": "origin/main", "golden_commit": "g", "golden_generation": 1, "created_at": 1, "timings": []});
        write_json(&state.join("clones").join("c").join("meta.json"), &meta).unwrap();
        let check = MergeCheck {
            clone: "c".into(),
            branch: Some("feat/x".into()),
            head: Some("abc".into()),
            pr,
            verdict: crate::Verdict::Keep,
            reason: "PR #42 open".into(),
            own_bytes: 0,
        };
        let cache = PruneCache {
            checked_at: now_unix() - age,
            checks: vec![check],
            worktrees: vec![],
        };
        write_json(&state.join("prune.json"), &cache).unwrap();
        (t, mount)
    }

    fn open_pr(reasons: Vec<Reason>, head: &str) -> crate::Pr {
        crate::Pr {
            number: 42,
            state: crate::PrState::Open,
            head_oid: head.into(),
            title: "t".into(),
            url: "u".into(),
            attention: Attention::new(reasons),
        }
    }

    #[test]
    fn hook_tells_once_per_change_from_the_cache() {
        let ci = Reason::ChecksFailing {
            jobs: vec!["rust-linux".into()],
        };
        let (t, mount) = home_with(
            Some(open_pr(vec![ci.clone(), Reason::ChangesRequested], "abc")),
            10,
        );
        let home = t.path().join("home");
        let inside = mount.join("repo").join("src");
        assert_eq!(
            tell_in(&home, &inside, "claude").as_deref(),
            Some(
                "clove: PR #42 for this clone needs attention: CI failing in rust-linux; review requests changes. `clove prs --json` has the details."
            )
        );
        // Every later prompt or tool call: quiet until something changes.
        assert_eq!(tell_in(&home, &inside, "claude"), None);
        assert_eq!(tell_in(&home, &mount, "claude"), None);
        // Pi has not been told.
        assert!(tell_in(&home, &inside, "pi").is_some());
        // Outside any clone: nothing.
        assert_eq!(tell_in(&home, t.path(), "claude"), None);

        // A new push fails again: new.
        let (t2, mount2) = home_with(Some(open_pr(vec![ci.clone()], "def")), 10);
        let home2 = t2.path().join("home");
        news(
            &home2.join("repos").join("repo-1"),
            "claude",
            "c",
            &["ci:abc:rust-linux".into()],
            true,
        );
        assert!(tell_in(&home2, &mount2, "claude").is_some());
    }

    #[test]
    fn hook_ignores_a_stale_cache_and_a_green_pr() {
        let ci = Reason::ChecksFailing { jobs: vec![] };
        let (t, mount) = home_with(Some(open_pr(vec![ci], "abc")), HOOK_MAX_AGE_SECS + 5);
        assert_eq!(tell_in(&t.path().join("home"), &mount, "claude"), None);
        let (t, mount) = home_with(Some(open_pr(vec![], "abc")), 10);
        assert_eq!(tell_in(&t.path().join("home"), &mount, "claude"), None);
        let (t, mount) = home_with(None, 10);
        assert_eq!(tell_in(&t.path().join("home"), &mount, "claude"), None);
    }

    #[test]
    fn news_only_on_change_and_per_viewer() {
        let dir = tempfile::tempdir().unwrap();
        let s = dir.path();
        let k1 = vec!["ci:abc:x".to_string()];
        assert!(news(s, "claude", "c", &k1, true));
        assert!(!news(s, "claude", "c", &k1, true));
        // Another viewer, or another clone, has its own record.
        assert!(news(s, "you", "c", &k1, false));
        assert!(news(s, "claude", "d", &k1, false));
        // A reason added is new; one taken away is not.
        let k2 = vec!["ci:abc:x".to_string(), "conflicts".to_string()];
        assert!(news(s, "claude", "c", &k2, true));
        assert!(!news(s, "claude", "c", &k1, true));
        // Gone, then back: new again.
        assert!(!news(s, "claude", "c", &[], true));
        assert!(news(s, "claude", "c", &k1, true));
    }
}
