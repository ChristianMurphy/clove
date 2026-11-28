import { beforeAll, describe, expect, it } from "vitest";
import { Scene, type SceneTarget } from "./scene";

// The clock never runs here: only the structure the targets leave behind.
beforeAll(() => {
  globalThis.requestAnimationFrame = () => 1;
  globalThis.cancelAnimationFrame = () => {};
});

type D = { created: number };
const core = { x: 0, y: 0 };
const target = (id: string, created: number, x = 100, parent: string | null = null): SceneTarget<D> => ({
  id,
  x,
  y: 0,
  rel: { x: 0, y: 20 },
  parent,
  data: { created },
});
const same = (a: D, b: D) => a.created === b.created;
const noFold = () => undefined;

function sceneWith(targets: SceneTarget<D>[]) {
  const s = new Scene<D>();
  s.setTargets(core, [], targets, noFold);
  return s;
}

describe("Scene.carryRenames", () => {
  it("moves a renamed clove's springs to its new id", () => {
    const s = sceneWith([target("old", 1, 100)]);
    const before = s.nodes.get("old");
    const next = [target("new", 1, 140)];
    s.carryRenames(next, same);
    expect(s.nodes.has("old")).toBe(false);
    expect(s.nodes.get("new")).toBe(before);
    expect(before?.x.v).toBe(100);
    expect(before?.swap).not.toBeNull();
  });

  it("repoints forks hanging from the renamed clove", () => {
    const s = sceneWith([target("old", 1), target("kid", 2, 160, "old")]);
    s.carryRenames([target("new", 1), target("kid", 2, 160, "new")], same);
    expect(s.nodes.get("kid")?.parent).toBe("new");
  });

  it("leaves ambiguous matches alone", () => {
    const s = sceneWith([target("old", 1)]);
    s.carryRenames([target("x", 1), target("y", 1)], same);
    expect(s.nodes.has("old")).toBe(true);
    expect(s.nodes.has("x")).toBe(false);
  });

  it("doesn't touch cloves still in the layout", () => {
    const s = sceneWith([target("a", 1), target("b", 2)]);
    s.carryRenames([target("a", 1), target("b", 2), target("c", 1)], same);
    expect([...s.nodes.keys()].sort()).toEqual(["a", "b"]);
  });

  it("does nothing before the first layout", () => {
    const s = new Scene<D>();
    s.carryRenames([target("a", 1)], same);
    expect(s.nodes.size).toBe(0);
  });
});

describe("Scene.setTargets", () => {
  it("shows the first layout as is", () => {
    const s = sceneWith([target("a", 1, 120)]);
    expect(s.nodes.get("a")?.x.v).toBe(120);
    expect(s.members().map((n) => n.id)).toEqual(["a"]);
  });

  it("grows a new clove from its parent", () => {
    const s = sceneWith([target("a", 1, 120)]);
    s.setTargets(core, [], [target("a", 1, 120), target("b", 2, 200, "a")], noFold);
    const b = s.nodes.get("b");
    expect(b?.x.v).toBe(120);
    expect(b?.x.to).toBe(200);
  });

  it("folds a hidden clove back into its holder", () => {
    const s = sceneWith([target("a", 1, 120), target("b", 2, 200, "a")]);
    s.setTargets(core, [], [target("a", 1, 120)], (id) => (id === "b" ? "a" : undefined));
    expect(s.nodes.get("b")?.leaving).toBe("fold");
    expect(s.nodes.get("b")?.x.to).toBe(120);
  });

  it("sends a removed clove flying", () => {
    const s = sceneWith([target("a", 1, 120)]);
    s.setTargets(core, [], [], noFold);
    expect(s.nodes.get("a")?.leaving).toBe("fly");
  });
});
