import { describe, expect, it } from "vitest";
import { markFor } from "./agent-marks";
import { APP_LABELS, EDITORS, TERMINALS } from "./prefs";
import registry from "./registry.json";

// registry.json is clove-core's AGENTS and APPS, kept current by
// crates/clove-core/tests/registry.rs.
describe("registry", () => {
  it("has a mark for every agent with an icon", () => {
    for (const a of registry.agents) {
      if (a.icon) expect(markFor(a.id), a.id).toBeDefined();
    }
  });

  it("labels every open-with app and sorts it by kind", () => {
    const ids = (kind: string) => registry.apps.filter((a) => a.kind === kind).map((a) => a.id);
    expect(TERMINALS).toEqual(ids("terminal"));
    expect(EDITORS).toEqual(ids("editor"));
    for (const a of registry.apps) expect(APP_LABELS[a.id as keyof typeof APP_LABELS], a.id).toBe(a.label);
    expect(Object.keys(APP_LABELS).sort()).toEqual([...registry.apps.map((a) => a.id), "finder"].sort());
  });
});
