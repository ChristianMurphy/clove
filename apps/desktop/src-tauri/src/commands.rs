//! Tauri commands. Every call that touches disk or git runs on the blocking
//! pool so the webview never waits on the main thread.

use crate::ops::block;
use clove_core::doctor::{self, Check};
use clove_core::settings::{self, FieldState, Layer};
use clove_core::{CloneInfo, Clove, Config, Freshness, MergeCheck, OtherWorktree, RepoStatus, known_repos};
use serde::Serialize;
use std::path::PathBuf;
use std::process::Command;

pub type CmdResult<T> = Result<T, CmdError>;

/// An error as the webview gets it. `kind` names a refusal the UI acts on
/// (`busy`, `in_use`) and `users` who holds the clone; None for the rest.
#[derive(Debug, Clone, Serialize)]
pub struct CmdError {
    pub kind: Option<&'static str>,
    pub message: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub users: Vec<String>,
}

impl From<anyhow::Error> for CmdError {
    fn from(e: anyhow::Error) -> Self {
        let refusal = clove_core::Refusal::of(&e);
        Self {
            kind: refusal.map(|r| r.kind()),
            message: format!("{e:#}"),
            users: refusal.map(|r| r.users()).unwrap_or_default(),
        }
    }
}

impl From<String> for CmdError {
    fn from(message: String) -> Self {
        Self {
            kind: None,
            message,
            users: vec![],
        }
    }
}

pub fn err(e: anyhow::Error) -> CmdError {
    e.into()
}

#[derive(Serialize)]
pub struct RepoSummary {
    pub id: String,
    pub name: String,
    pub root: PathBuf,
    pub clones: usize,
    pub mounted: usize,
    pub generation: Option<u32>,
    pub behind: Option<u32>,
    /// A new clone would rerun a step, or past the age/commit safety net.
    pub stale: bool,
    pub refreshing: bool,
    /// Clones the last PR check found merged and clean.
    pub prunable: usize,
    pub error: Option<String>,
}

/// A known repo without asking git: enough to draw the sidebar and a repo's
/// page while `repos` works out the rest.
#[derive(Serialize)]
pub struct RepoRef {
    pub id: String,
    pub name: String,
    pub root: PathBuf,
}

#[tauri::command]
pub async fn repo_list() -> CmdResult<Vec<RepoRef>> {
    block(|| {
        Ok(known_repos()
            .into_iter()
            .map(|r| {
                // Same root, name and id as `Clove::open`, which `repos` uses.
                let root = r.root.canonicalize().unwrap_or(r.root);
                let name = root
                    .file_name()
                    .map_or(r.name, |n| n.to_string_lossy().to_string());
                RepoRef {
                    id: clove_core::repo::repo_id(&root, &name),
                    name,
                    root,
                }
            })
            .collect())
    })
    .await
}

/// Saves the order every surface lists repos in: `roots` first, the rest after.
#[tauri::command]
pub async fn set_repo_order(roots: Vec<PathBuf>) -> CmdResult<()> {
    block(move || clove_core::repo_order::set(&roots).map(|_| ())).await
}

/// One thread per repo: each costs a few git calls, and a cold disk made
/// them add up to seconds at startup.
#[tauri::command]
pub async fn repos() -> CmdResult<Vec<RepoSummary>> {
    block(|| {
        let known = known_repos();
        Ok(std::thread::scope(|s| {
            let handles: Vec<_> = known
                .into_iter()
                .map(|r| s.spawn(move || repo_summary(r)))
                .collect();
            handles
                .into_iter()
                .map(|h| h.join().expect("repo summary thread panicked"))
                .collect()
        }))
    })
    .await
}

/// What `status()` would report for the sidebar, without its disk usage
/// figures and per-clone info, which the list does not show.
fn repo_summary(r: clove_core::RepoRecord) -> RepoSummary {
    let id = clove_core::repo::repo_id(&r.root, &r.name);
    let read = |c: &Clove| -> anyhow::Result<(Option<u32>, Option<u32>)> {
        c.record()?;
        // `status()` fails on a clone without metadata; so does this.
        for n in c.clone_names()? {
            if c.clone_meta(&n)?.is_none() {
                return Err(c.no_clone(&n));
            }
        }
        c.freshness()?;
        let Some(meta) = c.golden_meta()? else {
            return Ok((None, None));
        };
        let behind = c.golden_behind(&meta);
        Ok((Some(meta.generation), behind))
    };
    match Clove::open(&r.root).and_then(|c| Ok((read(&c)?, c.summary(), c))) {
        Ok(((generation, behind), sum, c)) => RepoSummary {
            id: c.id,
            name: c.name,
            root: c.root,
            clones: sum.clones,
            mounted: sum.mounted,
            generation,
            behind,
            stale: sum.stale,
            refreshing: sum.refreshing,
            prunable: sum.prunable,
            error: None,
        },
        Err(e) => RepoSummary {
            id,
            name: r.name,
            root: r.root,
            clones: 0,
            mounted: 0,
            generation: None,
            behind: None,
            stale: false,
            refreshing: false,
            prunable: 0,
            error: Some(format!("{e:#}")),
        },
    }
}

/// Drops remembered git answers: a manual refresh asks git again.
#[tauri::command]
pub fn forget_cache() {
    clove_core::memo::clear();
}

#[tauri::command]
pub async fn repo_status(root: PathBuf) -> CmdResult<RepoStatus> {
    block(move || Clove::open(&root)?.status()).await
}

#[tauri::command]
pub async fn clones(root: PathBuf, status: bool) -> CmdResult<Vec<CloneInfo>> {
    block(move || Clove::open(&root)?.list(status)).await
}

/// The repo's plain git worktrees: not the main checkout, clones or golden.
#[tauri::command]
pub async fn worktrees(root: PathBuf, status: bool) -> CmdResult<Vec<OtherWorktree>> {
    block(move || Clove::open(&root)?.other_worktrees(status)).await
}

#[derive(Serialize)]
pub struct Refs {
    pub base: String,
    pub refs: Vec<clove_core::GitRef>,
}

/// Branches, remote branches and tags, newest first, for autocomplete.
#[tauri::command]
pub async fn refs(root: PathBuf) -> CmdResult<Refs> {
    block(move || {
        let c = Clove::open(&root)?;
        let refs = c.refs(Some(400))?;
        Ok(Refs {
            base: c.config.base.clone(),
            refs,
        })
    })
    .await
}

#[tauri::command]
pub async fn doctor_machine() -> CmdResult<Vec<Check>> {
    block(|| Ok(doctor::machine())).await
}

#[tauri::command]
pub async fn doctor_repo(root: PathBuf) -> CmdResult<Vec<Check>> {
    block(move || Ok(doctor::repo(&Clove::open(&root)?))).await
}

#[tauri::command]
pub async fn gc(root: PathBuf, apply: bool) -> CmdResult<Vec<String>> {
    block(move || Clove::open(&root)?.gc(apply)).await
}

#[tauri::command]
pub async fn mount_clone(root: PathBuf, name: String) -> CmdResult<PathBuf> {
    block(move || Clove::open(&root)?.mount(&name)).await
}

#[tauri::command]
pub async fn unmount_clone(root: PathBuf, name: String, force: bool) -> CmdResult<()> {
    block(move || Clove::open(&root)?.unmount(&name, force)).await
}

/// Renames a clone (`clove rename`). The branch follows unless `keep_branch`;
/// refuses while processes use the clone unless `force`.
#[tauri::command]
pub async fn rename_clone(
    root: PathBuf,
    name: String,
    new_name: String,
    keep_branch: bool,
    force: bool,
) -> CmdResult<clove_core::Renamed> {
    block(move || {
        let opts = clove_core::RenameOptions {
            branch: if keep_branch {
                clove_core::BranchChoice::Keep
            } else {
                clove_core::BranchChoice::Auto
            },
            force,
            ignore_pids: vec![],
        };
        Clove::open(&root)?.rename(&name, &new_name, &opts, &clove_core::Silent)
    })
    .await
}

#[derive(Serialize)]
pub struct Discovered {
    pub root: PathBuf,
    pub name: String,
    pub initialized: bool,
    pub base: String,
    pub steps: Vec<String>,
}

/// Resolves a folder the user picked to its repository, without changing anything.
#[tauri::command]
pub async fn discover(dir: PathBuf) -> CmdResult<Discovered> {
    block(move || {
        let c = Clove::discover(&dir)?;
        Ok(Discovered {
            initialized: c.record()?.is_some(),
            base: c.config.base.clone(),
            steps: c.config.steps.iter().map(|s| s.name.clone()).collect(),
            root: c.root,
            name: c.name,
        })
    })
    .await
}

/// Git repos clove doesn't manage yet, found in the usual code folders.
#[tauri::command]
pub async fn repo_candidates() -> CmdResult<Vec<clove_core::RepoCandidate>> {
    block(|| Ok(clove_core::candidates::find())).await
}

/// What `init` would do for the repo containing `dir`, without changing anything.
#[tauri::command]
pub async fn init_preview(dir: PathBuf) -> CmdResult<clove_core::InitPreview> {
    let dir = match dir.strip_prefix("~") {
        Ok(rest) => clove_core::util::home().join(rest),
        Err(_) => dir,
    };
    block(move || clove_core::preview::init_preview(&dir)).await
}

#[tauri::command]
pub async fn installed_apps() -> CmdResult<Vec<String>> {
    block(|| Ok(clove_core::open_with::installed())).await
}

/// Opens a web link in the default browser. Only http(s): links come from
/// agent logs, so other schemes (file:, app handlers) are refused.
#[tauri::command]
pub async fn open_url(url: String) -> CmdResult<()> {
    block(move || {
        let lower = url.to_ascii_lowercase();
        if !(lower.starts_with("https://") || lower.starts_with("http://")) {
            anyhow::bail!("not a web link: {url}");
        }
        let opener = if cfg!(target_os = "macos") {
            "open"
        } else {
            "xdg-open"
        };
        clove_core::util::output(Command::new(opener).arg(&url))?;
        Ok(())
    })
    .await
}

/// Opens a folder in an editor, a terminal, or the file manager (`finder`).
#[tauri::command]
pub async fn open_in(path: PathBuf, app: String) -> CmdResult<()> {
    block(move || clove_core::open_with::open(&path, &app)).await
}

/// Opens the user's terminal in a clone stopped on conflicts, with the
/// resolver (`update.resolver`) started there with clove's prompt. Runs
/// through the login shell, so the resolver is found on the user's PATH.
#[tauri::command]
pub async fn resolve_in_terminal(root: PathBuf, name: String, terminal: String) -> CmdResult<()> {
    block(move || {
        let c = Clove::open(&root)?;
        let resolver = c
            .config
            .update
            .resolver
            .clone()
            .ok_or_else(|| anyhow::anyhow!("update.resolver is off"))?;
        let prompt = c.resolve_prompt(&name)?;
        let wt = c.info(&name, false)?.path;
        let dir = std::env::temp_dir().join(format!("clove-resolve-{}", std::process::id()));
        std::fs::create_dir_all(&dir)?;
        let prompt_file = dir.join(format!("{name}.prompt"));
        std::fs::write(&prompt_file, prompt)?;
        let q = |p: &std::path::Path| format!("'{}'", p.to_string_lossy().replace('\'', r"'\''"));
        let script = dir.join(format!("{name}.command"));
        std::fs::write(
            &script,
            format!(
                "#!/bin/sh\ncd {} || exit 1\nexec \"${{SHELL:-{}}}\" -ilc '{} \"$(cat \"$0\")\"' {}\n",
                q(&wt),
                if cfg!(target_os = "macos") {
                    "/bin/zsh"
                } else {
                    "/bin/sh"
                },
                resolver.replace('\'', r"'\''"),
                q(&prompt_file)
            ),
        )?;
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755))?;
        clove_core::open_with::run_in_terminal(&terminal, &wt, &script)
    })
    .await
}

#[cfg(target_os = "macos")]
#[tauri::command]
pub async fn copy_text(text: String) -> CmdResult<()> {
    block(move || {
        use std::io::Write;
        let mut child = Command::new("pbcopy")
            .stdin(std::process::Stdio::piped())
            .spawn()?;
        child
            .stdin
            .take()
            .ok_or_else(|| anyhow::anyhow!("pbcopy stdin"))?
            .write_all(text.as_bytes())?;
        child.wait()?;
        Ok(())
    })
    .await
}

/// Linux has no one clipboard command (X11 or Wayland), so the app holds the
/// clipboard itself, which works under both.
#[cfg(not(target_os = "macos"))]
#[tauri::command]
pub fn copy_text(app: tauri::AppHandle, text: String) -> CmdResult<()> {
    use tauri_plugin_clipboard_manager::ClipboardExt;
    Ok(app.clipboard().write_text(text).map_err(|e| e.to_string())?)
}

#[derive(Serialize)]
pub struct ConfigLayer {
    pub label: &'static str,
    pub path: PathBuf,
    pub exists: bool,
}

#[derive(Serialize)]
pub struct RepoConfig {
    pub config: Config,
    /// Lowest precedence first: all repos, team, you for this repo.
    pub layers: Vec<ConfigLayer>,
    /// Files copied into clones (configured, or detected when `config.copy` is null).
    pub copy: Vec<String>,
    pub freshness: Option<Freshness>,
    /// clove's state folder on this machine.
    pub state_home: PathBuf,
    /// Every editable setting with its value per layer (see clove_core::settings).
    pub fields: Vec<FieldState>,
}

/// The resolved config for the settings page, with where each layer lives.
#[tauri::command]
pub async fn repo_config(root: PathBuf) -> CmdResult<RepoConfig> {
    block(move || {
        let c = Clove::open(&root)?;
        let status = c.status()?;
        let layers = clove_core::config::layer_paths(&c.root, &c.name)
            .into_iter()
            .map(|(label, path)| ConfigLayer {
                label,
                exists: path.exists(),
                path,
            })
            .collect();
        Ok(RepoConfig {
            fields: settings::fields(&c.root, &c.name, &c.config)?,
            config: c.config.clone(),
            layers,
            copy: status.copy,
            freshness: status.freshness,
            state_home: clove_core::state_home(),
        })
    })
    .await
}

/// Sets one setting in one config file, or removes it when `value` is null.
/// Returns what to tell the user.
#[tauri::command]
pub async fn config_set(
    root: PathBuf,
    layer: Layer,
    key: String,
    value: Option<String>,
) -> CmdResult<String> {
    block(move || {
        let c = Clove::open(&root)?;
        let path = layer.path(&c.root, &c.name);
        Ok(match value {
            Some(v) => format!("{key} = {}", settings::set(&path, &key, &v)?),
            None if settings::unset(&path, &key)? => format!("{key} reset"),
            None => format!("{key} isn't set in {}", layer.label()),
        })
    })
    .await
}

/// Opens a config file in the default text editor (`xdg-open` on Linux),
/// creating it from the shared template first so CLI, TUI and app start from
/// the same file.
#[tauri::command]
pub async fn edit_config(path: PathBuf) -> CmdResult<()> {
    block(move || {
        clove_core::config::ensure_file(&path)?;
        if cfg!(target_os = "macos") {
            clove_core::util::output(Command::new("open").arg("-t").arg(&path))?;
            Ok(())
        } else {
            clove_core::open_with::open_default(&path)
        }
    })
    .await
}

/// Whether the background service is installed: both launchd agents on
/// macOS, all the systemd user units on Linux.
#[tauri::command]
pub async fn service_status() -> CmdResult<bool> {
    block(|| Ok(clove_core::service::installed().iter().all(|(_, on)| *on))).await
}

#[tauri::command]
pub async fn service_set(install: bool) -> CmdResult<bool> {
    block(move || {
        if install {
            clove_core::service::install(clove_core::service::DEFAULT_EVERY)?;
        } else {
            clove_core::service::uninstall()?;
        }
        Ok(install)
    })
    .await
}

/// Whether coding agents know clove; null when none is installed here.
#[tauri::command]
pub async fn agents_status() -> CmdResult<Option<clove_core::agents::State>> {
    block(|| {
        let ts = clove_core::agents::status()?;
        Ok((!ts.is_empty()).then(|| clove_core::agents::summary(&ts)))
    })
    .await
}

/// Refreshes the agent setup after an upgrade, as the CLI does on start;
/// what it (or the service) refreshed, once.
#[tauri::command]
pub async fn agents_update() -> CmdResult<Option<clove_core::agent_update::Updated>> {
    block(|| Ok(clove_core::agent_update::check(true))).await
}

#[derive(Serialize)]
pub struct AgentsSetResult {
    state: Option<clove_core::agents::State>,
    opencode_skipped: bool,
    skipped_foreign: usize,
}

/// `clove agents install` / `remove`; returns the new state and install warnings.
#[tauri::command]
pub async fn agents_set(install: bool) -> CmdResult<AgentsSetResult> {
    block(move || {
        let (opencode_skipped, skipped_foreign) = if install {
            let report = clove_core::agents::install_with_report()?;
            (report.opencode_skipped, report.skipped.len())
        } else {
            clove_core::agents::remove()?;
            (false, 0)
        };
        let ts = clove_core::agents::status()?;
        Ok(AgentsSetResult {
            state: (!ts.is_empty()).then(|| clove_core::agents::summary(&ts)),
            opencode_skipped,
            skipped_foreign,
        })
    })
    .await
}

#[derive(Serialize)]
pub struct HistoryEntry {
    pub repo: String,
    pub root: PathBuf,
    #[serde(flatten)]
    pub removed: clove_core::history::Removed,
    /// The command that brings the branch back, when it was deleted.
    pub restore: Option<String>,
    /// The clone is still in the trash: `trash_restore` brings it back.
    pub in_trash: bool,
}

/// What clove removed, newest first, in every repo (`clove log --all-repos`).
#[tauri::command]
pub async fn history(limit: usize) -> CmdResult<Vec<HistoryEntry>> {
    block(move || {
        let mut v: Vec<HistoryEntry> = known_repos()
            .into_iter()
            .filter_map(|r| Clove::open(&r.root).ok())
            .flat_map(|c| {
                c.history().into_iter().map(move |e| HistoryEntry {
                    repo: c.name.clone(),
                    root: c.root.clone(),
                    restore: e.restore(),
                    in_trash: e.trash.as_deref().is_some_and(|id| c.in_trash(id)),
                    removed: e,
                })
            })
            .collect();
        v.sort_by_key(|e| std::cmp::Reverse(e.removed.at));
        v.truncate(limit);
        Ok(v)
    })
    .await
}

#[derive(Serialize)]
pub struct TrashRow {
    pub repo: String,
    pub root: PathBuf,
    #[serde(flatten)]
    pub item: clove_core::TrashItem,
}

/// Removed clones that can come back, in every repo, newest first (`clove trash`).
#[tauri::command]
pub async fn trash() -> CmdResult<Vec<TrashRow>> {
    block(|| {
        let mut v: Vec<TrashRow> = known_repos()
            .into_iter()
            .filter_map(|r| Clove::open(&r.root).ok())
            .flat_map(|c| {
                c.trash().into_iter().map(move |item| TrashRow {
                    repo: c.name.clone(),
                    root: c.root.clone(),
                    item,
                })
            })
            .collect();
        v.sort_by_key(|r| std::cmp::Reverse(r.item.entry.at));
        Ok(v)
    })
    .await
}

/// Brings a trashed clone back, under `as_name` when given (`clove restore`).
#[tauri::command]
pub async fn trash_restore(
    root: PathBuf,
    query: String,
    as_name: Option<String>,
) -> CmdResult<clove_core::Restored> {
    block(move || {
        let as_name = as_name.filter(|n| !n.trim().is_empty());
        Clove::open(&root)?.restore(&query, as_name.as_deref(), &clove_core::Silent)
    })
    .await
}

/// Deletes one trash entry for good (`clove trash empty <id>`).
#[tauri::command]
pub async fn trash_purge(root: PathBuf, id: String) -> CmdResult<Vec<clove_core::TrashItem>> {
    block(move || Clove::open(&root)?.purge_trash(&[id])).await
}

/// Empties a repo's trash, or only entries older than `older_than` seconds.
#[tauri::command]
pub async fn trash_empty(root: PathBuf, older_than: Option<u64>) -> CmdResult<Vec<clove_core::TrashItem>> {
    block(move || Clove::open(&root)?.empty_trash(older_than)).await
}

#[derive(Serialize)]
pub struct RepoStats {
    pub repo: String,
    pub root: PathBuf,
    pub stats: clove_core::stats::Stats,
    /// The newest creations, newest first.
    pub created: Vec<clove_core::stats::Created>,
    pub golden_builds: Vec<clove_core::stats::GoldenBuild>,
}

/// How fast clones come, per repo (`clove stats --all-repos`).
#[tauri::command]
pub async fn stats(limit: usize) -> CmdResult<Vec<RepoStats>> {
    block(move || {
        Ok(known_repos()
            .into_iter()
            .filter_map(|r| Clove::open(&r.root).ok())
            .map(|c| {
                let created = c.created();
                let golden_builds = c.golden_builds();
                let stats = clove_core::stats::stats(&created, &golden_builds);
                RepoStats {
                    repo: c.name.clone(),
                    root: c.root.clone(),
                    stats,
                    created: created.into_iter().take(limit).collect(),
                    golden_builds,
                }
            })
            .collect())
    })
    .await
}

/// The last PR check per clone (from `clove prune`, the service, or cleanup).
#[tauri::command]
pub async fn prs(root: PathBuf) -> CmdResult<Vec<MergeCheck>> {
    block(move || {
        Ok(Clove::open(&root)?
            .prune_cache()
            .map(|p| p.checks)
            .unwrap_or_default())
    })
    .await
}

/// Existing branches worth offering for a new clone (same rules as the CLI
/// and TUI: no base, scaffolding, merged or checked-out branches).
#[tauri::command]
pub async fn branch_candidates(root: PathBuf) -> CmdResult<Vec<clove_core::BranchCandidate>> {
    block(move || Ok(Clove::open(&root)?.branch_candidates())).await
}

/// The clones' PR checks: the service's (or another UI's) recent ones from
/// the cache, else (or with `force`) a fresh GitHub check, without mounting
/// any, that lands in the cache `prs` reads.
#[tauri::command]
pub async fn check_prs(root: PathBuf, force: bool) -> CmdResult<Vec<MergeCheck>> {
    block(move || Clove::open(&root)?.pr_checks_for_ui(force)).await
}

/// Leftovers plus clones and plain worktrees whose PR is merged. `apply`
/// removes the provably merged ones with their branches and the leftovers,
/// like the TUI's cleanup.
#[tauri::command]
pub async fn cleanup(root: PathBuf, apply: bool) -> CmdResult<clove_core::Cleanup> {
    block(move || Clove::open(&root)?.cleanup(apply, &clove_core::Silent)).await
}

#[derive(Serialize)]
pub struct ShellStatus {
    /// zsh, bash or fish; None when the login shell is something else.
    pub shell: Option<&'static str>,
    pub installed: bool,
    /// The rc file the line goes in.
    pub rc: Option<PathBuf>,
    pub line: Option<&'static str>,
}

fn shell_status_now() -> ShellStatus {
    use clove_core::shellrc;
    let shell = shellrc::detect();
    ShellStatus {
        shell,
        installed: shell.is_some_and(shellrc::installed),
        rc: shell.map(shellrc::path),
        line: shell.map(shellrc::line),
    }
}

/// Whether the shell integration (`clove new`/`cd`/`ui` changing directory) is in the rc file.
#[tauri::command]
pub async fn shell_status() -> CmdResult<ShellStatus> {
    block(|| Ok(shell_status_now())).await
}

/// Adds the integration line to the login shell's rc file (no-op when present).
#[tauri::command]
pub async fn shell_install() -> CmdResult<ShellStatus> {
    block(|| {
        let shell = clove_core::shellrc::detect().ok_or_else(|| {
            anyhow::anyhow!("unsupported login shell: add `clove shell-init` to your rc by hand")
        })?;
        clove_core::shellrc::install(shell)?;
        Ok(shell_status_now())
    })
    .await
}

/// A clone's changes against the merge-base with its base, as one git patch.
#[tauri::command]
pub async fn clone_diff(root: PathBuf, name: String) -> CmdResult<clove_core::CloneDiff> {
    block(move || Clove::open(&root)?.diff(&name)).await
}

/// One file at `rev`, or in the worktree when `rev` is null: the diff view
/// loads both sides to expand the unchanged lines around a hunk.
#[tauri::command]
pub async fn clone_file(root: PathBuf, name: String, rev: Option<String>, path: String) -> CmdResult<String> {
    block(move || Clove::open(&root)?.file_at(&name, rev.as_deref(), &path)).await
}

/// A clone's checkpoints, oldest first (`clove checkpoints`).
#[tauri::command]
pub async fn list_checkpoints(root: PathBuf, name: String) -> CmdResult<Vec<clove_core::CheckpointInfo>> {
    block(move || Clove::open(&root)?.checkpoints(&name)).await
}

/// `export` lines for the clone's environment (`clove env`).
#[tauri::command]
pub async fn clone_env(root: PathBuf, name: String) -> CmdResult<String> {
    block(move || {
        let c = Clove::open(&root)?;
        let path = c.mount(&name)?;
        Ok(clove_core::identity::exports(&c.clone_env(&path, &name)))
    })
    .await
}

/// Freezes a clone as it is now (`clove checkpoint`); takes ~50ms, so no op.
#[tauri::command]
pub async fn checkpoint_clone(
    root: PathBuf,
    name: String,
    label: Option<String>,
) -> CmdResult<clove_core::CheckpointInfo> {
    block(move || {
        let label = label.filter(|l| !l.trim().is_empty());
        Clove::open(&root)?.checkpoint(&name, label.as_deref(), &clove_core::Silent)
    })
    .await
}

#[tauri::command]
pub async fn drop_checkpoint(root: PathBuf, name: String, id: String) -> CmdResult<()> {
    block(move || Clove::open(&root)?.drop_checkpoint(&name, &id)).await
}

/// The processes using each clone of the repo (an unmounted one has none).
/// One lsof for all: ~130ms on macOS whatever the clone count, so the app
/// polls it only while its window is in front (see `useProcesses`).
#[tauri::command]
pub async fn clone_processes(
    root: PathBuf,
) -> CmdResult<std::collections::BTreeMap<String, Vec<clove_core::CloneProcess>>> {
    block(move || Clove::open(&root)?.processes(&[])).await
}

/// Stops processes using a clone (`clove ps --stop`): `pids`, or every one
/// clove may stop when null. Waits up to 3s for them to exit.
#[tauri::command]
pub async fn stop_processes(
    root: PathBuf,
    name: String,
    pids: Option<Vec<i32>>,
    kill: bool,
) -> CmdResult<clove_core::Stopped> {
    block(move || Clove::open(&root)?.stop_processes(&name, pids.as_deref(), kill)).await
}

/// The agents clove reads sessions from (`clove_core::sessions::sources`):
/// id, label and glyph for the UI's icons, and whether each is installed here.
#[derive(Serialize)]
pub struct SessionSourceInfo {
    pub id: &'static str,
    pub label: &'static str,
    pub glyph: &'static str,
    pub installed: bool,
    pub can_read: bool,
    pub can_resume: bool,
}

#[tauri::command]
pub async fn session_sources() -> CmdResult<Vec<SessionSourceInfo>> {
    block(|| {
        let home = clove_core::util::home();
        Ok(clove_core::sessions::sources()
            .map(|s| SessionSourceInfo {
                id: s.id,
                label: s.label(),
                glyph: s.glyph(),
                installed: s.installed(&home),
                can_read: s.conversation.is_some(),
                can_resume: s.resume.is_some(),
            })
            .collect())
    })
    .await
}

/// Agent sessions linked to each clone of the repo. Refreshes the index
/// first: the bytes appended since the last look (ms when warm), or the
/// last 30 days of logs on the very first call (about a second).
#[tauri::command]
pub async fn clone_sessions(root: PathBuf) -> CmdResult<clove_core::sessions::Links> {
    block(move || Ok(Clove::open(&root)?.sessions()?.0)).await
}

/// Setup suggestions learned from the agent sessions that ran in the repo's
/// clones (`clove suggest`). The first call reads each session; later ones
/// only the logs that changed.
#[tauri::command]
pub async fn setup_suggestions(root: PathBuf) -> CmdResult<clove_core::suggest::Report> {
    block(move || Clove::open(&root)?.suggestions()).await
}

/// Adds suggestion `name` to the personal config for the repo
/// (`~/.config/clove/repos/<repo>.toml`); returns that file.
#[tauri::command]
pub async fn apply_suggestion(root: PathBuf, name: String) -> CmdResult<PathBuf> {
    block(move || {
        let c = Clove::open(&root)?;
        let r = c.suggestions()?;
        let s = r
            .suggestions
            .iter()
            .find(|s| s.name == name)
            .ok_or_else(|| anyhow::anyhow!("no suggestion named {name}"))?;
        c.apply_suggestion(s)
    })
    .await
}

/// A page of a session's conversation: the `limit` lines before `end`
/// (the last ones when null), or from `start` on when given (a live tail). The log's line index stays in memory, so
/// paging back through a 500 MB log reads only the lines asked for.
#[derive(Serialize)]
pub struct ConversationPage {
    pub session: clove_core::sessions::Session,
    #[serde(flatten)]
    pub page: clove_core::sessions::conv::Page,
}

static TRANSCRIPTS: std::sync::LazyLock<
    std::sync::Mutex<std::collections::HashMap<PathBuf, clove_core::sessions::conv::Transcript>>,
> = std::sync::LazyLock::new(Default::default);

#[tauri::command]
pub async fn session_conversation(
    id: String,
    end: Option<usize>,
    limit: usize,
    start: Option<usize>,
) -> CmdResult<ConversationPage> {
    block(move || {
        let (_, session, _) = clove_core::sessions::lookup(&id)?;
        let mut cache = TRANSCRIPTS
            .lock()
            .map_err(|_| anyhow::anyhow!("transcript cache poisoned"))?;
        let t = match cache.entry(session.log.clone()) {
            std::collections::hash_map::Entry::Occupied(e) => {
                let t = e.into_mut();
                t.grow()?;
                t
            }
            std::collections::hash_map::Entry::Vacant(v) => {
                v.insert(clove_core::sessions::conv::Transcript::open(&session)?)
            }
        };
        let limit = limit.clamp(1, 2000);
        let page = match start {
            Some(start) => t.after(start, limit)?,
            None => t.page(end, limit)?,
        };
        Ok(ConversationPage { session, page })
    })
    .await
}

/// A conversation being watched for appends, and how many views follow it.
struct Watching {
    _watch: clove_core::sessions::conv::LogWatch,
    views: usize,
}

static WATCHES: std::sync::LazyLock<std::sync::Mutex<std::collections::HashMap<String, Watching>>> =
    std::sync::LazyLock::new(Default::default);

/// Lines appended to a watched conversation, from `start` (the old end).
#[derive(Serialize, Clone)]
pub struct ConversationAppended {
    pub id: String,
    pub items: Vec<clove_core::sessions::conv::Item>,
    pub start: usize,
    pub end: usize,
    pub total: usize,
}

/// Reads what was appended to a session's log and tells the windows.
fn emit_appended(app: &tauri::AppHandle, id: &str, log: &std::path::Path) {
    use tauri::Emitter;
    let page = {
        let Ok(mut cache) = TRANSCRIPTS.lock() else {
            return;
        };
        let Some(t) = cache.get_mut(log) else { return };
        let from = t.len();
        match t.appended(from) {
            Ok(Some(p)) => p,
            _ => return,
        }
    };
    let _ = app.emit(
        "conversation-appended",
        ConversationAppended {
            id: id.to_string(),
            items: page.items,
            start: page.start,
            end: page.end,
            total: page.total,
        },
    );
}

/// Follows a session's log: on writes (settled for 150ms) the new lines go
/// out as `conversation-appended`. One watch per session, shared by views.
#[tauri::command]
pub async fn session_watch(app: tauri::AppHandle, id: String) -> CmdResult<()> {
    block(move || {
        let mut watches = WATCHES
            .lock()
            .map_err(|_| anyhow::anyhow!("watch list poisoned"))?;
        if let Some(w) = watches.get_mut(&id) {
            w.views += 1;
            return Ok(());
        }
        let (_, session, _) = clove_core::sessions::lookup(&id)?;
        let path = {
            let mut cache = TRANSCRIPTS
                .lock()
                .map_err(|_| anyhow::anyhow!("transcript cache poisoned"))?;
            if !cache.contains_key(&session.log) {
                let t = clove_core::sessions::conv::Transcript::open(&session)?;
                cache.insert(session.log.clone(), t);
            }
            (session.log.clone(), cache[&session.log].path.clone())
        };
        let (key, file) = path;
        let who = id.clone();
        let watch =
            clove_core::sessions::conv::watch_log(&file, std::time::Duration::from_millis(150), move || {
                emit_appended(&app, &who, &key)
            })?;
        watches.insert(
            id,
            Watching {
                _watch: watch,
                views: 1,
            },
        );
        Ok(())
    })
    .await
}

/// A view stops following; the watch ends with the last one.
#[tauri::command]
pub async fn session_unwatch(id: String) -> CmdResult<()> {
    block(move || {
        let mut watches = WATCHES
            .lock()
            .map_err(|_| anyhow::anyhow!("watch list poisoned"))?;
        if let Some(w) = watches.get_mut(&id) {
            w.views = w.views.saturating_sub(1);
            if w.views == 0 {
                watches.remove(&id);
            }
        }
        Ok(())
    })
    .await
}

/// The paths a conversation names that exist under the session's folder,
/// each with its full path, so the app links only those.
#[tauri::command]
pub async fn session_paths(cwd: PathBuf, paths: Vec<String>) -> CmdResult<Vec<(String, PathBuf)>> {
    block(move || Ok(clove_core::sessions::conv::existing_paths(&cwd, &paths))).await
}

/// Rejoins a session in the user's terminal: its agent's resume command in
/// the folder it ran in, through the login shell so the agent is on PATH.
/// Refused while it still runs (a second copy would fight over the session).
#[tauri::command]
pub async fn resume_session(id: String, terminal: String) -> CmdResult<String> {
    block(move || {
        let (idx, s, f) = clove_core::sessions::lookup(&id)?;
        let plan = clove_core::sessions::resume_plan(&idx, &s, &f)?;
        if let Some(lv) = clove_core::sessions::running(&s.source, &plan) {
            anyhow::bail!("it still runs (pid {}): switch to its terminal", lv.pid);
        }
        plan.ready()?;
        let dir = std::env::temp_dir().join(format!("clove-resume-{}", std::process::id()));
        std::fs::create_dir_all(&dir)?;
        let script = dir.join(format!("{}.command", plan.session.replace(['/', '.'], "-")));
        std::fs::write(&script, resume_script(&plan))?;
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755))?;
        clove_core::open_with::run_in_terminal(&terminal, &plan.cwd, &script)?;
        Ok(plan.shell())
    })
    .await
}

/// The script a terminal runs to resume: cd, then the agent via the login shell.
fn resume_script(plan: &clove_core::sessions::Resume) -> String {
    let shell_cmd = plan.shell();
    let (_, cmd) = shell_cmd.split_once(" && ").unwrap_or(("", &shell_cmd));
    let q = |s: &str| format!("'{}'", s.replace('\'', r"'\''"));
    format!(
        "#!/bin/sh\ncd {} || exit 1\nexec \"${{SHELL:-{}}}\" -ilc {}\n",
        q(&plan.cwd.to_string_lossy()),
        if cfg!(target_os = "macos") {
            "/bin/zsh"
        } else {
            "/bin/sh"
        },
        q(cmd)
    )
}

#[cfg(test)]
mod resume_tests {
    #[test]
    fn the_script_cds_then_runs_the_agent_in_a_login_shell() {
        let plan = clove_core::sessions::Resume {
            session: "s-1".into(),
            program: "claude".into(),
            args: vec!["--resume".into(), "s-1".into()],
            cwd: "/w/it's here".into(),
        };
        let s = super::resume_script(&plan);
        assert!(s.contains(r"cd '/w/it'\''s here' || exit 1"), "{s}");
        assert!(s.contains("-ilc 'claude --resume s-1'"), "{s}");
    }
}

#[cfg(test)]
mod error_tests {
    use super::CmdError;

    #[test]
    fn a_refusal_reaches_the_webview_with_its_kind_and_users() {
        let busy = clove_core::Refusal::Busy {
            users: vec![clove_core::backend::VolumeUser {
                pid: 12,
                command: "zsh".into(),
                ports: vec![],
            }],
        };
        let e: CmdError = anyhow::Error::new(busy).context("rewind").into();
        assert_eq!(
            serde_json::to_value(e).unwrap(),
            serde_json::json!({
                "kind": "busy",
                "message": "rewind: the volume is busy: zsh (pid 12); close it or pass --force",
                "users": ["zsh (pid 12)"],
            })
        );
        let other: CmdError = anyhow::anyhow!("no such clone").into();
        assert_eq!(
            serde_json::to_value(other).unwrap(),
            serde_json::json!({ "kind": null, "message": "no such clone" })
        );
    }
}
