// Which global dialogs are open. Kept outside React so keyboard shortcuts,
// the command palette and backend events can all open them.

import { useSyncExternalStore } from "react";
import type { CloneInfo, OtherWorktree } from "./types";

export type UiState = {
  palette: boolean;
  newClone: { root: string | null; branch?: string } | null;
  addRepo: boolean;
  /**
   * Remove one clone, or several picked in the list. `forks`: the clone's
   * forks (deepest first), offered as "Also remove N forks".
   */
  remove: { root: string; clones: CloneInfo[]; forks?: CloneInfo[] } | null;
  rename: { root: string; clone: CloneInfo } | null;
  /** Close a clone's PR, then remove it and its branches (`clove close`). */
  close: { root: string; clone: CloneInfo } | null;
  /** Remove plain git worktrees (one, or several picked). */
  removeWorktree: { root: string; worktrees: OtherWorktree[] } | null;
  /** Turn a plain git worktree into a clone. */
  adopt: { root: string; worktree: OtherWorktree } | null;
  /**
   * Per repo root, lineages opened or closed by hand, in the map (bulbs) and
   * the list (tree rows) alike. Not saved. Unset, a big lineage starts folded
   * and a small one open (map/lineage.ts foldable).
   */
  openBulbs: Record<string, readonly string[]>;
  closedBulbs: Record<string, readonly string[]>;
  /** Pick a checkpoint to rewind a clone to. */
  rewind: { root: string; clone: CloneInfo } | null;
  /** The processes using a clone, or every clone of the repo when `clone` is null. */
  processes: { root: string; clone: string | null } | null;
  activity: boolean;
  upgrade: boolean;
  /** Pick a group for these clones, or name a new one. */
  groupPick: { root: string; clones: string[] } | null;
  /** Rename or recolour a group. */
  groupEdit: { root: string; name: string } | null;
  /** Per repo root, the groups folded in the clone list. */
  foldedGroups: Record<string, readonly string[]>;
};

/** Shows (or, with `open` false, folds) these clones' forks, on the map and in the list of `root`. */
export function setBulbs(root: string, names: string[], open: boolean) {
  const opened = new Set(state.openBulbs[root] ?? []);
  const closed = new Set(state.closedBulbs[root] ?? []);
  for (const n of names) {
    if (open) {
      opened.add(n);
      closed.delete(n);
    } else {
      opened.delete(n);
      closed.add(n);
    }
  }
  setUi({
    openBulbs: { ...state.openBulbs, [root]: [...opened] },
    closedBulbs: { ...state.closedBulbs, [root]: [...closed] },
  });
}

let state: UiState = {
  palette: false,
  newClone: null,
  addRepo: false,
  remove: null,
  rename: null,
  close: null,
  removeWorktree: null,
  adopt: null,
  openBulbs: {},
  closedBulbs: {},
  rewind: null,
  processes: null,
  activity: false,
  upgrade: false,
  groupPick: null,
  groupEdit: null,
  foldedGroups: readFolded(),
};

const FOLDED_KEY = "clove.foldedGroups";

function readFolded(): Record<string, readonly string[]> {
  try {
    return JSON.parse(localStorage.getItem(FOLDED_KEY) ?? "{}");
  } catch {
    return {};
  }
}

/** Folds or unfolds a group's section in the list of `root`; remembered on this computer. */
export function foldGroup(root: string, group: string, folded: boolean) {
  const now = new Set(state.foldedGroups[root] ?? []);
  if (folded) now.add(group);
  else now.delete(group);
  const next = { ...state.foldedGroups, [root]: [...now] };
  try {
    localStorage.setItem(FOLDED_KEY, JSON.stringify(next));
  } catch {
    // Private mode: folds last until the window reloads.
  }
  setUi({ foldedGroups: next });
}
const subs = new Set<() => void>();

export function setUi(p: Partial<UiState>) {
  state = { ...state, ...p };
  for (const s of subs) s();
}

export function getUi() {
  return state;
}

export function useUi(): UiState {
  return useSyncExternalStore(
    (cb) => {
      subs.add(cb);
      return () => subs.delete(cb);
    },
    () => state,
  );
}
