import type { CloneInfo, SessionLink } from "@/lib/types";

/** A mounted clone on a branch of its name, made from generation 1. */
export function clone(name: string, over: Partial<CloneInfo> = {}): CloneInfo {
  return {
    name,
    path: `/r.clove/${name}/r`,
    mounted: true,
    branch: name,
    head: "abc123def456",
    dirty: false,
    ahead: 0,
    behind: 0,
    image_bytes: 1000,
    created_at: 1_700_000_000,
    golden_generation: 1,
    timings: [],
    failed_steps: [],
    ...over,
  };
}

export function link(id: string, over: Partial<SessionLink> = {}): SessionLink {
  return {
    source: "claude",
    source_label: "Claude",
    id,
    kind: null,
    parent: null,
    title: `session ${id}`,
    description: null,
    parent_title: null,
    cwd: null,
    log: `/logs/${id}.jsonl`,
    first_at: 0,
    last_at: 0,
    prompts: 1,
    can_read: true,
    can_resume: true,
    live: null,
    strength: "strong",
    why: "cwd",
    ...over,
  };
}
