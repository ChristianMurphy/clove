// Synthetic agent sessions and one conversation for the browser mock. Made
// up, like every fixture: no real session content.

import type { ConversationPage, ConvItem, SessionLink, SessionSourceInfo } from "@/lib/types";

const now = () => Math.floor(Date.now() / 1000);
const ROOT = "/Users/ada/src/mono";
const dir = (clone: string) => `${ROOT}.clove/${clone}/mono`;

export const mockSources: SessionSourceInfo[] = [
  { id: "claude", label: "Claude Code", glyph: "✻", installed: true, can_read: true, can_resume: true },
  { id: "codex", label: "Codex", glyph: "◎", installed: true, can_read: true, can_resume: true },
  { id: "pi", label: "pi", glyph: "π", installed: false, can_read: true, can_resume: true },
  { id: "agy", label: "Antigravity", glyph: "▲", installed: true, can_read: true, can_resume: true },
];

const label: Record<string, string> = Object.fromEntries(mockSources.map((s) => [s.id, s.label]));

function link(
  p: Partial<SessionLink> & Pick<SessionLink, "id" | "source" | "title" | "strength" | "why">,
): SessionLink {
  return {
    source_label: label[p.source],
    kind: null,
    parent: null,
    description: null,
    parent_title: null,
    cwd: null,
    log: `/Users/ada/.agent-logs/${p.id}.jsonl`,
    first_at: now() - 7200,
    last_at: now() - 600,
    prompts: 6,
    can_read: true,
    can_resume: true,
    live: null,
    ...p,
  };
}

const coordinator = "7d1c2a40-5b6e-4f0a-9c3d-1e2f3a4b5c6d";

/** Linked sessions by `root\0clone`. */
const byClone: Record<string, SessionLink[]> = {
  "feat-onboarding-checklist": [
    link({
      id: coordinator,
      source: "claude",
      title: "Onboarding checklist: steps, progress, dismiss",
      strength: "made",
      why: "ran clove new",
      cwd: ROOT,
      last_at: now() - 90,
      live: { pid: 48120, status: "busy" },
      prompts: 14,
    }),
    link({
      id: "agent-a41f0c9e2b7d",
      source: "claude",
      kind: "subagent:general-purpose",
      parent: coordinator,
      title: "Build the checklist component and its tests",
      description: "Build the checklist component and its tests",
      parent_title: "Onboarding checklist: steps, progress, dismiss",
      strength: "strong",
      why: "ran in it (412 lines)",
      cwd: dir("feat-onboarding-checklist"),
      last_at: now() - 240,
      live: { pid: 48120, status: "busy" },
    }),
    link({
      id: "0199a1b2-c3d4-7e5f-8a9b-0c1d2e3f4a5b",
      source: "codex",
      title: "Review the checklist PR",
      strength: "medium",
      why: "main checkout on its branch (37 lines)",
      cwd: ROOT,
      last_at: now() - 5 * 3600,
    }),
  ],
  "fix-cache-stampede": [
    link({
      id: "3e4f5a6b-7c8d-4e9f-a0b1-c2d3e4f5a6b7",
      source: "codex",
      title: "Single-flight the cache on a miss",
      strength: "strong",
      why: "ran in it (96 lines)",
      cwd: dir("fix-cache-stampede"),
      last_at: now() - 3 * 3600,
    }),
    link({
      id: "c0ffee00-1111-4222-8333-444455556666",
      source: "agy",
      title: "Load test the cache fix",
      strength: "strong",
      why: "ran in it (1 lines)",
      cwd: dir("fix-cache-stampede"),
      last_at: now() - 26 * 3600,
      can_read: false,
    }),
  ],
  "feat-billing-v2": [
    link({
      id: "b7c8d9e0-f1a2-4b3c-8d4e-5f6a7b8c9d0e",
      source: "claude",
      title: "Proration preview for plan changes",
      strength: "strong",
      why: "ran in it (1204 lines)",
      cwd: dir("feat-billing-v2"),
      last_at: now() - 2 * 86400,
      prompts: 31,
    }),
    link({
      id: coordinator,
      source: "claude",
      title: "Onboarding checklist: steps, progress, dismiss",
      strength: "weak",
      why: "4 tool calls name it",
      cwd: ROOT,
      last_at: now() - 90,
      live: { pid: 48120, status: "busy" },
    }),
  ],
  "review-pr-1432": [
    link({
      id: "9a8b7c6d-5e4f-4a3b-9c2d-1e0f9a8b7c6d",
      source: "pi",
      title: "Review #1432: ledger export",
      strength: "strong",
      why: "ran in it (58 lines)",
      cwd: dir("review-pr-1432"),
      last_at: now() - 50 * 60,
    }),
  ],
};

export function mockSessions(root: string, clones: string[]): Record<string, SessionLink[]> {
  return Object.fromEntries(clones.map((c) => [c, root === ROOT ? (byClone[c] ?? []) : []]));
}

const t0 = () => now() - 3600;

function conversation(): ConvItem[] {
  const at = t0();
  const tool = (
    id: string,
    name: string,
    input: string,
    result: string,
    extra: Partial<Extract<ConvItem, { kind: "tool" }>> = {},
  ): ConvItem => ({
    kind: "tool",
    id,
    name,
    input,
    detail: input,
    result,
    result_lines: result.split("\n").length,
    error: false,
    agent: null,
    at,
    ...extra,
  });
  return [
    {
      kind: "user",
      text: "Add an onboarding checklist to the dashboard: three steps, a progress bar, and a way to dismiss it once done.",
      at,
    },
    { kind: "thinking", text: "Start by finding where the dashboard lays out its cards.", at },
    {
      kind: "assistant",
      text: "I'll make a clone for this so `main` stays clean, then look at how the dashboard **lays out cards**.",
      at,
    },
    tool(
      "t1",
      "Bash",
      "clove new feat/onboarding-checklist --json",
      '{"path": "~/src/mono.clove/feat-onboarding-checklist/mono"}',
      {
        view: { view: "shell", command: "clove new feat/onboarding-checklist --json" },
      },
    ),
    tool(
      "t2",
      "Grep",
      "DashboardCard",
      "src/dashboard/layout.tsx\nsrc/dashboard/cards/usage.tsx\nsrc/dashboard/cards/team.tsx",
    ),
    tool("t3", "TodoWrite", "3 todos", "Todos updated", {
      view: {
        view: "todos",
        items: [
          { text: "Checklist component with three steps", status: "completed" },
          { text: "Progress bar and dismiss", status: "in_progress" },
          { text: "Tests for dismiss persistence", status: "pending" },
        ],
      },
    }),
    tool(
      "t4",
      "Edit",
      "~/src/mono.clove/feat-onboarding-checklist/mono/src/dashboard/layout.tsx",
      "The file was updated.",
      {
        view: {
          view: "edit",
          path: "src/dashboard/layout.tsx",
          old: "export function Layout() {\n  return (\n    <Grid>\n      <UsageCard />\n      <TeamCard />\n    </Grid>\n  );\n}\n",
          new: "export function Layout() {\n  const steps = useChecklist();\n  return (\n    <Grid>\n      {!steps.dismissed && <Checklist steps={steps} />}\n      <UsageCard />\n      <TeamCard />\n    </Grid>\n  );\n}\n",
        },
      },
    ),
    tool(
      "t5",
      "Agent",
      "Build the checklist component and its tests",
      "Done: component, hook and 6 tests, all passing.",
      {
        agent: "agent-a41f0c9e2b7d",
      },
    ),
    tool(
      "t6",
      "Bash",
      "pnpm test src/dashboard",
      "✓ checklist.test.tsx (6)\n✓ layout.test.tsx (3)\n\nTest Files  2 passed\nTests  9 passed",
      {
        view: { view: "shell", command: "pnpm test src/dashboard" },
      },
    ),
    { kind: "note", text: "/compact", at },
    {
      kind: "assistant",
      text: "The checklist is in:\n\n- `Checklist` renders the three steps with a progress bar\n- `useChecklist` keeps progress and the dismissal per workspace\n- 9 tests pass\n\n| step | done when |\n|---|---|\n| Invite a teammate | an invite is sent |\n| Connect a repo | a repo is linked |\n| Deploy | the first deploy succeeds |\n\nWant me to open the PR?",
      at,
    },
    { kind: "user", text: "Yes, open it as a draft.", at },
  ];
}

export function mockConversation(id: string, end: number | null, limit: number): ConversationPage {
  const all = Object.values(byClone).flat();
  const session = all.find((l) => l.id === id) ?? all[0];
  const items = conversation();
  const total = items.length;
  const stop = Math.min(end ?? total, total);
  const start = Math.max(0, stop - limit);
  return { session, items: items.slice(start, stop), start, end: stop, total };
}
