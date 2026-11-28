import { forest, isFolded } from "@/components/map/lineage";
import type { CloneInfo } from "./types";

/** A row of the fork tree. */
export type TreeRow = {
  clone: CloneInfo;
  depth: number;
  /** The clone it was forked from, when that's in the list. */
  parent: string | null;
  /** Per column left of it, whether an ancestor's later sibling keeps the line going. */
  rails: boolean[];
  /** The last of its parent's forks (└ rather than ├). */
  last: boolean;
  /** How many forks hang from it, at any depth. */
  forks: number;
  open: boolean;
  /** Shown only as a filtered match's ancestor. */
  context: boolean;
};

/**
 * The list's rows: lineage roots in list order, each followed by its forks
 * (oldest first), depth first. Folded branches (shared with the map's bulbs)
 * hide their forks. A filter shows matches and their ancestors, folded or not.
 */
export function treeRows(
  clones: CloneInfo[],
  filter: string,
  open: ReadonlySet<string>,
  closed: ReadonlySet<string>,
): TreeRow[] {
  const f = forest(clones);
  const q = filter.trim().toLowerCase();
  const matches = (c: CloneInfo) => !q || c.name.toLowerCase().includes(q) || !!c.branch?.toLowerCase().includes(q);
  // With a filter, a clone shows if it or a fork under it matches.
  const keep = (c: CloneInfo): boolean => matches(c) || (f.kids.get(c.name) ?? []).some(keep);
  const out: TreeRow[] = [];
  const visit = (c: CloneInfo, depth: number, rails: boolean[], last: boolean) => {
    if (!keep(c)) return;
    const forks = f.descendants(c.name);
    const isOpen = q ? true : !isFolded(f, c.name, open, closed);
    out.push({
      clone: c,
      depth,
      parent: f.parentOf.get(c.name) ?? null,
      rails,
      last,
      forks,
      open: isOpen,
      context: !matches(c),
    });
    if (!isOpen) return;
    const kids = (f.kids.get(c.name) ?? []).filter(keep);
    kids.forEach((k, i) => {
      visit(k, depth + 1, depth ? [...rails, !last] : [], i === kids.length - 1);
    });
  };
  for (const c of clones.filter(f.isRoot)) visit(c, 0, [], true);
  return out;
}
