//! App state and every input/message transition. Pure: side effects come back as
//! [`Effect`]s for the runtime to perform, so tests drive this directly.

use crate::fmt;
use crate::lineage::{self, Folds, TreeRow};
use crate::modals::help::help_key;
use crate::modals::log::RemovalsView;
use crate::modals::resolve::ResolveOffer;
use crate::modals::rewind::RewindView;
use crate::modals::settings::ConfigWrite;
use crate::model::*;
use crate::panes::{self, Panes, SplitId};
use clove_core::{CloneInfo, Event, OtherWorktree};
use ratatui::crossterm::event::{
    Event as TermEvent, KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEvent,
    MouseEventKind,
};
use ratatui::layout::{Position, Rect};
use std::collections::HashMap;
use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq)]
pub enum Effect {
    /// Reload status and clones for the current repo.
    Load,
    /// Read git refs for completion.
    LoadRefs,
    /// Ask GitHub which clones' PRs are merged (in the background).
    /// `force` asks GitHub even when a recent check is cached (ctrl-r).
    CheckPrs {
        force: bool,
    },
    /// Run job `id` (its task lives on the job) on a background thread.
    Spawn {
        id: u64,
        root: Option<PathBuf>,
    },
    OpenEditor(PathBuf),
    /// Open a config file in $EDITOR, creating it from a template if missing,
    /// then reload.
    EditConfig(PathBuf),
    /// Write or remove one setting in one config file, then toast the result.
    SetConfig(ConfigWrite),
    /// Persist panel sizes.
    SaveLayout,
    /// Look for git repos clove doesn't manage yet.
    FindRepos,
    /// Work out what `init` would do for this path.
    PreviewInit(PathBuf),
    /// Suspend the TUI and run the conflict resolver (`update.resolver`) in
    /// a clone stopped on conflicts, then reload.
    Resolve {
        root: PathBuf,
        name: String,
    },
    /// Read a clone's changes for the diff view.
    LoadDiff {
        root: PathBuf,
        name: String,
    },
    /// Ask for the latest release: from the shared cache unless `force`.
    CheckUpgrade {
        force: bool,
    },
    /// Read a clone's checkpoints for the rewind picker.
    LoadCheckpoints {
        root: PathBuf,
        name: String,
    },
    /// Scan the processes using the repo's mounted clones.
    LoadProcs {
        root: PathBuf,
    },
    /// Refresh the agent-session index and link the repo's clones.
    LoadSessions {
        root: PathBuf,
    },
    /// Hand the terminal to an agent rejoining session `id`; back when it exits.
    Resume {
        id: String,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub enum Exit {
    Quit,
    Cd(PathBuf),
    /// cd to the path, then run `clove <args>` there (removing the clone the
    /// shell was standing in, which keeps its volume busy).
    CdThen(PathBuf, Vec<String>),
}

/// Reload interval while the filesystem watcher runs: it covers clones, the
/// golden image and fetches; this catches the rest (dirty trees, mounts).
pub const RELOAD_MS: u64 = 15_000;
/// Reload interval without a watcher.
pub const RELOAD_UNWATCHED_MS: u64 = 3000;
/// Reload interval while clone statuses are being asked in the background.
pub const PENDING_RELOAD_MS: u64 = 500;
/// How often an open TUI looks for PR news. Cheap: the answer comes from the
/// service's cache, and GitHub is asked only when no check is five minutes old
/// (no service running).
pub const PR_CHECK_MS: u64 = 60 * 1000;
/// How often the processes using clones are scanned (one lsof, ~130ms on
/// macOS) while the main view shows and the terminal has focus.
pub const PROCS_MS: u64 = 10_000;
/// The same while the processes list is open.
pub const PROCS_OPEN_MS: u64 = 3000;
/// How often agent sessions are relinked (a warm index refresh: ~20ms)
/// while the main view shows and the terminal has focus.
pub const SESSIONS_MS: u64 = 60_000;
/// The same while the sessions list is open (live markers move).
pub const SESSIONS_OPEN_MS: u64 = 10_000;
/// How often an open TUI looks for a new clove (clove-core caches the check
/// for 5 minutes).
pub const UPGRADE_CHECK_MS: u64 = 5 * 60 * 1000;
const DOUBLE_CLICK_MS: u64 = 400;

pub struct App {
    pub repos: Vec<RepoTab>,
    pub repo_idx: usize,
    pub data: HashMap<PathBuf, RepoData>,
    pub errors: HashMap<PathBuf, String>,
    /// Startup problem shown when there is no repo at all.
    pub notice: Option<String>,
    pub loading: bool,
    /// A reload was asked for while one was in flight (it may predate a change).
    pub reload_queued: bool,
    pub loaded_ms: Option<u64>,
    /// A filesystem watcher tells us about changes (`Msg::FsChanged`).
    pub watching: bool,
    /// Watch targets from the last load of the current repo, for the runtime to apply.
    pub watch: Option<Vec<clove_core::watch::Target>>,
    pub selected: usize,
    /// Rows marked with space in the current repo; `d` removes them together.
    pub marks: Vec<Mark>,
    pub list_scroll: Smooth,
    /// Scroll of the plain-worktrees panel.
    pub wt_scroll: Smooth,
    /// Panel rects drawn this frame, for the hover border.
    pub panels: Vec<Rect>,
    /// Rows the clone list showed last frame (for page up/down).
    pub list_height: usize,
    pub filter: String,
    pub filtering: bool,
    pub modal: Option<Modal>,
    pub jobs: Vec<Job>,
    next_id: u64,
    pub toasts: Vec<Toast>,
    pub refs: Vec<GitRef>,
    /// Branch suggestions for a new clone (see `Clove::branch_candidates`).
    pub candidates: Vec<clove_core::BranchCandidate>,
    pub refs_root: Option<PathBuf>,
    pub now_ms: u64,
    pub now_unix: u64,
    pub hits: Vec<(Rect, Hit)>,
    pub exit: Option<Exit>,
    /// Quit asked while operations run: exit once they finish.
    pub quitting: bool,
    /// Select this clone once it shows up in a load.
    pending_select: Option<String>,
    last_click: Option<(u64, usize)>,
    pub log_height: usize,
    /// When the current repo's PRs were last checked.
    pub prs_checked: HashMap<PathBuf, u64>,
    /// Where the mouse is, for hover feedback.
    pub hover: Option<Position>,
    /// Tooltip regions, filled during draw like `hits`.
    pub tips: Vec<(Rect, crate::tooltip::Tip)>,
    /// When the mouse came to rest where it is (tooltips wait for it).
    pub hover_ms: u64,
    /// A key or click hid the tooltip until the mouse moves again.
    pub tip_hidden: bool,
    /// The pointer shape for what is under the mouse.
    pub pointer: Pointer,
    /// Resizable splits and their sizes.
    pub panes: Panes,
    /// The split whose divider the mouse is dragging.
    pub dragging: Option<SplitId>,
    /// Where `clove` was started: the shell's directory.
    pub start_dir: PathBuf,
    /// The shell integration is there to cd on exit.
    pub integrated: bool,
    /// Launchd agents installed; None until the first load.
    pub service: Option<bool>,
    /// Newest removal seen per repo, to announce auto-prunes that happen
    /// while the TUI is open.
    pub seen_removal: HashMap<PathBuf, u64>,
    /// Whether coding agents know clove; None when there are none (or before
    /// the first load).
    pub agents: Option<clove_core::agents::State>,
    /// Split or unified, wrap, sort and grouping of the diff view.
    pub diff_prefs: crate::diffview::DiffPrefs,
    /// Lines the settings view showed last frame (for page up/down).
    pub settings_height: usize,
    /// The latest release and how clove was installed; None until asked.
    pub upgrade: Option<Box<clove_core::upgrade::Status>>,
    /// When the TUI last asked (see `UPGRADE_CHECK_MS`).
    pub upgrade_checked_ms: Option<u64>,
    /// The version an upgrade from here installed: this process is older.
    pub upgraded_to: Option<String>,
    /// Fork lineages opened or closed by hand, per repo.
    pub folds: HashMap<PathBuf, Folds>,
    /// The processes using each mounted clone, per repo, from the last scan.
    pub procs: HashMap<PathBuf, Procs>,
    /// When the current repo's processes were last scanned; None: scan now.
    pub procs_ms: Option<u64>,
    pub procs_loading: bool,
    /// The terminal has focus (terminals that don't say count as focused).
    pub focused: bool,
    /// Agent sessions linked to each clone, per repo.
    pub sessions: HashMap<PathBuf, clove_core::sessions::Links>,
    /// When the current repo's sessions were last linked; None: now.
    pub sessions_ms: Option<u64>,
    pub sessions_loading: bool,
}

impl App {
    pub fn new(repos: Vec<RepoTab>, repo_idx: usize) -> Self {
        Self {
            repo_idx: repo_idx.min(repos.len().saturating_sub(1)),
            repos,
            data: HashMap::new(),
            errors: HashMap::new(),
            notice: None,
            loading: false,
            reload_queued: false,
            loaded_ms: None,
            watching: false,
            watch: None,
            selected: 0,
            marks: vec![],
            list_scroll: Smooth::default(),
            wt_scroll: Smooth::default(),
            panels: vec![],
            list_height: 10,
            filter: String::new(),
            filtering: false,
            modal: None,
            jobs: vec![],
            next_id: 1,
            toasts: vec![],
            refs: vec![],
            candidates: vec![],
            refs_root: None,
            now_ms: 0,
            now_unix: 0,
            hits: vec![],
            exit: None,
            quitting: false,
            pending_select: None,
            last_click: None,
            log_height: 10,
            hover: None,
            tips: vec![],
            hover_ms: 0,
            tip_hidden: false,
            pointer: Pointer::Default,
            panes: Panes::default(),
            dragging: None,
            prs_checked: HashMap::new(),
            start_dir: PathBuf::new(),
            integrated: false,
            service: None,
            agents: None,
            upgrade: None,
            upgrade_checked_ms: None,
            upgraded_to: None,
            diff_prefs: Default::default(),
            seen_removal: HashMap::new(),
            settings_height: 10,
            folds: HashMap::new(),
            procs: HashMap::new(),
            procs_ms: None,
            procs_loading: false,
            focused: true,
            sessions: HashMap::new(),
            sessions_ms: None,
            sessions_loading: false,
        }
    }

    // ---- queries -------------------------------------------------------

    pub fn repo(&self) -> Option<&RepoTab> {
        self.repos.get(self.repo_idx)
    }

    pub fn root(&self) -> Option<PathBuf> {
        self.repo().map(|r| r.root.clone())
    }

    pub fn current(&self) -> Option<&RepoData> {
        self.repo().and_then(|r| self.data.get(&r.root))
    }

    pub fn current_error(&self) -> Option<&String> {
        self.repo().and_then(|r| self.errors.get(&r.root))
    }

    pub fn has_golden(&self) -> bool {
        self.current().is_some_and(|d| d.status.golden.is_some())
    }

    /// The clones listed, in list order: forks under their parent, folded
    /// lineages without theirs.
    pub fn visible(&self) -> Vec<&CloneInfo> {
        self.tree().into_iter().map(|r| r.clone).collect()
    }

    /// The clone rows with their place in the fork tree.
    pub fn tree(&self) -> Vec<TreeRow<'_>> {
        let Some(d) = self.current() else {
            return vec![];
        };
        let empty = Folds::default();
        let folds = self.folds.get(&d.root).unwrap_or(&empty);
        lineage::tree_rows(&d.clones, &self.filter.to_lowercase(), folds)
    }

    /// Some clone of the current repo has a fork listed: the list draws a tree.
    pub fn has_forks(&self) -> bool {
        self.current()
            .is_some_and(|d| lineage::Forest::new(&d.clones).has_forks())
    }

    /// Forks of clone `name` at any depth, deepest first.
    pub fn forks_of(&self, name: &str) -> Vec<String> {
        self.current()
            .map(|d| lineage::Forest::new(&d.clones).forks_of(name))
            .unwrap_or_default()
    }

    pub fn selected_clone(&self) -> Option<&CloneInfo> {
        self.visible().get(self.selected).copied()
    }

    /// Plain git worktrees matching the filter; they list after the clones.
    pub fn visible_worktrees(&self) -> Vec<&OtherWorktree> {
        let Some(d) = self.current() else {
            return vec![];
        };
        let q = self.filter.to_lowercase();
        d.worktrees
            .iter()
            .filter(|w| {
                q.is_empty()
                    || w.name.to_lowercase().contains(&q)
                    || w.branch.as_deref().is_some_and(|b| b.to_lowercase().contains(&q))
            })
            .collect()
    }

    /// Selection indexes run over the clones, then the worktrees.
    pub fn selected_worktree(&self) -> Option<&OtherWorktree> {
        let n = self.visible().len();
        self.selected
            .checked_sub(n)
            .and_then(|i| self.visible_worktrees().get(i).copied())
    }

    /// Selectable rows: clones and plain worktrees.
    pub fn rows(&self) -> usize {
        self.visible().len() + self.visible_worktrees().len()
    }

    /// The running job on a plain worktree of the current repo.
    pub fn busy_worktree(&self, path: &std::path::Path) -> Option<&Job> {
        let root = self.repo()?.root.clone();
        self.running()
            .find(|j| j.repo == root && j.worktree() == Some(path))
    }

    pub fn job(&self, id: u64) -> Option<&Job> {
        self.jobs.iter().find(|j| j.id == id)
    }

    pub(crate) fn job_mut(&mut self, id: u64) -> Option<&mut Job> {
        self.jobs.iter_mut().find(|j| j.id == id)
    }

    pub fn running(&self) -> impl Iterator<Item = &Job> {
        self.jobs.iter().filter(|j| j.running())
    }

    /// The running job working on clone `name` in the current repo.
    pub fn busy(&self, name: &str) -> Option<&Job> {
        let root = self.repo()?.root.clone();
        self.running()
            .find(|j| j.repo == root && (j.target() == Some(name) || j.forks().iter().any(|f| f == name)))
    }

    /// A running init/refresh on the current repo.
    pub fn golden_job(&self) -> Option<&Job> {
        let root = self.repo()?.root.clone();
        self.running()
            .find(|j| j.repo == root && matches!(j.task, Task::Init | Task::Refresh))
    }

    /// Time to ask GitHub again about the current repo's PRs.
    pub fn needs_pr_check(&self) -> bool {
        let Some(d) = self.current() else {
            return false;
        };
        (!d.clones.is_empty() || !d.worktrees.is_empty())
            && self
                .prs_checked
                .get(&d.root)
                .is_none_or(|t| self.now_ms.saturating_sub(*t) >= PR_CHECK_MS)
    }

    pub fn needs_upgrade_check(&self) -> bool {
        self.upgrade_checked_ms
            .is_none_or(|t| self.now_ms.saturating_sub(t) >= UPGRADE_CHECK_MS)
    }

    /// The newer release to offer, unless this session already installed it.
    pub fn upgrade_available(&self) -> Option<&str> {
        let u = self.upgrade.as_ref()?;
        let v = u.latest.as_ref()?.version.as_str();
        (u.available && self.upgraded_to.is_none()).then_some(v)
    }

    /// `K`: upgrade when a newer clove is known, else check now.
    pub fn upgrade_key(&mut self) -> Vec<Effect> {
        if self.running().any(|j| matches!(j.task, Task::Upgrade)) {
            self.toast(ToastKind::Info, "already upgrading: l shows it");
            return vec![];
        }
        if let Some(v) = &self.upgraded_to {
            let v = v.clone();
            self.toast(
                ToastKind::Info,
                format!("clove {v} is installed: quit and reopen to use it"),
            );
            return vec![];
        }
        if self.upgrade_available().is_some() {
            return self.spawn(Task::Upgrade, After::Nothing);
        }
        self.toast(ToastKind::Info, "checking for a new clove…");
        vec![Effect::CheckUpgrade { force: true }]
    }

    pub fn needs_reload(&self) -> bool {
        // Statuses shown from the saved copy: pick up git's answers soon.
        let pending = self
            .current()
            .is_some_and(|d| d.clones.iter().any(|c| c.status_pending));
        let every = if pending {
            PENDING_RELOAD_MS
        } else if self.watching {
            RELOAD_MS
        } else {
            RELOAD_UNWATCHED_MS
        };
        !self.loading
            && self.repo().is_some()
            && self
                .loaded_ms
                .is_none_or(|t| self.now_ms.saturating_sub(t) >= every)
    }

    /// Time to scan processes again: the main view or the processes list
    /// shows, the terminal has focus, and a clone is mounted. Paused otherwise.
    pub fn needs_procs(&self) -> bool {
        let every = match &self.modal {
            None => PROCS_MS,
            Some(Modal::Procs(_)) => PROCS_OPEN_MS,
            Some(_) => return false,
        };
        self.focused
            && !self.procs_loading
            && self.current().is_some_and(|d| d.clones.iter().any(|c| c.mounted))
            && self
                .procs_ms
                .is_none_or(|t| self.now_ms.saturating_sub(t) >= every)
    }

    /// Time to relink agent sessions: like `needs_procs`, slower.
    pub fn needs_sessions(&self) -> bool {
        let every = match &self.modal {
            None => SESSIONS_MS,
            Some(Modal::Sessions(_)) => SESSIONS_OPEN_MS,
            Some(_) => return false,
        };
        self.focused
            && !self.sessions_loading
            && self.current().is_some_and(|d| !d.clones.is_empty())
            && self
                .sessions_ms
                .is_none_or(|t| self.now_ms.saturating_sub(t) >= every)
    }

    /// The agent sessions linked to clone `name` of the current repo, once linked.
    pub fn sessions_of(&self, name: &str) -> Option<&Vec<clove_core::sessions::Link>> {
        self.sessions.get(&self.repo()?.root)?.get(name)
    }

    /// The processes using clone `name` of the current repo, once scanned.
    pub fn procs_of(&self, name: &str) -> Option<&Vec<clove_core::CloneProcess>> {
        self.procs.get(&self.repo()?.root)?.get(name)
    }

    /// The ones that make a clone "in use": not helpers clove stops itself.
    pub fn busy_procs(&self, name: &str) -> Option<Vec<&clove_core::CloneProcess>> {
        Some(self.procs_of(name)?.iter().filter(|p| !p.helper).collect())
    }

    // ---- branch completion ------------------------------------------------

    // ---- notifications -------------------------------------------------

    pub fn toast(&mut self, kind: ToastKind, text: impl Into<String>) {
        let text: String = text.into();
        self.toasts.retain(|t| t.text != text);
        self.toasts.push(Toast {
            kind,
            text,
            born_ms: self.now_ms,
        });
        if self.toasts.len() > 4 {
            self.toasts.remove(0);
        }
    }

    /// Advances animations and expires toasts. Returns true while anything moves.
    /// How long the event loop may sleep before the next frame: short while
    /// something scrolls, a spinner's frame while something runs, else idle.
    pub fn tick_ms(&mut self) -> u64 {
        if self.advance() {
            40
        } else if self.waiting() {
            crate::theme::SPINNER_MS
        } else {
            250
        }
    }

    /// Steps smooth scrolls and drops expired toasts; true while one moves.
    fn advance(&mut self) -> bool {
        let now = self.now_ms;
        self.toasts.retain(|t| now.saturating_sub(t.born_ms) < t.ttl_ms());
        let mut moving = self.list_scroll.tick();
        moving |= self.wt_scroll.tick();
        for j in &mut self.jobs {
            moving |= j.scroll.tick();
        }
        if let Some(Modal::Doctor(d)) = &mut self.modal {
            moving |= d.scroll.tick();
        }
        if let Some(Modal::Settings(v)) = &mut self.modal {
            moving |= v.scroll.tick();
        }
        moving
    }

    /// Advances animations one frame; true while anything still needs frames.
    #[cfg(test)]
    pub fn animate(&mut self) -> bool {
        self.advance() || self.waiting()
    }

    /// Something shows progress or is about to change: toasts, jobs, a load,
    /// a tooltip on its way.
    fn waiting(&self) -> bool {
        !self.toasts.is_empty()
            || self.running().next().is_some()
            || self.loading
            || self.tip_pending()
            || matches!(&self.modal, Some(Modal::Diff(v)) if v.busy())
    }

    /// A tooltip may be about to show: keep redrawing so it appears on time.
    fn tip_pending(&self) -> bool {
        self.hover.is_some()
            && !self.tip_hidden
            && self.now_ms.saturating_sub(self.hover_ms) <= crate::tooltip::DELAY_MS
    }

    /// Jumps every animation to its end (tests, and after a resize).
    pub fn settle(&mut self) {
        self.list_scroll.snap();
        self.wt_scroll.snap();
        for j in &mut self.jobs {
            j.scroll.snap();
        }
        if let Some(Modal::Doctor(d)) = &mut self.modal {
            d.scroll.snap();
        }
        if let Some(Modal::Settings(v)) = &mut self.modal {
            v.scroll.snap();
        }
    }

    // ---- jobs ----------------------------------------------------------

    pub fn spawn(&mut self, task: Task, after: After) -> Vec<Effect> {
        let Some(repo) = self.repo().cloned() else {
            if matches!(
                task,
                Task::Doctor
                    | Task::Service { .. }
                    | Task::Agents { .. }
                    | Task::ShellInstall
                    | Task::Upgrade
            ) {
                return self.spawn_at(None, String::new(), task, after);
            }
            self.toast(ToastKind::Err, "no repository");
            return vec![];
        };
        self.spawn_at(Some(repo.root), repo.name, task, after)
    }

    pub(crate) fn spawn_at(
        &mut self,
        root: Option<PathBuf>,
        repo_name: String,
        task: Task,
        after: After,
    ) -> Vec<Effect> {
        let id = self.next_id;
        self.next_id += 1;
        let job = Job {
            id,
            task,
            after,
            repo: root.clone().unwrap_or_default(),
            repo_name,
            started_ms: self.now_ms,
            ended_ms: None,
            steps: vec![],
            log: vec![],
            log_dropped: 0,
            result: None,
            path: None,
            scroll: Smooth::default(),
            follow: true,
        };
        if job.has_progress() && !matches!(self.modal, Some(Modal::Remove(_))) {
            self.modal = Some(Modal::Job(id));
        }
        self.jobs.push(job);
        // Keep finished history bounded.
        while self.jobs.len() > 30 {
            match self.jobs.iter().position(|j| !j.running()) {
                Some(i) => {
                    self.jobs.remove(i);
                }
                None => break,
            }
        }
        vec![Effect::Spawn { id, root }]
    }

    fn on_event(&mut self, id: u64, ev: Event) {
        let now = self.now_ms;
        let Some(job) = self.job_mut(id) else { return };
        let mut toast = None;
        match ev {
            Event::Start { step } => job.steps.push(StepRow {
                name: step,
                state: StepState::Running { since_ms: now },
            }),
            Event::Done { step, took } => {
                let ms = took.as_secs_f64() * 1000.0;
                match job
                    .steps
                    .iter_mut()
                    .rev()
                    .find(|s| s.name == step && matches!(s.state, StepState::Running { .. }))
                {
                    Some(s) => s.state = StepState::Done { ms },
                    None => job.steps.push(StepRow {
                        name: step,
                        state: StepState::Done { ms },
                    }),
                }
            }
            Event::Skip { step, reason } => job.steps.push(StepRow {
                name: step,
                state: StepState::Skipped { reason },
            }),
            Event::Output { step, line } => job.push_log(LogLine {
                step: Some(step),
                text: fmt::clean_line(&line),
                kind: LogKind::Out,
            }),
            Event::Info { message } => job.push_log(LogLine {
                step: None,
                text: fmt::clean_line(&message),
                kind: LogKind::Info,
            }),
            Event::Warn { message } => {
                for s in job.steps.iter_mut() {
                    if matches!(s.state, StepState::Running { .. })
                        && message.starts_with(&format!("{} failed", s.name))
                    {
                        s.state = StepState::Failed;
                    }
                }
                for l in message.lines() {
                    job.push_log(LogLine {
                        step: None,
                        text: fmt::clean_line(l),
                        kind: LogKind::Warn,
                    });
                }
                if !job.has_progress() {
                    toast = Some(message.lines().next().unwrap_or("").to_string());
                }
            }
        }
        if let Some(t) = toast {
            self.toast(ToastKind::Warn, t);
        }
    }

    fn on_done(&mut self, id: u64, res: Result<Outcome, TaskError>) -> Vec<Effect> {
        let now = self.now_ms;
        let Some(job) = self.job_mut(id) else {
            return vec![];
        };
        job.ended_ms = Some(now);
        let failed = res.is_err();
        for s in &mut job.steps {
            if let StepState::Running { since_ms } = s.state {
                s.state = if failed {
                    StepState::Failed
                } else {
                    StepState::Done {
                        ms: now.saturating_sub(since_ms) as f64,
                    }
                };
            }
        }
        let elapsed = fmt::secs(job.elapsed_ms(now) as f64);
        let after = job.after;
        let repo = job.repo.clone();
        let task = job.task.clone();
        let mut effects = vec![];
        let mut toasts: Vec<(ToastKind, String)> = vec![];
        let summary: Result<String, String> = match res {
            Err(e) => {
                for l in e.message.lines() {
                    job.push_log(LogLine {
                        step: None,
                        text: fmt::clean_line(l),
                        kind: LogKind::Warn,
                    });
                }
                let first = e.message.lines().next().unwrap_or("failed").to_string();
                match &task {
                    Task::Gc { .. } => {
                        if let Some(Modal::Gc(g)) = &mut self.modal {
                            g.running = false;
                            g.error = Some(first.clone());
                        }
                    }
                    Task::Doctor => {
                        if let Some(Modal::Doctor(d)) = &mut self.modal {
                            d.error = Some(first.clone());
                        }
                    }
                    _ => {}
                }
                // A rewind refused because the clone is in use: say who, offer force.
                let busy = match &task {
                    Task::Rewind {
                        name,
                        id,
                        force: false,
                    } => match &e.refusal {
                        Some(r @ clove_core::Refusal::Busy { .. }) => {
                            Some((name.clone(), id.clone(), r.users()))
                        }
                        _ => None,
                    },
                    _ => None,
                };
                match busy {
                    Some((name, id, who)) if self.modal.is_none() => {
                        self.modal = Some(Modal::Rewind(RewindView {
                            name,
                            list: None,
                            cursor: 0,
                            busy: Some((id, who)),
                            focus_cancel: false,
                        }));
                    }
                    _ => toasts.push((ToastKind::Err, format!("{}: {first}", job_title(&task)))),
                }
                Err(first)
            }
            Ok(Outcome::Golden(m)) => {
                let s = format!(
                    "golden gen {} at {} in {elapsed}",
                    m.generation,
                    fmt::short_commit(&m.commit)
                );
                toasts.push((ToastKind::Ok, s.clone()));
                if m.dirty {
                    toasts.push((
                        ToastKind::Warn,
                        "warm steps modified tracked files; clones will start dirty".into(),
                    ));
                }
                Ok(s)
            }
            Ok(Outcome::Clone(info)) => {
                job.path = Some(info.path.clone());
                // The core's own timing: the TUI clock can miss a clone faster than a tick.
                let s = format!("{} ready in {}", info.name, fmt::secs(info.total_ms));
                toasts.push((ToastKind::Ok, s.clone()));
                if !info.failed_steps.is_empty() {
                    toasts.push((
                        ToastKind::Warn,
                        format!("setup failed: {} (clone is usable)", info.failed_steps.join(", ")),
                    ));
                }
                self.pending_select = Some(info.name.clone());
                Ok(s)
            }
            Ok(Outcome::RemovedWhenFree(users)) => {
                let s = format!(
                    "{} is in use by {}: removing it as soon as {} exit",
                    job.subject(),
                    users.join(", "),
                    if users.len() == 1 { "it" } else { "they" }
                );
                toasts.push((ToastKind::Info, s.clone()));
                Ok(s)
            }
            Ok(Outcome::Renamed(d)) => {
                let mut s = format!("renamed {} to {}", d.from, d.clone.name);
                if d.branch_renamed
                    && let (Some(old), Some(new)) = (&d.old_branch, &d.clone.branch)
                {
                    s.push_str(&format!(" · branch {old} → {new}"));
                }
                toasts.push((ToastKind::Ok, s.clone()));
                if let Some(note) = &d.branch_note {
                    toasts.push((ToastKind::Info, note.clone()));
                }
                self.pending_select = Some(d.clone.name.clone());
                Ok(s)
            }
            Ok(Outcome::Stopped(st)) => {
                let n = st.stopped.len();
                let mut s = format!("stopped {n} process{}", if n == 1 { "" } else { "es" });
                if !st.removed.is_empty() {
                    s.push_str(&format!("; removed {}", st.removed.join(", ")));
                }
                toasts.push((if n > 0 { ToastKind::Ok } else { ToastKind::Info }, s.clone()));
                if !st.running.is_empty() {
                    toasts.push((
                        ToastKind::Warn,
                        format!(
                            "{} still running: x on it, then k forces",
                            st.running
                                .iter()
                                .map(|p| format!("pid {p}"))
                                .collect::<Vec<_>>()
                                .join(", ")
                        ),
                    ));
                }
                for r in &st.refused {
                    toasts.push((ToastKind::Info, format!("kept pid {}: {}", r.pid, r.reason)));
                }
                self.procs_ms = None;
                Ok(s)
            }
            Ok(Outcome::Removed) => {
                let s = match job.forks().len() {
                    0 => format!("removed {}", job.subject()),
                    1 => format!("removed {} and its fork", job.subject()),
                    n => format!("removed {} and its {n} forks", job.subject()),
                };
                toasts.push((ToastKind::Ok, s.clone()));
                Ok(s)
            }
            Ok(Outcome::Checkpointed(cp)) => {
                let s = format!(
                    "checkpoint {} of {} in {}",
                    cp.meta.id,
                    cp.meta.clone,
                    fmt::secs(cp.meta.took_ms)
                );
                toasts.push((ToastKind::Ok, s.clone()));
                Ok(s)
            }
            Ok(Outcome::Rewound(rw)) => {
                let mut s = format!("{} is back at {}", rw.clone, rw.to);
                if rw.saved.is_some() {
                    s.push_str("; b, then before-rewind, undoes it");
                }
                toasts.push((ToastKind::Ok, s.clone()));
                Ok(s)
            }
            Ok(Outcome::Forked(info)) => {
                job.path = Some(info.path.clone());
                let from = job.target().unwrap_or("").to_string();
                let s = format!("forked {from} as {} in {}", info.name, fmt::secs(info.total_ms));
                toasts.push((ToastKind::Ok, s.clone()));
                self.pending_select = Some(info.name.clone());
                // Unfold the lineage the fork lands in, so it shows.
                let mut up: Vec<String> = vec![from.clone()];
                if let Some(d) = self.data.get(&repo) {
                    let f = lineage::Forest::new(&d.clones);
                    let mut p = f.parent(&from);
                    while let Some(n) = p {
                        if up.iter().any(|u| u == n) {
                            break;
                        }
                        up.push(n.to_string());
                        p = f.parent(n);
                    }
                }
                let folds = self.folds.entry(repo.clone()).or_default();
                for n in &up {
                    folds.set(n, true);
                }
                Ok(s)
            }
            Ok(Outcome::Mounted(p)) => {
                let name = job.target().unwrap_or("").to_string();
                match after {
                    After::Cd => self.exit = Some(Exit::Cd(p)),
                    After::Open => effects.push(Effect::OpenEditor(p)),
                    After::Nothing => toasts.push((ToastKind::Ok, format!("mounted {name}"))),
                }
                Ok(format!("mounted {name}"))
            }
            Ok(Outcome::Updated(u)) => {
                use clove_core::update::Update;
                let name = job.target().unwrap_or("").to_string();
                let (kind, s) = match u {
                    None => (
                        ToastKind::Ok,
                        format!("{name}: back where it was before the update"),
                    ),
                    Some(Update::UpToDate { base }) => {
                        (ToastKind::Info, format!("{name} is up to date with {base}"))
                    }
                    Some(Update::Updated {
                        base,
                        commits,
                        hint,
                        failed_steps,
                        ..
                    }) => {
                        let mut s = format!("{name} is on {base}");
                        if let Some(n) = commits {
                            s.push_str(&format!(" ({n} new commit{})", if n == 1 { "" } else { "s" }));
                        }
                        if !failed_steps.is_empty() {
                            s.push_str(&format!("; setup failed: {}", failed_steps.join(", ")));
                        }
                        if let Some(h) = hint {
                            s.push_str(&format!("; {h}"));
                        }
                        let kind = if failed_steps.is_empty() {
                            ToastKind::Ok
                        } else {
                            ToastKind::Warn
                        };
                        (kind, s)
                    }
                    Some(Update::Conflict { strategy, files, .. }) => {
                        let resolver = self.current().and_then(|d| d.config.update.resolver.clone());
                        if let (Some(r), Some(root)) = (&resolver, self.current().map(|d| d.root.clone()))
                            && self.modal.is_none()
                        {
                            self.modal = Some(Modal::ResolveOffer(ResolveOffer {
                                root,
                                name: name.clone(),
                                strategy,
                                files: files.clone(),
                                who: clove_core::update::resolver_name(r),
                                focus_no: false,
                            }));
                        }
                        let who = resolver
                            .map(|r| format!("R resolves with {}, ", clove_core::update::resolver_name(&r)))
                            .unwrap_or_default();
                        let files = match files.len() {
                            1 => files[0].rsplit('/').next().unwrap_or(&files[0]).to_string(),
                            n => format!("{n} files"),
                        };
                        (
                            ToastKind::Warn,
                            format!(
                                "{name}: {} stopped on conflicts ({files}). {who}or fix them, then U continues, X aborts",
                                strategy.word(),
                            ),
                        )
                    }
                };
                toasts.push((kind, s.clone()));
                Ok(s)
            }
            Ok(Outcome::Unmounted) => {
                let s = format!("unmounted {}", job.target().unwrap_or(""));
                toasts.push((ToastKind::Ok, s.clone()));
                Ok(s)
            }
            Ok(Outcome::Gc(cleanup)) => {
                let apply = matches!(task, Task::Gc { apply: true });
                if apply {
                    let wt = cleanup.removed_worktrees.len();
                    let n = cleanup.removed.len() + wt + cleanup.leftovers.len();
                    toasts.push((
                        ToastKind::Ok,
                        match (cleanup.removed.len(), wt, cleanup.leftovers.len()) {
                            (0, 0, 0) => "nothing to clean".to_string(),
                            (c, 0, 0) => format!("removed {c} merged clone{}", if c == 1 { "" } else { "s" }),
                            (0, w, 0) => {
                                format!("removed {w} merged worktree{}", if w == 1 { "" } else { "s" })
                            }
                            _ => format!("cleaned {n} item{}", if n == 1 { "" } else { "s" }),
                        },
                    ));
                }
                if let Some(Modal::Gc(g)) = &mut self.modal {
                    g.running = false;
                    g.applied = apply;
                    g.result = Some(cleanup);
                }
                Ok(String::new())
            }
            Ok(Outcome::ShellInstalled(path, changed)) => {
                let s = if changed {
                    format!("added to {}; open a new terminal to use it", fmt::tilde(&path))
                } else {
                    format!("already in {}; open a new terminal to use it", fmt::tilde(&path))
                };
                toasts.push((ToastKind::Ok, s.clone()));
                Ok(s)
            }
            Ok(Outcome::Service(on)) => {
                self.service = Some(on);
                let s = if on {
                    "service installed: refreshes on fetch, remounts at login"
                } else {
                    "service removed"
                };
                toasts.push((ToastKind::Ok, s.to_string()));
                Ok(s.to_string())
            }
            Ok(Outcome::Agents {
                state,
                install,
                opencode_skipped,
                skipped_foreign,
            }) => {
                self.agents = state;
                let (kind, s) = if install && state == Some(clove_core::agents::State::Installed) {
                    (
                        ToastKind::Ok,
                        "coding agents now know clove; restart their sessions to pick it up",
                    )
                } else if install {
                    (ToastKind::Info, "coding agent setup needs attention")
                } else {
                    (ToastKind::Ok, "clove taken out of agent instructions")
                };
                toasts.push((kind, s.to_string()));
                if skipped_foreign > 0 {
                    toasts.push((
                        ToastKind::Warn,
                        format!(
                            "skipped {skipped_foreign} existing file{} not written by clove",
                            if skipped_foreign == 1 { "" } else { "s" }
                        ),
                    ));
                }
                if opencode_skipped {
                    toasts.push((
                        ToastKind::Warn,
                        clove_core::agents::OPENCODE_SKIPPED_NOTICE.to_string(),
                    ));
                }
                Ok(s.to_string())
            }
            Ok(Outcome::Doctor(checks)) => {
                if let Some(Modal::Doctor(d)) = &mut self.modal {
                    d.checks = Some(checks);
                }
                Ok(String::new())
            }
            Ok(Outcome::Upgraded(u)) => {
                let s = match u.to {
                    Some(to) if clove_core::upgrade::newer(&to, &u.from) => {
                        let s = format!("clove {} → {to}: quit and reopen the TUI to use it", u.from);
                        self.upgraded_to = Some(to);
                        s
                    }
                    Some(to) => format!("clove {to}: no newer CLI in the tap"),
                    None => "upgraded".into(),
                };
                if let Some(v) = &u.app_pending {
                    toasts.push((
                        ToastKind::Warn,
                        format!(
                            "the app's v{v} isn't in the tap yet (Apple is notarizing it): update it later"
                        ),
                    ));
                }
                toasts.push((ToastKind::Ok, s.clone()));
                Ok(s)
            }
        };
        if let Some(job) = self.job_mut(id) {
            job.result = Some(summary);
        }
        // The open progress view already shows how it went.
        let watching = matches!(self.modal, Some(Modal::Job(j)) if j == id);
        for (k, t) in toasts {
            if !(watching && k == ToastKind::Ok) {
                self.toast(k, t);
            }
        }
        if self.repo().is_some_and(|r| r.root == repo)
            && !matches!(
                task,
                Task::Doctor
                    | Task::Service { .. }
                    | Task::Agents { .. }
                    | Task::ShellInstall
                    | Task::Upgrade
            )
        {
            effects.push(Effect::Load);
        }
        effects
    }

    pub fn on_msg(&mut self, msg: Msg) -> Vec<Effect> {
        match msg {
            Msg::Diff { root, name, result } => {
                self.on_diff(root, name, result);
                vec![]
            }
            Msg::DiffHighlighted => vec![],
            Msg::Loaded {
                root,
                data,
                repos,
                service,
                agents,
            } => {
                self.loading = false;
                self.service = Some(service);
                self.agents = agents;
                // A load for a repo we switched away from: reload the current one now.
                let current = self.repo().is_some_and(|r| r.root == root);
                self.loaded_ms = (current && !self.reload_queued).then_some(self.now_ms);
                self.reload_queued = false;
                self.merge_repos(repos);
                match data {
                    Ok(d) => {
                        self.errors.remove(&root);
                        self.apply_data(*d);
                    }
                    Err(e) => {
                        self.errors.insert(root, e);
                    }
                }
                vec![]
            }
            Msg::FsChanged => {
                if self.loading {
                    self.reload_queued = true;
                } else {
                    self.loaded_ms = None;
                }
                vec![]
            }
            Msg::Preview(d) => {
                if !self.data.contains_key(&d.root) {
                    self.apply_data(*d);
                }
                vec![]
            }
            Msg::PrsChecked => {
                self.loaded_ms = None;
                vec![]
            }
            Msg::Upgrade { status, forced } => {
                if forced {
                    match (&status.error, &status.latest) {
                        (Some(e), _) => {
                            self.toast(ToastKind::Err, format!("couldn't check for a new clove: {e}"))
                        }
                        (None, Some(l)) if status.available => self.toast(
                            ToastKind::Info,
                            format!("clove {} is available: K upgrades", l.version),
                        ),
                        _ => self.toast(ToastKind::Ok, format!("clove {} is up to date", status.current)),
                    }
                }
                self.upgrade = Some(status);
                vec![]
            }
            Msg::Refs {
                root,
                refs,
                candidates,
            } => {
                self.refs_root = Some(root);
                self.refs = refs;
                self.candidates = candidates;
                self.refs_changed_for_fork();
                vec![]
            }
            Msg::Procs { root, result } => {
                self.on_procs(root, result);
                vec![]
            }
            Msg::Sessions { root, result } => {
                self.on_sessions(root, result);
                vec![]
            }
            Msg::Checkpoints { root, name, result } => {
                self.on_checkpoints(root, name, result);
                vec![]
            }
            Msg::Event(id, ev) => {
                self.on_event(id, ev);
                vec![]
            }
            Msg::Done(id, res) => {
                let fx = self.on_done(id, res);
                if self.quitting && self.running().next().is_none() {
                    self.exit = Some(Exit::Quit);
                }
                fx
            }
            Msg::ReposFound(found) => {
                self.on_repos_found(found);
                vec![]
            }
            Msg::InitPreview { path, result } => {
                self.on_init_preview(path, result);
                vec![]
            }
        }
    }

    /// Stores freshly loaded data, keeping the selection on the same clone.
    pub fn apply_data(&mut self, d: RepoData) {
        let is_current = self.repo().is_some_and(|r| r.root == d.root);
        if is_current {
            self.watch = Some(d.watch.clone());
        }
        let keep = self.selected_clone().map(|c| c.name.clone());
        let keep_wt = self.selected_worktree().map(|w| w.path.clone());
        if let Some(t) = self.repos.iter_mut().find(|t| t.root == d.root) {
            t.summary = Some(d.summary.clone());
        }
        let newest = d.history.first().map_or(0, |e| e.at);
        if let Some(prev) = self.seen_removal.insert(d.root.clone(), newest) {
            let fresh: Vec<String> = d
                .history
                .iter()
                .take_while(|e| e.at > prev)
                .filter(|e| e.by == clove_core::history::By::AutoPrune)
                .map(|e| e.summary(self.now_unix))
                .collect();
            for s in fresh {
                self.toast(ToastKind::Info, s);
            }
        }
        self.data.insert(d.root.clone(), d);
        if !is_current {
            return;
        }
        let want = self.pending_select.take().or(keep);
        let vis = self.visible();
        if let Some(w) = want
            && let Some(i) = vis.iter().position(|c| c.name == w)
        {
            self.selected = i;
        } else if let Some(p) = keep_wt
            && let Some(i) = self.visible_worktrees().iter().position(|w| w.path == p)
        {
            self.selected = vis.len() + i;
        }
        let n = self.rows();
        self.selected = self.selected.min(n.saturating_sub(1));
        // Marks on rows that went away go too.
        if let Some(d) = self.current() {
            let live = |m: &Mark| match m {
                Mark::Clone(n) => d.clones.iter().any(|c| &c.name == n),
                Mark::Worktree(p) => d.worktrees.iter().any(|w| &w.path == p),
            };
            let marks: Vec<Mark> = self.marks.iter().filter(|m| live(m)).cloned().collect();
            self.marks = marks;
        }
    }

    /// Adds repos clove learned about (e.g. after an init) without reordering,
    /// and takes their fresh summaries.
    fn merge_repos(&mut self, repos: Vec<RepoTab>) {
        for r in repos {
            match self.repos.iter_mut().find(|x| x.root == r.root) {
                Some(x) => {
                    if r.summary.is_some() {
                        x.summary = r.summary;
                    }
                }
                None => self.repos.push(r),
            }
        }
    }

    // ---- input ---------------------------------------------------------

    pub fn on_input(&mut self, ev: TermEvent) -> Vec<Effect> {
        if matches!(ev, TermEvent::Key(_) | TermEvent::Paste(_)) {
            self.tip_hidden = true;
        }
        match ev {
            TermEvent::FocusGained => {
                self.focused = true;
                vec![]
            }
            TermEvent::FocusLost => {
                self.focused = false;
                vec![]
            }
            TermEvent::Key(k) if k.kind != KeyEventKind::Release => self.on_key(k),
            TermEvent::Mouse(m) => self.on_mouse(m),
            TermEvent::Paste(s) => {
                if let Some(Modal::New(_)) = &self.modal {
                    self.new_paste(&s);
                } else if let Some(Modal::AddRepo(_)) = &self.modal {
                    self.add_repo_paste(&s);
                } else if self.filtering {
                    self.filter.extend(s.chars().filter(|c| !c.is_control()));
                    self.selected = 0;
                }
                vec![]
            }
            _ => vec![],
        }
    }

    pub fn on_key(&mut self, k: KeyEvent) -> Vec<Effect> {
        if k.code == KeyCode::Char('c') && k.modifiers.contains(KeyModifiers::CONTROL) {
            self.request_quit();
            return vec![];
        }
        if self.modal.is_some() {
            return self.on_modal_key(k);
        }
        if self.filtering {
            return self.on_filter_key(k);
        }
        self.on_main_key(k)
    }

    /// Quits now, or once running operations finish: killing a refresh or a
    /// clone halfway leaves leftovers. Asking twice quits regardless.
    pub fn request_quit(&mut self) {
        let running: Vec<String> = self.running().map(|j| j.title()).collect();
        if running.is_empty() || self.quitting {
            self.exit = Some(Exit::Quit);
            return;
        }
        self.quitting = true;
        let what = match running.as_slice() {
            [one] => one.clone(),
            many => format!("{} operations", many.len()),
        };
        self.toast(
            ToastKind::Warn,
            format!("waiting for {what} to finish; q again quits now"),
        );
    }

    fn on_filter_key(&mut self, k: KeyEvent) -> Vec<Effect> {
        match k.code {
            KeyCode::Esc => {
                self.filtering = false;
                self.filter.clear();
                self.selected = 0;
            }
            KeyCode::Enter => self.filtering = false,
            KeyCode::Backspace => {
                if self.filter.pop().is_none() {
                    self.filtering = false;
                }
                self.selected = 0;
            }
            KeyCode::Up | KeyCode::Down | KeyCode::PageUp | KeyCode::PageDown => {
                return self.on_main_key(k);
            }
            KeyCode::Char('u') if k.modifiers.contains(KeyModifiers::CONTROL) => {
                self.filter.clear();
                self.selected = 0;
            }
            KeyCode::Char(c) if !k.modifiers.contains(KeyModifiers::CONTROL) => {
                self.filter.push(c);
                self.selected = 0;
            }
            _ => {}
        }
        vec![]
    }

    fn move_sel(&mut self, delta: isize) {
        let n = self.rows();
        if n == 0 {
            self.selected = 0;
            return;
        }
        let i = self.selected as isize + delta;
        self.selected = i.clamp(0, n as isize - 1) as usize;
    }

    pub fn switch_repo(&mut self, idx: usize) -> Vec<Effect> {
        if idx >= self.repos.len() || idx == self.repo_idx {
            return vec![];
        }
        self.repo_idx = idx;
        self.selected = 0;
        self.marks.clear();
        self.filter.clear();
        self.filtering = false;
        self.list_scroll = Smooth::default();
        self.wt_scroll = Smooth::default();
        self.loaded_ms = None;
        if self.loading {
            // The in-flight load is for the old repo; let the next tick reload.
            return vec![];
        }
        vec![Effect::Load]
    }

    fn on_main_key(&mut self, k: KeyEvent) -> Vec<Effect> {
        let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
        let page = self.list_height.max(1) as isize;
        match k.code {
            KeyCode::Esc if !self.marks.is_empty() => self.marks.clear(),
            KeyCode::Char('q') | KeyCode::Esc => {
                if !self.filter.is_empty() {
                    self.filter.clear();
                    self.selected = 0;
                } else {
                    self.request_quit();
                }
            }
            KeyCode::Up | KeyCode::Char('k') => self.move_sel(-1),
            KeyCode::Down | KeyCode::Char('j') => self.move_sel(1),
            KeyCode::PageUp => self.move_sel(-page),
            KeyCode::PageDown => self.move_sel(page),
            KeyCode::Home => self.selected = 0,
            KeyCode::End => self.move_sel(isize::MAX / 2),
            KeyCode::Tab | KeyCode::Char(']') if !self.repos.is_empty() => {
                return self.switch_repo((self.repo_idx + 1) % self.repos.len());
            }
            KeyCode::BackTab | KeyCode::Char('[') if !self.repos.is_empty() => {
                let n = self.repos.len();
                return self.switch_repo((self.repo_idx + n - 1) % n);
            }
            KeyCode::Char(c @ '1'..='9') => {
                return self.switch_repo(c as usize - '1' as usize);
            }
            KeyCode::Char('r') if ctrl => {
                // A manual reload asks git again instead of trusting the memo.
                clove_core::memo::clear();
                self.procs_ms = None;
                self.sessions_ms = None;
                return vec![Effect::Load, Effect::CheckPrs { force: true }];
            }
            KeyCode::Char('n') | KeyCode::Char('a') => return self.open_new(),
            KeyCode::Char('d') | KeyCode::Delete => self.open_remove(),
            KeyCode::Char(' ') => self.toggle_mark(),
            KeyCode::Char('m') => return self.mount_selected(After::Nothing),
            KeyCode::Char('u') => return self.unmount_selected(),
            KeyCode::Char('U') => return self.update_selected(false),
            KeyCode::Char('X') => return self.update_selected(true),
            KeyCode::Char('R') => return self.resolve_selected(),
            KeyCode::Char('r') => return self.refresh(),
            KeyCode::Char('i') => return self.init(),
            KeyCode::Char('A') | KeyCode::Char('+') => return self.open_add_repo(),
            KeyCode::Enter => return self.cd_selected(),
            KeyCode::Char('o') => return self.open_selected(),
            KeyCode::Char('c') if self.selected_clone().is_some() => return self.checkpoint_selected(),
            KeyCode::Char('c') => self.open_adopt(),
            KeyCode::Char('b') => return self.open_rewind(),
            KeyCode::Char('p') => return self.open_procs(),
            KeyCode::Char('J') => self.open_sessions(),
            KeyCode::Char('f') => return self.open_fork(),
            KeyCode::Left => self.fork_key(false),
            KeyCode::Right => self.fork_key(true),
            KeyCode::Char('*') => self.toggle_all_forks(),
            KeyCode::Char('N') => self.open_rename(),
            KeyCode::Char('/') => {
                self.filtering = true;
            }
            KeyCode::Char('?') => self.modal = Some(Modal::Help),
            KeyCode::Char('v') => return self.open_diff(),
            KeyCode::Char('g') => return self.open_gc(),
            KeyCode::Char('L') => self.modal = Some(Modal::Removals(RemovalsView::default())),
            KeyCode::Char('t') => self.open_stats(),
            KeyCode::Char('D') => return self.open_doctor(),
            KeyCode::Char('K') => return self.upgrade_key(),
            KeyCode::Char('s') | KeyCode::Char(',') => self.open_settings(),
            KeyCode::Char('<' | '>' | '{' | '}' | '=') => return self.resize_key(k.code),
            KeyCode::Char('l') => self.open_last_job(),
            _ => {}
        }
        vec![]
    }

    /// `<` `>` move the detail panel's border, `{` `}` the sidebar's, `=`
    /// resets every panel. Applies to the layout last drawn.
    fn resize_key(&mut self, code: KeyCode) -> Vec<Effect> {
        let (id, pane, delta) = match code {
            KeyCode::Char('=') => {
                self.panes.reset_all();
                return vec![Effect::SaveLayout];
            }
            KeyCode::Char('{') => (SplitId::Body, panes::SIDEBAR, -2),
            KeyCode::Char('}') => (SplitId::Body, panes::SIDEBAR, 2),
            KeyCode::Char(c) => {
                let d = if c == '<' { -1 } else { 1 };
                if self.panes.body.shown(panes::DETAIL) {
                    (SplitId::Body, panes::DETAIL, 2 * d)
                } else {
                    (SplitId::Stack, panes::STACK_DETAIL, d)
                }
            }
            _ => return vec![],
        };
        if id == SplitId::Body && !self.panes.body.shown(pane) {
            return vec![];
        }
        if self.panes.get_mut(id).move_divider(pane, delta) {
            vec![Effect::SaveLayout]
        } else {
            vec![]
        }
    }

    // ---- forks and checkpoints -------------------------------------------

    /// ← folds the selected clone's forks, else goes to its parent; → unfolds
    /// them, else goes to its first fork.
    fn fork_key(&mut self, right: bool) {
        let rows = self.tree();
        let Some(row) = rows.get(self.selected) else {
            return;
        };
        let name = row.clone.name.clone();
        let (forks, open, parent) = (row.forks, row.open, row.parent.map(str::to_string));
        let next_is_kid = rows
            .get(self.selected + 1)
            .is_some_and(|r| r.parent == Some(name.as_str()));
        let Some(root) = self.root() else { return };
        let filtered = !self.filter.is_empty();
        match (right, forks > 0, open) {
            (false, true, true) if !filtered => self.folds.entry(root).or_default().set(&name, false),
            (false, _, _) => {
                if let Some(p) = parent {
                    self.select_clone(&p);
                }
            }
            (true, true, false) => self.folds.entry(root).or_default().set(&name, true),
            (true, true, true) if next_is_kid => self.selected += 1,
            _ => {}
        }
    }

    /// `*`: unfolds every lineage, or folds them all when all are open.
    fn toggle_all_forks(&mut self) {
        let Some(d) = self.current() else { return };
        let keep = self.selected_clone().map(|c| c.name.clone());
        let empty = Folds::default();
        let folds = self.folds.get(&d.root).unwrap_or(&empty);
        let f = lineage::Forest::new(&d.clones);
        let parents: Vec<String> = d
            .clones
            .iter()
            .filter(|c| !f.kids(&c.name).is_empty())
            .map(|c| c.name.clone())
            .collect();
        if parents.is_empty() {
            return;
        }
        let all_open = parents.iter().all(|p| !lineage::folded(&f, p, folds));
        let root = d.root.clone();
        let folds = self.folds.entry(root).or_default();
        for p in &parents {
            folds.set(p, !all_open);
        }
        if let Some(n) = keep {
            self.select_clone(&n);
        }
    }

    /// Selects clone `name`, or its nearest listed ancestor when folded away.
    fn select_clone(&mut self, name: &str) {
        let Some(d) = self.current() else { return };
        let f = lineage::Forest::new(&d.clones);
        let mut chain = vec![name.to_string()];
        let mut p = f.parent(name);
        while let Some(n) = p {
            if chain.iter().any(|c| c == n) {
                break;
            }
            chain.push(n.to_string());
            p = f.parent(n);
        }
        let vis: Vec<String> = self.visible().iter().map(|c| c.name.clone()).collect();
        if let Some(i) = chain.iter().find_map(|n| vis.iter().position(|v| v == n)) {
            self.selected = i;
        }
    }

    /// `c` on a clone: a checkpoint of it as it is now.
    fn checkpoint_selected(&mut self) -> Vec<Effect> {
        let Some(c) = self.selected_clone().cloned() else {
            return vec![];
        };
        if self.busy(&c.name).is_some() {
            return vec![];
        }
        self.spawn(Task::Checkpoint { name: c.name }, After::Nothing)
    }

    /// The selected row's mark, if it can have one.
    pub fn selected_mark(&self) -> Option<Mark> {
        if let Some(w) = self.selected_worktree() {
            return Some(Mark::Worktree(w.path.clone()));
        }
        self.selected_clone().map(|c| Mark::Clone(c.name.clone()))
    }

    pub fn marked(&self, m: &Mark) -> bool {
        self.marks.contains(m)
    }

    fn toggle_mark(&mut self) {
        let Some(m) = self.selected_mark() else {
            return;
        };
        if let Some(i) = self.marks.iter().position(|x| *x == m) {
            self.marks.remove(i);
        } else {
            self.marks.push(m);
        }
    }

    fn mount_selected(&mut self, after: After) -> Vec<Effect> {
        if self.selected_worktree().is_some() {
            self.toast(ToastKind::Info, "a plain git worktree has nothing to mount");
            return vec![];
        }
        let Some(c) = self.selected_clone().cloned() else {
            return vec![];
        };
        if self.busy(&c.name).is_some() {
            return vec![];
        }
        if c.mounted && after == After::Nothing {
            self.toast(ToastKind::Info, format!("{} is already mounted", c.name));
            return vec![];
        }
        self.spawn(Task::Mount { name: c.name }, after)
    }

    /// `U` updates the clone onto the latest base, or finishes an update
    /// stopped on conflicts; `X` undoes a stopped one.
    fn update_selected(&mut self, abort: bool) -> Vec<Effect> {
        if self.selected_worktree().is_some() {
            self.toast(
                ToastKind::Info,
                "update works on clones; c makes this worktree one",
            );
            return vec![];
        }
        let Some(c) = self.selected_clone().cloned() else {
            return vec![];
        };
        if self.busy(&c.name).is_some() {
            return vec![];
        }
        let step = match (abort, c.operation.is_some()) {
            (true, true) => UpdateStep::Abort,
            (true, false) => {
                self.toast(ToastKind::Info, format!("{} has no update to abort", c.name));
                return vec![];
            }
            (false, true) => UpdateStep::Continue,
            (false, false) => UpdateStep::Run,
        };
        self.spawn(Task::Update { name: c.name, step }, After::Nothing)
    }

    /// `R` on a clone stopped on conflicts: hand them to the resolver.
    fn resolve_selected(&mut self) -> Vec<Effect> {
        let Some(c) = self.selected_clone().cloned() else {
            return vec![];
        };
        if c.operation.is_none() {
            self.toast(ToastKind::Info, format!("{} has no conflicts to resolve", c.name));
            return vec![];
        }
        let Some(d) = self.current() else { return vec![] };
        if d.config.update.resolver.is_none() {
            self.toast(ToastKind::Info, "update.resolver is off");
            return vec![];
        }
        vec![Effect::Resolve {
            root: d.root.clone(),
            name: c.name,
        }]
    }

    fn unmount_selected(&mut self) -> Vec<Effect> {
        if self.selected_worktree().is_some() {
            self.toast(ToastKind::Info, "a plain git worktree has nothing to unmount");
            return vec![];
        }
        let Some(c) = self.selected_clone().cloned() else {
            return vec![];
        };
        if self.busy(&c.name).is_some() {
            return vec![];
        }
        if !c.mounted {
            self.toast(ToastKind::Info, format!("{} is not mounted", c.name));
            return vec![];
        }
        self.spawn(Task::Unmount { name: c.name }, After::Nothing)
    }

    fn refresh(&mut self) -> Vec<Effect> {
        if let Some(j) = self.golden_job() {
            let id = j.id;
            self.modal = Some(Modal::Job(id));
            return vec![];
        }
        if self.current().is_none() {
            return vec![];
        }
        if !self.has_golden() {
            self.toast(ToastKind::Info, "no golden image yet: press i to build it");
            return vec![];
        }
        self.spawn(Task::Refresh, After::Nothing)
    }

    fn init(&mut self) -> Vec<Effect> {
        if let Some(j) = self.golden_job() {
            let id = j.id;
            self.modal = Some(Modal::Job(id));
            return vec![];
        }
        if self.current().is_none() {
            return vec![];
        }
        if self.has_golden() {
            self.toast(ToastKind::Info, "golden image exists; r refreshes it");
            return vec![];
        }
        self.spawn(Task::Init, After::Nothing)
    }

    fn cd_selected(&mut self) -> Vec<Effect> {
        if let Some(w) = self.selected_worktree().cloned() {
            if w.missing {
                self.toast(ToastKind::Warn, format!("{} is gone from disk", w.name));
            } else {
                self.exit = Some(Exit::Cd(w.path));
            }
            return vec![];
        }
        let Some(c) = self.selected_clone().cloned() else {
            return vec![];
        };
        if self.busy(&c.name).is_some() {
            return vec![];
        }
        if c.mounted {
            self.exit = Some(Exit::Cd(c.path));
            vec![]
        } else {
            self.spawn(Task::Mount { name: c.name }, After::Cd)
        }
    }

    fn open_selected(&mut self) -> Vec<Effect> {
        if let Some(w) = self.selected_worktree().cloned() {
            return if w.missing {
                vec![]
            } else {
                vec![Effect::OpenEditor(w.path)]
            };
        }
        let Some(c) = self.selected_clone().cloned() else {
            return vec![];
        };
        if self.busy(&c.name).is_some() {
            return vec![];
        }
        if c.mounted {
            vec![Effect::OpenEditor(c.path)]
        } else {
            self.spawn(Task::Mount { name: c.name }, After::Open)
        }
    }

    pub(crate) fn on_modal_key(&mut self, k: KeyEvent) -> Vec<Effect> {
        let Some(modal) = self.modal.take() else {
            return vec![];
        };
        let (keep, effects) = match modal {
            Modal::Help => help_key(k),
            Modal::New(f) => self.new_form_key(f, k),
            Modal::Remove(f) => self.remove_form_key(f, k),
            Modal::Adopt(f) => self.adopt_key(f, k),
            Modal::Rewind(v) => self.rewind_key(v, k),
            Modal::Procs(v) => self.procs_key(v, k),
            Modal::Sessions(v) => self.sessions_key(v, k),
            Modal::Fork(f) => self.fork_key_input(f, k),
            Modal::Rename(f) => self.rename_key(f, k),
            Modal::Gc(g) => self.gc_key(g, k),
            Modal::Doctor(d) => self.doctor_key(d, k),
            Modal::Removals(v) => self.removals_key(v, k),
            Modal::Stats(v) => self.stats_key(v, k),
            Modal::ResolveOffer(o) => self.resolve_offer_key(o, k),
            Modal::Settings(v) => self.settings_key(v, k),
            Modal::Diff(v) => self.diff_key(v, k),
            Modal::Job(id) => self.job_key(id, k),
            Modal::AddRepo(v) => self.add_repo_key(v, k),
        };
        // A handler may have opened another modal (or exited); don't clobber it.
        if self.modal.is_none() {
            self.modal = keep;
        }
        effects
    }

    fn on_mouse(&mut self, m: MouseEvent) -> Vec<Effect> {
        let pos = Position::new(m.column, m.row);
        if !matches!(m.kind, MouseEventKind::Moved | MouseEventKind::Drag(_)) {
            self.tip_hidden = true;
        }
        let hit = self
            .hits
            .iter()
            .rev()
            .find(|(r, _)| r.contains(pos))
            .map(|(_, h)| *h);
        match m.kind {
            MouseEventKind::ScrollUp | MouseEventKind::ScrollDown => {
                let d: isize = if m.kind == MouseEventKind::ScrollUp { -1 } else { 1 };
                // The wheel goes to the innermost scrollable region under it.
                let target = self
                    .hits
                    .iter()
                    .rev()
                    .find(|(r, h)| {
                        r.contains(pos)
                            && matches!(
                                h,
                                Hit::ScrollList
                                    | Hit::ScrollLog
                                    | Hit::ScrollDoctor
                                    | Hit::ScrollRemovals
                                    | Hit::ScrollSettings
                                    | Hit::ScrollDiff
                                    | Hit::ScrollDiffList
                            )
                    })
                    .map(|(_, h)| *h);
                match target {
                    Some(Hit::ScrollList) if self.modal.is_none() => self.move_sel(d),
                    Some(Hit::ScrollLog) => self.job_wheel(d),
                    Some(Hit::ScrollSettings) => self.settings_wheel(d),
                    Some(h @ (Hit::ScrollDiff | Hit::ScrollDiffList)) => {
                        self.diff_wheel(h == Hit::ScrollDiffList, d)
                    }
                    Some(Hit::ScrollRemovals) => self.removals_wheel(d),
                    Some(Hit::ScrollDoctor) => self.doctor_wheel(d),
                    _ => {}
                }
                vec![]
            }
            MouseEventKind::Down(MouseButton::Left) => match hit {
                Some(Hit::Key(code, mods)) => self.on_key(KeyEvent::new(code, mods)),
                Some(Hit::Dismiss) => self.on_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)),
                Some(Hit::Repo(i)) if self.modal.is_none() => self.switch_repo(i),
                Some(Hit::Row(i)) if self.modal.is_none() => {
                    let double = self
                        .last_click
                        .is_some_and(|(t, r)| r == i && self.now_ms.saturating_sub(t) < DOUBLE_CLICK_MS);
                    self.selected = i;
                    self.last_click = Some((self.now_ms, i));
                    if double {
                        self.last_click = None;
                        return self.cd_selected();
                    }
                    vec![]
                }
                Some(Hit::DiffEntry(i)) => {
                    self.diff_entry_click(i);
                    vec![]
                }
                Some(Hit::Suggestion(i)) => {
                    self.new_suggestion_click(i);
                    vec![]
                }
                Some(Hit::Field(i)) => {
                    self.new_field_click(i);
                    vec![]
                }
                Some(Hit::SettingsRow(a)) => {
                    self.settings_row_click(a);
                    vec![]
                }
                Some(Hit::SettingsLayer(l)) => {
                    self.settings_layer_click(l);
                    vec![]
                }
                Some(Hit::RemoveRow(item)) => {
                    self.remove_row_click(item);
                    vec![]
                }
                Some(Hit::RenameRow(item)) => self.rename_row_click(item),
                Some(Hit::Candidate(i)) => self.add_repo_click(i),
                Some(Hit::Toast(i)) => {
                    if i < self.toasts.len() {
                        self.toasts.remove(i);
                    }
                    vec![]
                }
                Some(Hit::Divider(id, pane)) => {
                    match self.panes.get_mut(id).press(pane, pos, self.now_ms) {
                        crate::split::Press::Reset => return vec![Effect::SaveLayout],
                        crate::split::Press::Drag => self.dragging = Some(id),
                    }
                    vec![]
                }
                _ => vec![],
            },
            MouseEventKind::Drag(MouseButton::Left) if self.dragging.is_some() => {
                self.hover = Some(pos);
                if let Some(id) = self.dragging {
                    self.panes.get_mut(id).drag_to(pos);
                }
                vec![]
            }
            MouseEventKind::Up(MouseButton::Left) if self.dragging.is_some() => {
                self.hover = Some(pos);
                match self.dragging.take() {
                    Some(id) if self.panes.get_mut(id).release() => vec![Effect::SaveLayout],
                    _ => vec![],
                }
            }
            MouseEventKind::Moved | MouseEventKind::Drag(_) => {
                // Moving within what a showing or pending tooltip is about keeps it.
                let same_tip = !self.tip_hidden
                    && self
                        .hover
                        .and_then(|h| self.tips.iter().rev().find(|(r, _)| r.contains(h)))
                        .is_some_and(|(r, _)| r.contains(pos));
                if self.hover != Some(pos) && !same_tip {
                    self.hover_ms = self.now_ms;
                    self.tip_hidden = false;
                }
                self.hover = Some(pos);
                vec![]
            }
            _ => vec![],
        }
    }
}

fn job_title(t: &Task) -> String {
    match t {
        Task::Init => "init".into(),
        Task::Refresh => "refresh".into(),
        Task::New(_) => "new".into(),
        Task::Remove { name, .. } | Task::RemoveTree { name, .. } => format!("remove {name}"),
        Task::Checkpoint { name } => format!("checkpoint {name}"),
        Task::Rewind { name, .. } => format!("rewind {name}"),
        Task::Fork { from, .. } => format!("fork {from}"),
        Task::Rename { name, .. } => format!("rename {name}"),
        Task::StopProcs { name, .. } => format!("stop processes in {name}"),
        Task::RemoveWorktree { name, .. } => format!("remove worktree {name}"),
        Task::Adopt { name, .. } => format!("adopt {name}"),
        Task::Mount { name } => format!("mount {name}"),
        Task::Unmount { name } => format!("unmount {name}"),
        Task::Gc { .. } => "gc".into(),
        Task::Doctor => "doctor".into(),
        Task::Service { .. } => "service".into(),
        Task::Agents { .. } => "agents".into(),
        Task::Update { name, .. } => format!("update {name}"),
        Task::ShellInstall => "shell integration".into(),
        Task::Upgrade => "upgrade".into(),
    }
}
