import { describe, expect, it } from "vitest";
import { clone } from "@/test/fixtures";
import { forest, forksOf, isFolded, lineageOf } from "./lineage";

const none = new Set<string>();

describe("forest", () => {
  it("roots a fork whose parent is gone", () => {
    const f = forest([clone("b", { forked_from: "gone" })]);
    expect(f.isRoot(clone("b"))).toBe(true);
  });

  it("breaks a loop of reused names", () => {
    const f = forest([clone("a", { forked_from: "b" }), clone("b", { forked_from: "a" })]);
    expect([...f.parentOf.keys()]).toHaveLength(1);
  });

  it("counts descendants and height", () => {
    const f = forest([
      clone("a"),
      clone("b", { forked_from: "a" }),
      clone("c", { forked_from: "b" }),
      clone("d", { forked_from: "a" }),
    ]);
    expect(f.descendants("a")).toBe(3);
    expect(f.height("a")).toBe(2);
  });
});

describe("folding", () => {
  const big = [clone("a"), ...["b", "c", "d", "e"].map((n) => clone(n, { forked_from: "a" }))];

  it("folds a lineage with more than three forks unless opened by hand", () => {
    const f = forest(big);
    expect(isFolded(f, "a", none, none)).toBe(true);
    expect(isFolded(f, "a", new Set(["a"]), none)).toBe(false);
  });

  it("folds a small lineage only when closed by hand", () => {
    const f = forest(big.slice(0, 3));
    expect(isFolded(f, "a", none, none)).toBe(false);
    expect(isFolded(f, "a", none, new Set(["a"]))).toBe(true);
  });

  it("never folds a clone without forks", () => {
    expect(isFolded(forest(big), "b", none, new Set(["b"]))).toBe(false);
  });
});

describe("lineageOf and forksOf", () => {
  const list = [clone("a"), clone("b", { forked_from: "a" }), clone("c", { forked_from: "b" })];

  it("walks up to the root", () => {
    expect(lineageOf(list, "c")).toEqual(["c", "b", "a"]);
  });

  it("lists forks deepest first", () => {
    expect(forksOf(list, "a").map((c) => c.name)).toEqual(["c", "b"]);
  });
});
