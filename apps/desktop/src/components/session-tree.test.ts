import { describe, expect, it } from "vitest";
import { link } from "@/test/fixtures";
import { sessionTree } from "./sessions";

const shape = (rows: ReturnType<typeof sessionTree>) =>
  rows.map((r) => `${"  ".repeat(r.depth)}${r.kind === "session" ? r.link.id : `(${r.id})`}${r.last ? "└" : "├"}`);

describe("sessionTree", () => {
  it("nests subagents under the session that spawned them", () => {
    const rows = sessionTree([
      link("a"),
      link("a1", { parent: "a" }),
      link("a2", { parent: "a" }),
      link("a1x", { parent: "a1" }),
      link("b"),
    ]);
    expect(shape(rows)).toEqual(["a└", "  a1├", "    a1x└", "  a2└", "b└"]);
    expect(rows[0].kids).toBe(true);
    expect(rows[4].kids).toBe(false);
  });

  it("shows an unlinked parent once, for all its subagents", () => {
    const rows = sessionTree([link("s1", { parent: "p", parent_title: "Refactor" }), link("s2", { parent: "p" })]);
    expect(shape(rows)).toEqual(["(p)└", "  s1├", "  s2└"]);
    expect(rows[0]).toMatchObject({ kind: "parent", title: "Refactor", kids: true });
  });

  it("names an unlinked parent without a title", () => {
    expect(sessionTree([link("s1", { parent: "p" })])[0]).toMatchObject({ title: "Parent session" });
  });
});
