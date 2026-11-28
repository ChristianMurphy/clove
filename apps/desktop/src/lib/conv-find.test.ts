import { describe, expect, it } from "vitest";
import { countIn, findText, MAX_MATCHES } from "./conv-find";
import type { ConvItem } from "./types";

const tool = (over: Partial<Extract<ConvItem, { kind: "tool" }>> = {}): ConvItem => ({
  kind: "tool",
  id: "t1",
  name: "Bash",
  input: "ls -la",
  detail: "listing",
  result: "a.txt",
  result_lines: 1,
  error: false,
  agent: null,
  at: 0,
  ...over,
});

describe("findText", () => {
  it("is the text of a message", () => {
    expect(findText({ kind: "user", text: "hello", at: 0 })).toBe("hello");
  });

  it("joins a tool call's name, input, detail and result", () => {
    expect(findText(tool())).toBe("Bash\nls -la\nlisting\na.txt");
  });

  it("uses a shell view's command, and nothing for other views", () => {
    expect(findText(tool({ view: { view: "shell", command: "pnpm test" } }))).toContain("pnpm test");
    expect(findText(tool({ view: { view: "patch", text: "+x" }, result: null }))).toBe("Bash\nls -la\n\n");
  });
});

describe("countIn", () => {
  it("counts lowercase query matches without overlaps", () => {
    expect(countIn("Foo foo FOO", "foo")).toBe(3);
    expect(countIn("aaaa", "aa")).toBe(2);
  });

  it("is zero for an empty query", () => {
    expect(countIn("anything", "")).toBe(0);
  });

  it("stops at the cap", () => {
    expect(countIn("x".repeat(MAX_MATCHES + 10), "x")).toBe(MAX_MATCHES);
  });
});
