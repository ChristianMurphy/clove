import { describe, expect, it } from "vitest";
import type { Op } from "./ops";
import { backgroundBuild, buildElapsed, buildOwner, buildTime } from "./refresh";
import type { RefreshProgress, RepoStatus } from "./types";

const build: RefreshProgress = {
  pid: 4821,
  command: "clove refresh --all-repos --if-stale --prs",
  since: 1000,
  step: "warm generate",
  step_since: 1030,
  cancelling: false,
};
const status = { root: "/code/mono", refresh: build } as RepoStatus;
const op = (kind: "refresh" | "new", state: Op["status"] = "running") =>
  ({ req: { kind, root: "/code/mono" }, status: state }) as Op;

describe("background builds", () => {
  it("are another process's: the app's own op hides the status record", () => {
    expect(backgroundBuild(status, [])).toBe(build);
    expect(backgroundBuild(status, [op("new")])).toBe(build);
    expect(backgroundBuild(status, [op("refresh", "ok")])).toBe(build);
    expect(backgroundBuild(status, [op("refresh")])).toBeNull();
    expect(backgroundBuild({ ...status, refresh: undefined }, [])).toBeNull();
  });

  it("say who and for how long", () => {
    expect(buildOwner(build)).toBe("the background service");
    expect(buildOwner({ ...build, command: "clove refresh" })).toBe("a terminal");
    expect(buildElapsed(build, 1072_000)).toBe(42);
    expect(buildElapsed({ ...build, step_since: null }, 1072_000)).toBe(72);
    expect(buildElapsed({ ...build, step_since: null, since: null }, 1072_000)).toBeNull();
    expect(buildTime(42.7)).toBe("42s");
    expect(buildTime(185)).toBe("3m 05s");
  });
});
