// The UI still reads a few backend errors as text. These pin the formats it
// expects until errors carry a structured kind.
import { describe, expect, it } from "vitest";
import { busyUsers, resolverName } from "./ops";

describe("busyUsers", () => {
  it("lists who holds a busy volume", () => {
    expect(busyUsers("volume is busy: zsh (pid 1), node (pid 2); close it or pass --force")).toBe(
      "zsh (pid 1), node (pid 2)",
    );
    expect(busyUsers("volume is busy: zsh (pid 1)")).toBe("zsh (pid 1)");
  });

  it("is null for other errors", () => {
    expect(busyUsers("no clone named `x`")).toBeNull();
    expect(busyUsers(undefined)).toBeNull();
  });
});

describe("resolverName", () => {
  it("names the resolver from its command", () => {
    expect(resolverName("claude --model opus")).toBe("Claude");
    expect(resolverName("/usr/local/bin/codex exec")).toBe("Codex");
  });
});
