import { describe, expect, it } from "vitest";
import { clone } from "@/test/fixtures";
import { treeRows } from "./fork-tree";

const none = new Set<string>();
const a = clone("a", { created_at: 1 });
const b = clone("b", { forked_from: "a", created_at: 2 });
const c = clone("c", { forked_from: "a", created_at: 3 });
const d = clone("d", { forked_from: "b", created_at: 4, branch: "feat/deep" });
const e = clone("e", { created_at: 5 });

const shape = (rows: ReturnType<typeof treeRows>) =>
  rows.map((r) => `${"  ".repeat(r.depth)}${r.clone.name}${r.last ? "└" : "├"}${r.context ? "?" : ""}`);

describe("treeRows", () => {
  it("puts forks under their parent, oldest first, depth first", () => {
    const rows = treeRows([a, b, c, d, e], "", none, none);
    expect(shape(rows)).toEqual(["a└", "  b├", "    d└", "  c└", "e└"]);
    expect(rows[0].forks).toBe(3);
    expect(rows[2].parent).toBe("b");
    // d's rail column: b has a later sibling (c), so the line runs on past d.
    expect(rows[2].rails).toEqual([true]);
  });

  it("hides a folded branch's forks", () => {
    const rows = treeRows([a, b, c, d, e], "", none, new Set(["a"]));
    expect(rows.map((r) => r.clone.name)).toEqual(["a", "e"]);
    expect(rows[0].open).toBe(false);
  });

  it("keeps a filtered match's ancestors as context, even when folded", () => {
    const rows = treeRows([a, b, c, d, e], "deep", none, new Set(["a"]));
    expect(shape(rows)).toEqual(["a└?", "  b└?", "    d└"]);
  });

  it("matches branch names, case-insensitively", () => {
    expect(treeRows([a, d, b], "FEAT", none, none).map((r) => r.clone.name)).toEqual(["a", "b", "d"]);
  });
});
