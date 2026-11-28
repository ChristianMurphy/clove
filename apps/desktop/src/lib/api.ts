import { invoke, isTauri } from "./bridge";
import type {
  AgentsSetResult,
  AgentsState,
  AppId,
  Check,
  Checkpoint,
  Cleanup,
  CloneDiff,
  CloneInfo,
  CloneProcesses,
  CloneSessions,
  ConversationPage,
  Discovered,
  InitPreview,
  Layer,
  MergeCheck,
  OpRequest,
  OtherWorktree,
  Refs,
  Removed,
  Renamed,
  RepoCandidate,
  RepoConfig,
  RepoRef,
  RepoStats,
  RepoStatus,
  RepoSummary,
  SessionSourceInfo,
  ShellStatus,
  Step,
  Stopped,
  Upgraded,
  UpgradeState,
} from "./types";

/**
 * clove-core leaves a step's defaults out of its JSON (an empty `watch` or
 * `env`, `wrap = true`) so `.clove.toml` stays short. Put them back here, once,
 * so screens can trust the type.
 */
export function normStep(s: Partial<Step> & { name: string }): Step {
  return { ...s, watch: s.watch ?? [], env: s.env ?? {}, wrap: s.wrap ?? true };
}

export const api = {
  repos: () => invoke<RepoSummary[]>("repos"),
  repoList: () => invoke<RepoRef[]>("repo_list"),
  forgetCache: () => invoke<null>("forget_cache"),
  status: (root: string) =>
    invoke<RepoStatus>("repo_status", { root }).then((s) => ({ ...s, steps: s.steps.map(normStep) })),
  clones: (root: string, status: boolean) => invoke<CloneInfo[]>("clones", { root, status }),
  worktrees: (root: string, status: boolean) => invoke<OtherWorktree[]>("worktrees", { root, status }),
  refs: (root: string) => invoke<Refs>("refs", { root }),
  doctorMachine: () => invoke<Check[]>("doctor_machine"),
  doctorRepo: (root: string) => invoke<Check[]>("doctor_repo", { root }),
  gc: (root: string, apply: boolean) => invoke<string[]>("gc", { root, apply }),
  mount: (root: string, name: string) => invoke<string>("mount_clone", { root, name }),
  unmount: (root: string, name: string, force = false) => invoke<void>("unmount_clone", { root, name, force }),
  rename: (root: string, name: string, newName: string, keepBranch: boolean, force: boolean) =>
    invoke<Renamed>("rename_clone", { root, name, newName, keepBranch, force }),
  discover: (dir: string) => invoke<Discovered>("discover", { dir }),
  repoCandidates: () => invoke<RepoCandidate[]>("repo_candidates"),
  initPreview: (dir: string) => invoke<InitPreview>("init_preview", { dir }),
  installedApps: () => invoke<AppId[]>("installed_apps"),
  openIn: (path: string, app: AppId) => invoke<void>("open_in", { path, app }),
  copy: (text: string) => invoke<void>("copy_text", { text }),
  resolveInTerminal: (root: string, name: string, terminal: AppId) =>
    invoke<void>("resolve_in_terminal", { root, name, terminal }),
  repoConfig: (root: string) =>
    invoke<RepoConfig>("repo_config", { root }).then((r) => ({
      ...r,
      config: { ...r.config, steps: r.config.steps.map(normStep) },
    })),
  editConfig: (path: string) => invoke<void>("edit_config", { path }),
  /** Sets a setting in one config file; a null value removes it. */
  configSet: (root: string, layer: Layer, key: string, value: string | null) =>
    invoke<string>("config_set", { root, layer, key, value }),
  serviceStatus: () => invoke<boolean>("service_status"),
  serviceSet: (install: boolean) => invoke<boolean>("service_set", { install }),
  agentsStatus: () => invoke<AgentsState>("agents_status"),
  agentsSet: (install: boolean) => invoke<AgentsSetResult>("agents_set", { install }),
  history: (limit: number) => invoke<Removed[]>("history", { limit }),
  stats: (limit: number) => invoke<RepoStats[]>("stats", { limit }),
  prs: (root: string) => invoke<MergeCheck[]>("prs", { root }),
  checkPrs: (root: string, force = false) => invoke<MergeCheck[]>("check_prs", { root, force }),
  branchCandidates: (root: string) => invoke<{ name: string; remote: boolean }[]>("branch_candidates", { root }),
  cleanup: (root: string, apply: boolean) => invoke<Cleanup>("cleanup", { root, apply }),
  cloneDiff: (root: string, name: string) => invoke<CloneDiff>("clone_diff", { root, name }),
  /** A file at `rev`, or as it is in the worktree when `rev` is null. */
  cloneFile: (root: string, name: string, rev: string | null, path: string) =>
    invoke<string>("clone_file", { root, name, rev, path }),
  checkpoints: (root: string, name: string) => invoke<Checkpoint[]>("list_checkpoints", { root, name }),
  /** Freezes a clone now; label null: cp-N. */
  checkpoint: (root: string, name: string, label: string | null = null) =>
    invoke<Checkpoint>("checkpoint_clone", { root, name, label }),
  dropCheckpoint: (root: string, name: string, id: string) => invoke<null>("drop_checkpoint", { root, name, id }),
  /** Processes using each clone of the repo: one scan for all of them. */
  processes: (root: string) => invoke<CloneProcesses>("clone_processes", { root }),
  /** Stops processes using a clone; pids null: every one clove may stop. */
  stopProcesses: (root: string, name: string, pids: number[] | null, kill = false) =>
    invoke<Stopped>("stop_processes", { root, name, pids, kill }),
  /** The agents clove reads sessions from. */
  sessionSources: () => invoke<SessionSourceInfo[]>("session_sources"),
  /** Agent sessions linked to each clone of the repo (refreshes the index). */
  sessions: (root: string) => invoke<CloneSessions>("clone_sessions", { root }),
  /** The `limit` lines of a conversation before `end` (the last ones when null). */
  conversation: (id: string, end: number | null, limit = 200) =>
    invoke<ConversationPage>("session_conversation", { id, end, limit, start: null }),
  /** The `limit` lines of a conversation from `start` on: a live session's tail. */
  conversationAfter: (id: string, start: number, limit = 2000) =>
    invoke<ConversationPage>("session_conversation", { id, end: null, limit, start }),
  /** Follows a session's log: appends arrive as `conversation-appended` events. */
  watchSession: (id: string) => invoke<void>("session_watch", { id }),
  unwatchSession: (id: string) => invoke<void>("session_unwatch", { id }),
  /** Which of `paths` exist under `cwd` (relative, `~/` or absolute; `:line` ok), and their full paths. */
  sessionPaths: (cwd: string, paths: string[]) => invoke<[string, string][]>("session_paths", { cwd, paths }),
  /** Rejoins a session in a terminal; returns the command it ran. */
  resumeSession: (id: string, terminal: AppId) => invoke<string>("resume_session", { id, terminal }),
  shellStatus: () => invoke<ShellStatus>("shell_status"),
  shellInstall: () => invoke<ShellStatus>("shell_install"),
  startOp: (op: OpRequest) => invoke<string>("start_op", { op }),
  upgradeStatus: () => invoke<UpgradeState>("upgrade_status"),
  /** Asks GitHub when forced, else only when the shared cache is an hour old. */
  checkUpgrade: (force: boolean) => invoke<UpgradeState>("check_upgrade", { force }),
  clearUpgradeError: () => invoke<null>("clear_upgrade_error"),
  /** Tap, formula and service, with `upgrade-progress` events; the app stays open. */
  upgradeCli: () => invoke<Upgraded>("upgrade_cli"),
  /** Quits; `clove upgrade` replaces the app and opens it again. */
  startUpgrade: (appOnly = false) => invoke<null>("start_upgrade", { appOnly }),
  restartApp: () => invoke<null>("restart_app"),
  openRelease: (url: string) => invoke<null>("open_release", { url }),
  openUrl: (url: string) => invoke<null>("open_url", { url }),
  openMain: (route?: string, action?: string) => invoke<void>("open_main", { route, action }),
  hidePopover: () => invoke<void>("hide_popover"),
  quit: () => invoke<void>("quit"),
};

/** Folder picker. Returns null when cancelled. */
export async function pickFolder(): Promise<string | null> {
  if (!isTauri) {
    const { mockPickFolder } = await import("@/mock/backend");
    return mockPickFolder();
  }
  const { open } = await import("@tauri-apps/plugin-dialog");
  const res = await open({ directory: true, multiple: false, title: "Choose a git repository" });
  return typeof res === "string" ? res : null;
}
