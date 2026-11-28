import { describe, expect, it } from "vitest";
import { normStep } from "./api";

describe("normStep", () => {
  it("fills the defaults clove-core leaves out of its JSON", () => {
    expect(normStep({ name: "pnpm" })).toEqual({ name: "pnpm", watch: [], env: {}, wrap: true });
  });

  it("keeps what is set", () => {
    const s = normStep({ name: "cargo", watch: ["Cargo.lock"], env: { A: "1" }, wrap: false });
    expect(s).toMatchObject({ watch: ["Cargo.lock"], env: { A: "1" }, wrap: false });
  });
});
