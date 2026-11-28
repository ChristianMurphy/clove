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

// Fixed at load, so items keep their times as the live one grows.
const BASE = now() - 3 * 3600;
const LOADED = Date.now();

type Tool = Extract<ConvItem, { kind: "tool" }>;

function tool(id: string, name: string, input: string, result: string, at: number, extra: Partial<Tool> = {}): Tool {
  return {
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
  };
}

const shell = (id: string, command: string, result: string, at: number, error = false) =>
  tool(id, "Bash", command, result, at, { view: { view: "shell", command }, error });

const FILES = [
  "src/dashboard/layout.tsx",
  "src/dashboard/checklist.tsx",
  "src/dashboard/use-checklist.ts",
  "src/dashboard/checklist.test.tsx",
  "src/api/workspace.ts",
  "packages/ui/src/progress.tsx",
];

const PROMPTS = [
  "Add an onboarding checklist to the dashboard: three steps, a progress bar, and a way to dismiss it once done.",
  "The progress bar jumps when a step completes. Can it animate instead?",
  "Persist the dismissal per workspace, not per browser.",
  "Run the whole dashboard test suite and fix whatever breaks.",
  "The invite step should count pending invites too.",
  "Make the checklist keyboard accessible: focus order, aria labels, Escape to dismiss.",
  "Add a storybook story for each state of the checklist.",
  "Rebase on main and resolve the conflict in `src/dashboard/layout.tsx`.",
  "Write the PR description.\n\nKeep it short: what, why, how it was tested.",
];

/** One agent turn: a prompt, steps, a reply. Deterministic per turn. */
function turn(n: number, at: number): ConvItem[] {
  const out: ConvItem[] = [{ kind: "user", text: PROMPTS[n % PROMPTS.length], at }];
  let t = at;
  const tick = (s: number) => {
    t += s;
    return t;
  };
  out.push({ kind: "thinking", text: `Turn ${n + 1}: look at what the change touches first, then test.`, at: tick(4) });
  out.push({
    kind: "assistant",
    text: `Looking at \`${FILES[n % FILES.length]}\` and \`${FILES[(n + 2) % FILES.length]}\` first.`,
    at: tick(3),
  });
  const steps = 8 + ((n * 7) % 9);
  for (let k = 0; k < steps; k++) {
    const id = `t${n}-${k}`;
    const file = FILES[(n + k) % FILES.length];
    switch (k % 6) {
      case 0:
        out.push(
          shell(
            id,
            `pnpm vitest run ${file.replace(/\.tsx?$/, "")} --reporter=dot`,
            `${Array.from({ length: 4 + (k % 30) }, (_, l) => `  ✓ ${file} > case ${l + 1} (${(l * 7) % 40}ms)`).join("\n")}\n\nTest Files  1 passed\nTests  ${4 + (k % 30)} passed`,
            tick(9),
          ),
        );
        break;
      case 1:
        out.push(tool(id, "Read", `~/src/mono/${file}`, `export function x() {}\n// ${file}`, tick(2)));
        break;
      case 2:
        out.push(tool(id, "Grep", "useChecklist", FILES.slice(0, 3).join("\n"), tick(2)));
        break;
      case 3:
        out.push(
          tool(id, "Edit", `~/src/mono/${file}`, "The file was updated.", tick(6), {
            view: {
              view: "edit",
              path: file,
              old: "export function Layout() {\n  return (\n    <Grid>\n      <UsageCard />\n    </Grid>\n  );\n}\n",
              new: `export function Layout() {\n  const steps = useChecklist();\n  // turn ${n + 1}\n  return (\n    <Grid>\n      {!steps.dismissed && <Checklist steps={steps} />}\n      <UsageCard />\n    </Grid>\n  );\n}\n`,
            },
          }),
        );
        break;
      case 4:
        out.push(
          shell(
            id,
            `git status --short && git diff --stat`,
            ` M ${file}\n ${file} | 6 +++++-\n 1 file changed, 5 insertions(+), 1 deletion(-)`,
            tick(3),
            n === 3 && k === 4,
          ),
        );
        break;
      case 5:
        out.push(
          tool(id, "Write", `~/src/mono/${file}.snap`, "File created.", tick(5), {
            view: { view: "write", path: `${file}.snap`, content: `// snapshot ${n}\nexports[\`checklist\`] = 3;\n` },
          }),
        );
        break;
    }
  }
  if (n === 0)
    out.push(
      tool(
        `t${n}-agent`,
        "Agent",
        "Build the checklist component and its tests",
        "Done: component, hook and 6 tests.",
        tick(40),
        {
          agent: "agent-a41f0c9e2b7d",
          detail: JSON.stringify(
            { description: "Build the checklist component and its tests", subagent_type: "general-purpose" },
            null,
            2,
          ),
        },
      ),
    );
  out.push({
    kind: "assistant",
    text: `Done with turn ${n + 1}. The change is in \`${FILES[(n + 1) % FILES.length]}\`:\n\n\`\`\`ts\nexport function useChecklist(workspace: string) {\n  const [done, setDone] = useState<Step[]>([]);\n  return { done, dismissed: done.length === 3 };\n}\n\`\`\`\n\n| step | done when |\n|---|---|\n| Invite a teammate | an invite is sent |\n| Deploy | the first deploy succeeds |\n\nAll tests pass. Anything else?`,
    at: tick(8),
  });
  if (n === 4) out.push({ kind: "note", text: "/compact", at: tick(1) });
  return out;
}

const TURNS = 20;
const STATIC: ConvItem[] = (() => {
  const out: ConvItem[] = [];
  let at = BASE;
  for (let n = 0; n < TURNS; n++) {
    const items = turn(n, at);
    out.push(...items);
    at = items[items.length - 1].at + 120 + n * 30;
  }
  return out;
})();

/** The live session's lines: the fixed ones, then one more every 2s */
function conversation(id: string): { items: ConvItem[]; live: boolean } {
  if (id !== coordinator) return { items: STATIC, live: false };
  const grown = Math.min(400, Math.floor((Date.now() - LOADED) / 2000));
  const last = STATIC[STATIC.length - 1].at;
  const more: ConvItem[] = [{ kind: "user", text: "Now add analytics events for each step.", at: last + 60 }];
  for (let k = 0; more.length < grown; k++) {
    const at = last + 60 + (k + 1) * 5;
    more.push(
      k % 3 === 2
        ? { kind: "assistant", text: `Added event ${k + 1}: \`checklist_step_${k}\`.`, at }
        : shell(`live-${k}`, `pnpm vitest run src/analytics --reporter=dot # ${k}`, `✓ ${k + 3} passed`, at),
    );
  }
  return { items: [...STATIC, ...more.slice(0, grown)], live: true };
}

/** Mock folder: paths under the clone or the repo exist, `missing` ones don't. */
export function mockPaths(cwd: string, paths: string[]): [string, string][] {
  return paths
    .filter((p) => /^(~\/src\/mono\/|\/Users\/ada\/src\/mono|src\/|packages\/)/.test(p) && !p.includes("missing"))
    .map((p) => [p, p.startsWith("~/") ? `/Users/ada/${p.slice(2)}` : p.startsWith("/") ? p : `${cwd}/${p}`]);
}

export function mockConversation(id: string, end: number | null, limit: number, from: number | null): ConversationPage {
  const all = Object.values(byClone).flat();
  const session = all.find((l) => l.id === id) ?? all[0];
  const { items, live } = conversation(id);
  const total = items.length;
  const stop = from === null ? Math.min(end ?? total, total) : Math.min(total, from + limit);
  const start = from === null ? Math.max(0, stop - limit) : Math.min(from, total);
  const page = items.slice(start, stop);
  // The newest call of a live session still runs: no result yet.
  const lastItem = page[page.length - 1];
  if (live && stop === total && lastItem?.kind === "tool")
    page[page.length - 1] = { ...lastItem, result: null, result_lines: 0 };
  return { session, items: page, start, end: stop, total };
}

/** Watches on the mock's logs: the live one "appends" on a timer, as the app's watcher would report. */
const watches = new Map<string, { views: number; timer: ReturnType<typeof setInterval> }>();

export function mockWatch(id: string, emit: (p: unknown) => void) {
  const w = watches.get(id);
  if (w) {
    w.views++;
    return;
  }
  let seen = conversation(id).items.length;
  const timer = setInterval(() => {
    const { items } = conversation(id);
    if (items.length <= seen) return;
    emit({ id, items: items.slice(seen), start: seen, end: items.length, total: items.length });
    seen = items.length;
  }, 2000);
  watches.set(id, { views: 1, timer });
}

export function mockUnwatch(id: string) {
  const w = watches.get(id);
  if (!w || --w.views > 0) return;
  clearInterval(w.timer);
  watches.delete(id);
}
