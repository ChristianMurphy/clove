// A golden build in progress: the app's own op, or one another process runs
// (the background service, a terminal) that only the repo's status shows.

import type { QueryClient } from "@tanstack/react-query";
import { toast } from "sonner";
import { api } from "./api";
import type { Op } from "./ops";
import { keys } from "./queries";
import type { RefreshProgress, RepoStatus } from "./types";

/** clove_core::WAIT_STEP: a refresh waiting for another one to finish. */
export const WAIT_STEP = "wait for other refresh";

export function isGoldenOp(o: Op, root: string): boolean {
  return o.status === "running" && o.req.root === root && (o.req.kind === "refresh" || o.req.kind === "init");
}

/** The build the repo's status reports, unless it is one of ours (the op shows it). */
export function backgroundBuild(status: RepoStatus, ops: Op[]): RefreshProgress | null {
  if (ops.some((o) => isGoldenOp(o, status.root))) return null;
  return status.refresh ?? null;
}

/** Who runs it, as people say it: the service runs `refresh --all-repos`. */
export function buildOwner(p: RefreshProgress): string {
  if (p.command.includes("--all-repos")) return "the background service";
  if (p.command.includes("refresh") || p.command.includes("init")) return "a terminal";
  return "another clove";
}

/** Seconds on its current step, or since it started. */
export function buildElapsed(p: RefreshProgress, nowMs: number): number | null {
  const at = p.step_since ?? p.since;
  return at == null ? null : Math.max(0, nowMs / 1000 - at);
}

/** "42s", "3m 05s": a build's time on its step, to the second. */
export function buildTime(secs: number): string {
  const s = Math.floor(secs);
  if (s < 60) return `${s}s`;
  return `${Math.floor(s / 60)}m ${(s % 60).toString().padStart(2, "0")}s`;
}

/** Asks the running build to stop and says what happened. */
export async function cancelRefresh(qc: QueryClient, root: string, name: string) {
  try {
    const p = await api.cancelRefresh(root);
    if (!p) toast.info(`No refresh is running for ${name}`);
  } catch (e) {
    toast.error(`Could not cancel the refresh of ${name}`, { description: String(e) });
  }
  void qc.invalidateQueries({ queryKey: keys.status(root) });
  void qc.invalidateQueries({ queryKey: keys.repos });
}
