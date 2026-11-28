import { describe, expect, it } from "vitest";
import { CloveError, toCmdError } from "./errors";
import { resolverName } from "./ops";

describe("toCmdError", () => {
  it("keeps a refusal's kind and who holds the clone", () => {
    const e = toCmdError({ kind: "busy", message: "volume is busy", users: ["zsh (pid 1)", 2] });
    expect(e).toEqual({ kind: "busy", message: "volume is busy", users: ["zsh (pid 1)", "2"] });
  });

  it("drops kinds it doesn't know and reads plain strings", () => {
    expect(toCmdError({ kind: "other", message: "x" }).kind).toBeNull();
    expect(toCmdError("no clone named `x`")).toEqual({ kind: null, message: "no clone named `x`" });
  });

  it("prints as the message alone", () => {
    expect(String(new CloveError({ kind: "in_use", message: "feat-a is in use", users: [] }))).toBe("feat-a is in use");
  });
});

describe("resolverName", () => {
  it("names the resolver from its command", () => {
    expect(resolverName("claude --model opus")).toBe("Claude");
    expect(resolverName("/usr/local/bin/codex exec")).toBe("Codex");
  });
});
