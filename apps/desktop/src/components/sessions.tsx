import { useNavigate } from "@tanstack/react-router";
import { Bot, CircleDot, MessagesSquare, SquareTerminal } from "lucide-react";
import type { ReactNode } from "react";
import agyMark from "@/assets/agents/agy.svg";
import claudeMark from "@/assets/agents/claude.svg";
import codexMark from "@/assets/agents/codex.svg";
import piMark from "@/assets/agents/pi.svg";
import { Button } from "@/components/ui/button";
import { Skeleton } from "@/components/ui/skeleton";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import { since, tildify } from "@/lib/format";
import { APP_LABELS, usePrefs } from "@/lib/prefs";
import { resumeSession, useRepoList, useSessions } from "@/lib/queries";
import type { AgentSession, SessionLink, Strength } from "@/lib/types";
import { cn } from "@/lib/utils";

/** Opens a clone's sessions page, on one conversation when `id` is given. */
export function useOpenSessions(root: string) {
  const navigate = useNavigate();
  const repoId = useRepoList().data?.find((r) => r.root === root)?.id;
  return (clone: string, id?: string) => {
    if (repoId) void navigate({ to: "/repo/$repoId/sessions/$clone", params: { repoId, clone }, search: { id } });
  };
}

/** Each source's icon, by its id in clove's SESSION_SOURCES; others get a bot. */
/**
 * Each source's official mark (assets/agents/SOURCES.md), by its id in
 * clove's SESSION_SOURCES; others get a bot. `mono` marks take the text
 * colour (OpenAI's Blossom is black or white only); `scale` makes up for
 * the empty margin some files carry.
 */
const MARKS: Record<string, { src: string; mono?: boolean; scale?: number }> = {
  claude: { src: claudeMark },
  codex: { src: codexMark, mono: true, scale: 1.6 },
  pi: { src: piMark, scale: 1.4 },
  agy: { src: agyMark },
};

export function SourceIcon({ source, className }: { source: string; className?: string }) {
  const m = MARKS[source];
  if (!m) return <Bot className={cn("size-3.5 shrink-0", className)} />;
  const box = cn("inline-block size-3.5 shrink-0", className);
  if (m.mono) {
    const mask = `url("${m.src}") center / contain no-repeat`;
    return (
      <span aria-hidden="true" className={cn(box, "bg-current")} style={{ mask, WebkitMask: mask, scale: m.scale }} />
    );
  }
  return <img src={m.src} alt="" aria-hidden="true" className={cn(box, "object-contain")} style={{ scale: m.scale }} />;
}

const RANK: Record<Strength, number> = { made: 3, strong: 2, medium: 1, weak: 0 };
const LINK_LABEL: Record<Strength, string> = {
  made: "made it",
  strong: "worked in it",
  medium: "on its branch",
  weak: "touched it",
};

/**
 * What a clone is for (clove_core::sessions::best_title): the strongest
 * subagent description, else the strongest session's title. Weak links alone
 * don't name it.
 */
export function bestSession(links: SessionLink[] | undefined): SessionLink | undefined {
  if (!links?.length) return undefined;
  const top = Math.max(...links.map((l) => RANK[l.strength]));
  if (top < RANK.medium) return undefined;
  const floor = Math.min(top, RANK.strong);
  const best = links.filter((l) => RANK[l.strength] >= floor);
  const by = (a: SessionLink, b: SessionLink) => RANK[b.strength] - RANK[a.strength] || b.last_at - a.last_at;
  return [...best].sort(by).find((l) => l.description) ?? [...best].sort(by)[0];
}

const ago = (t: number) => since(t);

export function LiveBadge({ live }: { live: AgentSession["live"] }) {
  if (!live) return null;
  return (
    <Tooltip>
      <TooltipTrigger asChild>
        <span className="flex shrink-0 items-center gap-1 rounded-full bg-bottle-soft px-1.5 text-[10.5px] leading-[16px] text-bottle">
          <CircleDot className="size-2.5" />
          {live.status ?? "live"}
        </span>
      </TooltipTrigger>
      <TooltipContent>Running now (pid {live.pid}): switch to its terminal to join it</TooltipContent>
    </Tooltip>
  );
}

export function ResumeButton({ s, small }: { s: AgentSession; small?: boolean }) {
  const prefs = usePrefs();
  if (!s.can_resume) return null;
  const why = s.live
    ? "It still runs: switch to its terminal rather than start a second copy"
    : `Resume in ${APP_LABELS[prefs.terminal]}, in ${tildify(s.cwd ?? "")}`;
  return (
    <Tooltip>
      <TooltipTrigger asChild>
        <span>
          <Button
            variant="outline"
            size="xs"
            className={cn("h-6 text-[11.5px]", small && "px-1.5")}
            disabled={!!s.live}
            aria-label="Resume in terminal"
            onClick={(e) => {
              e.stopPropagation();
              void resumeSession(s.parent ?? s.id, s.title);
            }}
          >
            <SquareTerminal className="size-3" />
            {!small && "Resume"}
          </Button>
        </span>
      </TooltipTrigger>
      <TooltipContent className="max-w-[360px]">{why}</TooltipContent>
    </Tooltip>
  );
}

/** One linked session: who, what, how it's linked, when; read and resume. */
export function SessionRow({
  link: l,
  compact,
  onOpen,
  selected,
  depth = 0,
}: {
  link: SessionLink;
  compact?: boolean;
  onOpen: (id: string) => void;
  selected?: boolean;
  /** In the page's list: how deep under its parent session it sits. */
  depth?: number;
}) {
  const open = () => l.can_read && onOpen(l.id);
  if (selected !== undefined) return <ListRow link={l} open={open} selected={selected} depth={depth} />;
  return (
    <li
      aria-current={selected || undefined}
      className={cn(
        "group flex min-h-9 items-center gap-2.5 rounded-md px-2 py-1",
        l.can_read && "cursor-pointer hover:bg-foreground/[0.04]",
        selected && "bg-foreground/[0.06] hover:bg-foreground/[0.06]",
      )}
      onClick={open}
      onKeyDown={(e) => e.key === "Enter" && open()}
    >
      <Tooltip>
        <TooltipTrigger asChild>
          <span className="flex text-muted-foreground">
            <SourceIcon source={l.source} />
          </span>
        </TooltipTrigger>
        <TooltipContent>
          {l.source_label}
          {l.kind ? " subagent" : ""}
        </TooltipContent>
      </Tooltip>
      <div className="min-w-0 flex-1">
        <div className="flex min-w-0 items-baseline gap-2 text-[12.5px]">
          <span className="truncate font-medium">{l.title}</span>
          <LiveBadge live={l.live} />
        </div>
        {!compact && (l.parent_title || l.why) && (
          <div className="truncate text-[11px] text-faint">
            {l.parent_title ? `subagent of ${l.parent_title} · ` : ""}
            {l.why}
          </div>
        )}
      </div>
      <Tooltip>
        <TooltipTrigger asChild>
          <span
            className={cn(
              "shrink-0 rounded-full px-1.5 text-[10.5px] leading-[16px]",
              RANK[l.strength] >= RANK.strong
                ? "bg-bottle-soft text-bottle"
                : "bg-foreground/[0.05] text-muted-foreground",
            )}
          >
            {LINK_LABEL[l.strength]}
          </span>
        </TooltipTrigger>
        <TooltipContent>{l.why}</TooltipContent>
      </Tooltip>
      <span className="w-[54px] shrink-0 text-right text-[11px] text-faint tabular-nums">{ago(l.last_at)}</span>
      <div className="flex shrink-0 items-center gap-1">
        {l.can_read && (
          <Tooltip>
            <TooltipTrigger asChild>
              <Button
                variant="ghost"
                size="icon-xs"
                aria-label="Read the conversation"
                className="text-muted-foreground"
                onClick={(e) => {
                  e.stopPropagation();
                  open();
                }}
              >
                <MessagesSquare />
              </Button>
            </TooltipTrigger>
            <TooltipContent>Read the conversation</TooltipContent>
          </Tooltip>
        )}
        <ResumeButton s={l} small />
      </div>
    </li>
  );
}

/**
 * A session in the sessions page's list: the title gets the full width, the
 * link, time and resume go on a second line.
 */
function ListRow({
  link: l,
  open,
  selected,
  depth,
}: {
  link: SessionLink;
  open: () => void;
  selected: boolean;
  depth: number;
}) {
  // Nested under its parent: the parent's name would only repeat the row above.
  const what = depth
    ? "subagent"
    : `${l.kind ? `${l.source_label} subagent` : l.source_label}${l.parent_title ? ` of ${l.parent_title}` : ""}`;
  return (
    <li
      style={{ marginLeft: depth * 18 }}
      aria-current={selected || undefined}
      className={cn(
        "group relative flex flex-col gap-0.5 rounded-md px-2.5 py-2",
        depth > 0 &&
          "before:absolute before:top-0 before:bottom-0 before:-left-[9px] before:border-l before:border-border",
        l.can_read ? "cursor-pointer hover:bg-foreground/[0.04]" : "opacity-60",
        selected && "bg-foreground/[0.07] hover:bg-foreground/[0.07]",
      )}
      onClick={open}
      onKeyDown={(e) => e.key === "Enter" && open()}
    >
      <div className="flex min-w-0 items-center gap-2">
        <span className="flex text-muted-foreground">
          <SourceIcon source={l.source} />
        </span>
        <span className="line-clamp-2 min-w-0 flex-1 text-[12.5px] leading-snug font-medium">{l.title}</span>
        <span className="shrink-0 text-[11px] text-faint tabular-nums">{ago(l.last_at)}</span>
      </div>
      <div className="flex min-w-0 items-center gap-1.5 pl-[22px] text-[11px] text-faint">
        <span
          className={cn(
            "shrink-0 rounded-full px-1.5 text-[10.5px] leading-[16px]",
            RANK[l.strength] >= RANK.strong
              ? "bg-bottle-soft text-bottle"
              : "bg-foreground/[0.05] text-muted-foreground",
          )}
        >
          {LINK_LABEL[l.strength]}
        </span>
        <LiveBadge live={l.live} />
        <span className="min-w-0 truncate">{what}</span>
        <span className="ml-auto shrink-0 opacity-0 transition-opacity group-hover:opacity-100 group-aria-[current]:opacity-100">
          <ResumeButton s={l} small />
        </span>
      </div>
    </li>
  );
}

/**
 * Sessions as a tree, newest first at each level: subagents under the session
 * that spawned them when it is linked too, else at the top.
 */
export function sessionTree(links: SessionLink[]): { link: SessionLink; depth: number }[] {
  const ids = new Set(links.map((l) => l.id));
  const kids = new Map<string, SessionLink[]>();
  for (const l of links) if (l.parent && ids.has(l.parent)) kids.set(l.parent, [...(kids.get(l.parent) ?? []), l]);
  const out: { link: SessionLink; depth: number }[] = [];
  const walk = (l: SessionLink, depth: number) => {
    out.push({ link: l, depth });
    for (const k of kids.get(l.id) ?? []) walk(k, depth + 1);
  };
  for (const l of links) if (!(l.parent && ids.has(l.parent))) walk(l, 0);
  return out;
}

/** A clone's agent sessions as a details section (map drawer). */
export function SessionsSection({ root, name, max = 4 }: { root: string; name: string; max?: number }) {
  const { data, isLoading } = useSessions(root);
  const links = data?.[name] ?? [];
  const open = useOpenSessions(root);
  return (
    <div className="flex min-w-0 flex-col gap-1.5">
      <div className="flex items-center gap-2">
        <h3 className="text-[11px] font-medium tracking-wide text-muted-foreground uppercase">Agent sessions</h3>
        {links.length > max && (
          <button
            type="button"
            className="ml-auto text-[11.5px] text-bottle hover:underline"
            onClick={() => open(name)}
          >
            All {links.length}
          </button>
        )}
      </div>
      {isLoading ? (
        <Skeleton className="h-4 w-48" />
      ) : links.length === 0 ? (
        <span className="text-[12px] text-faint">No agent session ran in it, on its branch, or made it.</span>
      ) : (
        <ul className="-mx-2 flex flex-col" aria-label={`Agent sessions in ${name}`}>
          {links.slice(0, max).map((l) => (
            <SessionRow key={`${l.source}:${l.id}`} link={l} onOpen={(id) => open(name, id)} />
          ))}
        </ul>
      )}
    </div>
  );
}

/** A small pill for a clone's row: how many sessions, the best title on hover. */
export function SessionsPill({ root, name, links }: { root: string; name: string; links: SessionLink[] | undefined }) {
  const open = useOpenSessions(root);
  if (!links?.length) return null;
  const best = bestSession(links);
  const live = links.some((l) => l.live);
  return (
    <Tooltip>
      <TooltipTrigger asChild>
        <button
          type="button"
          aria-label={`${links.length} agent sessions`}
          onMouseDown={(e) => e.stopPropagation()}
          onClick={(e) => {
            e.stopPropagation();
            open(name);
          }}
          className={cn(
            "flex shrink-0 items-center gap-1 rounded-full px-1.5 text-[11px] leading-[18px] hover:brightness-95",
            live ? "bg-bottle-soft text-bottle" : "bg-foreground/[0.05] text-muted-foreground",
          )}
        >
          <SourceIcon source={best?.source ?? links[0].source} className="size-3" />
          {links.length}
        </button>
      </TooltipTrigger>
      <TooltipContent className="max-w-[340px] p-2">
        <div className="flex flex-col gap-1">
          <div className="text-[11px] text-muted-foreground">
            {links.length} agent session{links.length === 1 ? "" : "s"}
            {live ? ", one running" : ""}
          </div>
          {links.slice(0, 4).map((l) => (
            <div key={`${l.source}:${l.id}`} className="flex items-baseline gap-2 text-[12px]">
              <span className="truncate">{l.title}</span>
              <span className="ml-auto shrink-0 pl-2 text-[11px] text-muted-foreground">{LINK_LABEL[l.strength]}</span>
            </div>
          ))}
          <div className="text-[11px] text-faint">Click to see them</div>
        </div>
      </TooltipContent>
    </Tooltip>
  );
}

/** The best session title as a faint subtitle, for rows that have room. */
export function SessionSubtitle({ links }: { links: SessionLink[] | undefined }): ReactNode {
  const best = bestSession(links);
  if (!best) return null;
  return (
    <Tooltip>
      <TooltipTrigger asChild>
        <span className="flex min-w-0 items-center gap-1 font-sans text-[11px] text-faint">
          · <SourceIcon source={best.source} className="size-3" />
          <span className="truncate">{best.title}</span>
        </span>
      </TooltipTrigger>
      <TooltipContent className="max-w-[360px]">
        {best.title} ({best.source_label}, {LINK_LABEL[best.strength]})
      </TooltipContent>
    </Tooltip>
  );
}
