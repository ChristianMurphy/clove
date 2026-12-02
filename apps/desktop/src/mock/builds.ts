// Golden builds another process runs, for the browser build. `?bgrefresh=1`
// starts one for the first repo, as the background service would: it sits
// on a slow warm step for a minute and a half, then swaps in a new image,
// unless cancelled. The app's own refresh ops can be cancelled here too.

import { CloveError } from "@/lib/errors";
import type { RefreshProgress } from "@/lib/types";

type Build = {
  pid: number;
  command: string;
  since: number;
  /** Steps with the second (unix) each started. */
  steps: { step: string; at: number }[];
  endsAt: number;
  cancelling: boolean;
};

const builds = new Map<string, Build>();
/** Roots whose build was cancelled, and when: auto refresh holds off. */
const cancelledAt = new Map<string, number>();
/** Roots with an app refresh op asked to stop. */
const ownCancels = new Set<string>();
const ownRunning = new Set<string>();

const nowSecs = () => Date.now() / 1000;

export function seedBuilds(firstRoot: string | undefined) {
  if (!firstRoot || !new URLSearchParams(globalThis.location?.search).get("bgrefresh")) return;
  const t = nowSecs();
  builds.set(firstRoot, {
    pid: 48213,
    command: "clove refresh --all-repos --if-stale --prs",
    since: Math.floor(t - 74),
    steps: [
      { step: "fetch", at: t - 74 },
      { step: "clone golden", at: t - 72 },
      { step: "mount", at: t - 72 },
      { step: "checkout", at: t - 71 },
      { step: "warm pnpm", at: t - 69 },
      { step: "warm generate", at: t - 41 },
      { step: "index", at: t + 90 },
      { step: "unmount", at: t + 92 },
    ],
    endsAt: t + 94,
    cancelling: false,
  });
}

/**
 * The build running for `root`, finishing it (`onDone`) once its time is up.
 */
export function buildOf(root: string, onDone: () => void): RefreshProgress | null {
  const b = builds.get(root);
  if (!b) return null;
  const t = nowSecs();
  if (t >= b.endsAt) {
    builds.delete(root);
    onDone();
    return null;
  }
  const cur = [...b.steps].reverse().find((s) => s.at <= t);
  return {
    pid: b.pid,
    command: b.command,
    since: b.since,
    step: cur?.step ?? null,
    step_since: cur ? Math.floor(cur.at) : null,
    cancelling: b.cancelling,
  };
}

export function cancelledSince(root: string): number | null {
  return cancelledAt.get(root) ?? null;
}

export function clearCancelled(root: string) {
  cancelledAt.delete(root);
}

/** `cancel_refresh`: stops the app's own op, or the other process's build after a beat. */
export function cancelBuild(root: string): RefreshProgress | null {
  if (ownRunning.has(root)) {
    ownCancels.add(root);
    cancelledAt.set(root, Math.floor(nowSecs()));
    return {
      pid: 1,
      command: "Clove",
      since: Math.floor(nowSecs()),
      step: null,
      step_since: null,
      cancelling: true,
    };
  }
  const b = builds.get(root);
  if (!b) return null;
  b.cancelling = true;
  setTimeout(() => {
    builds.delete(root);
    cancelledAt.set(root, Math.floor(nowSecs()));
  }, 1200);
  const p = buildOf(root, () => {});
  return p && { ...p, cancelling: true };
}

/** Brackets one of the app's own refresh ops so Cancel can reach it. */
export function ownBuild(root: string) {
  ownRunning.add(root);
  ownCancels.delete(root);
  return {
    /** Throws the cancel refusal once Cancel was pressed. */
    check(generation: number | null) {
      if (!ownCancels.has(root)) return;
      throw new CloveError({
        kind: "cancelled",
        message:
          generation == null
            ? "cancelled: no golden image was built"
            : `refresh cancelled: the golden image stays at gen ${generation}`,
      });
    },
    done() {
      ownRunning.delete(root);
      ownCancels.delete(root);
    },
  };
}
