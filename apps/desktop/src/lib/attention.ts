import type { Attention, Pr } from "./types";

/** The open PR's attention, if it needs any. */
export function attentionOf(pr: Pr | null | undefined): Attention | null {
  return pr?.state === "open" && pr.attention ? pr.attention : null;
}

/** "PR #42: CI failing in rust-linux; review requests changes", for tooltips. */
export function attentionText(pr: Pr | null | undefined): string | null {
  const a = attentionOf(pr);
  return pr && a ? `PR #${pr.number}: ${a.summary}` : null;
}
