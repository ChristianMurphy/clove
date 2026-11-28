// Find in a conversation: matches over every loaded item (mounted or not),
// painted on the mounted text with the CSS Custom Highlight API.

import type { ConvItem } from "@/lib/types";

/** A match: its row, the step inside a folded group (-1: the row itself), and which occurrence in it. */
export type FindMatch = { row: number; step: number; n: number };

/** At most this many matches are counted; past it the counter says "+". */
export const MAX_MATCHES = 5000;

/** The text find searches in an item: roughly what its row shows when open. */
export function findText(i: ConvItem): string {
  if (i.kind !== "tool") return i.text;
  const body = i.view ? (i.view.view === "shell" ? i.view.command : "") : i.detail;
  return `${i.name}\n${i.input}\n${body}\n${i.result ?? ""}`;
}

export function countIn(text: string, q: string): number {
  if (!q) return 0;
  const hay = text.toLowerCase();
  let n = 0;
  for (let at = hay.indexOf(q); at >= 0 && n < MAX_MATCHES; at = hay.indexOf(q, at + q.length)) n++;
  return n;
}

/** Ranges of `q` (lowercased) in the text under `root`. */
export function rangesIn(root: Node, q: string): Range[] {
  const out: Range[] = [];
  if (!q) return out;
  const walk = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
  for (let node = walk.nextNode(); node && out.length < MAX_MATCHES; node = walk.nextNode()) {
    const text = node.nodeValue?.toLowerCase() ?? "";
    for (let at = text.indexOf(q); at >= 0; at = text.indexOf(q, at + q.length)) {
      const r = document.createRange();
      r.setStart(node, at);
      r.setEnd(node, at + q.length);
      out.push(r);
    }
  }
  return out;
}

const supported = () => typeof CSS !== "undefined" && "highlights" in CSS && typeof Highlight !== "undefined";

/** Paints all matches and the active one; empty lists clear them. */
export function paint(all: Range[], active: Range | null) {
  if (!supported()) return;
  if (all.length) CSS.highlights.set("conv-find", new Highlight(...all));
  else CSS.highlights.delete("conv-find");
  if (active) CSS.highlights.set("conv-find-active", new Highlight(active));
  else CSS.highlights.delete("conv-find-active");
}
