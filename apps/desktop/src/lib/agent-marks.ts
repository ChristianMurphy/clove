import registry from "./registry.json";

export type Mark = { src: string; mono?: boolean; scale?: number };

const FILES = import.meta.glob<string>("../assets/agents/*.svg", { eager: true, import: "default", query: "?url" });

/**
 * `mono` marks take the text colour (OpenAI's Blossom is black or white
 * only); `scale` makes up for the empty margin some files carry.
 */
const STYLE: Record<string, Omit<Mark, "src">> = {
  codex: { mono: true, scale: 1.6 },
  pi: { scale: 1.4 },
};

/** An agent's official mark (assets/agents/SOURCES.md), by its id in clove's AGENTS. */
export function markFor(agent: string): Mark | undefined {
  const icon = registry.agents.find((a) => a.id === agent)?.icon;
  const src = icon ? FILES[`../assets/agents/${icon}.svg`] : undefined;
  return src && icon ? { src, ...STYLE[icon] } : undefined;
}
