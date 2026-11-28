import { File as CodeFile, MultiFileDiff, PatchDiff } from "@pierre/diffs/react";
import { useQuery } from "@tanstack/react-query";
import {
  ArrowLeft,
  Bot,
  Brain,
  ChevronRight,
  CircleCheck,
  CircleDashed,
  CircleDot,
  FilePen,
  FilePlus,
  Hexagon,
  MessagesSquare,
  Pi,
  Search,
  Sparkles,
  SquareTerminal,
  Triangle,
  Wrench,
} from "lucide-react";
import { type ReactNode, useEffect, useMemo, useState } from "react";
import Markdown from "react-markdown";
import remarkGfm from "remark-gfm";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogDescription, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { Skeleton } from "@/components/ui/skeleton";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import { useTheme } from "@/hooks/use-theme";
import { api } from "@/lib/api";
import { since, tildify } from "@/lib/format";
import { APP_LABELS, usePrefs } from "@/lib/prefs";
import { resumeSession, useSessions } from "@/lib/queries";
import type { AgentSession, ConversationPage, ConvItem, SessionLink, Strength, ToolView } from "@/lib/types";
import { setUi, useUi } from "@/lib/ui";
import { cn } from "@/lib/utils";

/** Each source's icon, by its id in clove's SESSION_SOURCES; others get a bot. */
const ICONS: Record<string, typeof Bot> = { claude: Sparkles, codex: Hexagon, pi: Pi, agy: Triangle };

export function SourceIcon({ source, className }: { source: string; className?: string }) {
  const Icon = ICONS[source] ?? Bot;
  return <Icon className={cn("size-3.5 shrink-0", className)} />;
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

function LiveBadge({ live }: { live: AgentSession["live"] }) {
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

function ResumeButton({ s, small }: { s: AgentSession; small?: boolean }) {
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
export function SessionRow({ link: l, compact }: { link: SessionLink; compact?: boolean }) {
  const open = () => l.can_read && setUi({ conversation: { id: l.id } });
  return (
    <li
      className={cn(
        "group flex min-h-9 items-center gap-2.5 rounded-md px-2 py-1",
        l.can_read && "cursor-pointer hover:bg-foreground/[0.04]",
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

/** A clone's agent sessions as a details section (map drawer). */
export function SessionsSection({ root, name, max = 4 }: { root: string; name: string; max?: number }) {
  const { data, isLoading } = useSessions(root);
  const links = data?.[name] ?? [];
  return (
    <div className="flex min-w-0 flex-col gap-1.5">
      <div className="flex items-center gap-2">
        <h3 className="text-[11px] font-medium tracking-wide text-muted-foreground uppercase">Agent sessions</h3>
        {links.length > max && (
          <button
            type="button"
            className="ml-auto text-[11.5px] text-bottle hover:underline"
            onClick={() => setUi({ sessions: { root, clone: name } })}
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
            <SessionRow key={`${l.source}:${l.id}`} link={l} />
          ))}
        </ul>
      )}
    </div>
  );
}

/** A small pill for a clone's row: how many sessions, the best title on hover. */
export function SessionsPill({ root, name, links }: { root: string; name: string; links: SessionLink[] | undefined }) {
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
            setUi({ sessions: { root, clone: name } });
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

/** The sessions linked to one clone. */
export function SessionsDialog() {
  const { sessions: open } = useUi();
  const { data, isLoading } = useSessions(open?.root);
  const links = open ? (data?.[open.clone] ?? []) : [];
  return (
    <Dialog open={!!open} onOpenChange={(o) => !o && setUi({ sessions: null })}>
      <DialogContent className="max-w-[680px] gap-4 rounded-xl sm:max-w-[680px]">
        <DialogHeader>
          <DialogTitle className="text-[15px]">
            Agent sessions in <span className="font-mono">{open?.clone}</span>
          </DialogTitle>
          <DialogDescription className="text-[13px] leading-relaxed">
            Read from the agents' own logs on this Mac: sessions that made the clone, ran in it, ran on its branch, or
            named it in their tool calls. Nothing leaves the machine.
          </DialogDescription>
        </DialogHeader>
        <div className="max-h-[min(460px,60vh)] overflow-y-auto">
          {isLoading && <Skeleton className="h-4 w-56" />}
          {!isLoading && links.length === 0 && (
            <p className="py-5 text-center text-[12.5px] text-muted-foreground">No agent session linked.</p>
          )}
          <ul className="-mx-2 flex flex-col">
            {links.map((l) => (
              <SessionRow key={`${l.source}:${l.id}`} link={l} />
            ))}
          </ul>
        </div>
      </DialogContent>
    </Dialog>
  );
}

// ---- the conversation ------------------------------------------------------

const PAGE = 200;

function Md({ text }: { text: string }) {
  return (
    <div className="conv-md">
      <Markdown remarkPlugins={[remarkGfm]}>{text}</Markdown>
    </div>
  );
}

const THEME = { dark: "vitesse-dark", light: "vitesse-light" } as const;

function useDiffOptions() {
  const theme = useTheme();
  return useMemo(
    () => ({
      theme: THEME,
      themeType: theme,
      diffStyle: "unified" as const,
      overflow: "wrap" as const,
      disableFileHeader: false,
    }),
    [theme],
  );
}

/** A tool call's input drawn by its shape: a diff, a file, a command, todos. */
function ToolBody({ view, detail }: { view?: ToolView; detail: string }) {
  const options = useDiffOptions();
  if (!view) return detail ? <pre className="conv-pre">{detail}</pre> : null;
  switch (view.view) {
    case "edit":
      return (
        <MultiFileDiff
          oldFile={{ name: view.path, contents: view.old }}
          newFile={{ name: view.path, contents: view.new }}
          options={options}
          disableWorkerPool
          className="conv-diff"
        />
      );
    case "write":
      return (
        <CodeFile
          file={{ name: view.path, contents: view.content }}
          options={options}
          disableWorkerPool
          className="conv-diff"
        />
      );
    case "patch":
      return view.text.startsWith("*** Begin Patch") ? (
        <pre className="conv-pre">{view.text}</pre>
      ) : (
        <PatchDiff patch={view.text} options={options} disableWorkerPool className="conv-diff" />
      );
    case "shell":
      return <pre className="conv-pre">$ {view.command}</pre>;
    case "todos":
      return (
        <ul className="flex flex-col gap-0.5 py-1 text-[12.5px]">
          {view.items.map((t) => (
            <li key={t.text} className="flex items-start gap-2">
              {t.status === "completed" ? (
                <CircleCheck className="mt-0.5 size-3.5 shrink-0 text-bottle" />
              ) : t.status === "in_progress" ? (
                <CircleDot className="mt-0.5 size-3.5 shrink-0 text-amber" />
              ) : (
                <CircleDashed className="mt-0.5 size-3.5 shrink-0 text-faint" />
              )}
              <span className={cn(t.status === "completed" && "text-muted-foreground line-through")}>{t.text}</span>
            </li>
          ))}
        </ul>
      );
  }
}

const TOOL_ICONS: Record<string, typeof Wrench> = {
  edit: FilePen,
  write: FilePlus,
  patch: FilePen,
  shell: SquareTerminal,
  todos: CircleCheck,
};

function ToolCall({ item: t, onAgent }: { item: Extract<ConvItem, { kind: "tool" }>; onAgent: (id: string) => void }) {
  const [open, setOpen] = useState(false);
  const Icon = (t.view && TOOL_ICONS[t.view.view]) || (t.agent ? Bot : Wrench);
  const summary =
    t.result === null
      ? "no result"
      : t.error
        ? "failed"
        : t.result_lines > 1
          ? `${t.result_lines} lines`
          : t.result.slice(0, 60);
  return (
    <div className="conv-tool">
      <button
        type="button"
        className="flex w-full min-w-0 items-center gap-2 rounded-md px-2 py-1 text-left text-[12px] hover:bg-foreground/[0.04]"
        onClick={() => setOpen(!open)}
        aria-expanded={open}
      >
        <ChevronRight className={cn("size-3 shrink-0 text-faint transition-transform", open && "rotate-90")} />
        <Icon className="size-3.5 shrink-0 text-muted-foreground" />
        <span className="shrink-0 font-medium">{t.name}</span>
        <span className="min-w-0 truncate font-mono text-[11.5px] text-muted-foreground">{t.input}</span>
        <span className={cn("ml-auto shrink-0 pl-2 text-[11px]", t.error ? "text-rose" : "text-faint")}>{summary}</span>
      </button>
      {open && (
        <div className="ml-7 flex flex-col gap-1.5 pt-1 pb-2">
          <ToolBody view={t.view} detail={t.detail} />
          {t.agent && (
            <div>
              <Button
                variant="outline"
                size="xs"
                className="h-6 text-[11.5px]"
                onClick={() => onAgent(t.agent as string)}
              >
                <Bot className="size-3" /> Open the subagent's conversation
              </Button>
            </div>
          )}
          {t.result !== null && (
            <pre className={cn("conv-pre conv-result", t.error && "text-rose")}>{t.result || "(empty)"}</pre>
          )}
        </div>
      )}
    </div>
  );
}

function Thinking({ text }: { text: string }) {
  const [open, setOpen] = useState(false);
  return (
    <button
      type="button"
      className="flex w-full items-start gap-2 rounded-md px-2 py-0.5 text-left text-[12px] text-faint hover:bg-foreground/[0.03]"
      onClick={() => setOpen(!open)}
      aria-expanded={open}
    >
      <Brain className="mt-0.5 size-3.5 shrink-0" />
      {open ? <span className="whitespace-pre-wrap">{text}</span> : <span>Thinking…</span>}
    </button>
  );
}

function ItemView({ item, label, onAgent }: { item: ConvItem; label: string; onAgent: (id: string) => void }) {
  switch (item.kind) {
    case "user":
      return (
        <div className="conv-user">
          <div className="mb-0.5 text-[11px] font-medium text-bottle">You</div>
          <Md text={item.text} />
        </div>
      );
    case "assistant":
      return (
        <div className="conv-assistant">
          <div className="mb-0.5 text-[11px] font-medium text-muted-foreground">{label}</div>
          <Md text={item.text} />
        </div>
      );
    case "thinking":
      return <Thinking text={item.text} />;
    case "note":
      return <div className="py-1 text-center text-[11.5px] text-faint">· {item.text} ·</div>;
    case "tool":
      return <ToolCall item={item} onAgent={onAgent} />;
  }
}

const textOf = (i: ConvItem) =>
  i.kind === "tool" ? `${i.name} ${i.input} ${i.detail} ${i.result ?? ""}` : "text" in i ? i.text : "";

/** A session's conversation, newest page first, earlier pages on demand. */
export function ConversationDialog() {
  const { conversation: open } = useUi();
  const [stack, setStack] = useState<string[]>([]);
  useEffect(() => setStack(open ? [open.id] : []), [open]);
  const id = stack[stack.length - 1];
  return (
    <Dialog open={!!open} onOpenChange={(o) => !o && setUi({ conversation: null })}>
      <DialogContent className="flex h-[min(860px,88vh)] max-w-[920px] flex-col gap-0 overflow-hidden rounded-xl p-0 sm:max-w-[920px]">
        {id && (
          <Conversation
            key={id}
            id={id}
            back={stack.length > 1 ? () => setStack(stack.slice(0, -1)) : undefined}
            onAgent={(a) => setStack([...stack, a])}
          />
        )}
      </DialogContent>
    </Dialog>
  );
}

function Conversation({ id, back, onAgent }: { id: string; back?: () => void; onAgent: (id: string) => void }) {
  const latest = useQuery({
    queryKey: ["conversation", id],
    queryFn: () => api.conversation(id, null, PAGE),
    staleTime: 5000,
  });
  const [earlier, setEarlier] = useState<ConversationPage[]>([]);
  const [loading, setLoading] = useState(false);
  const [query, setQuery] = useState("");
  const pages = latest.data ? [...earlier, latest.data] : [];
  const first = pages[0];
  const s = latest.data?.session;
  const items = pages.flatMap((p) => p.items);
  const q = query.trim().toLowerCase();
  const shown = q ? items.filter((i) => textOf(i).toLowerCase().includes(q)) : items;
  const label = s ? (s.kind ? `${s.source_label} subagent` : s.source_label) : "";
  const loadEarlier = async () => {
    if (!first || first.start === 0) return;
    setLoading(true);
    try {
      const p = await api.conversation(id, first.start, PAGE);
      setEarlier((e) => [p, ...e]);
    } finally {
      setLoading(false);
    }
  };
  return (
    <>
      <DialogHeader className="gap-1 border-b px-5 pt-4 pb-3">
        <div className="flex items-center gap-2 pr-8">
          {back && (
            <Button variant="ghost" size="icon-xs" aria-label="Back to the parent session" onClick={back}>
              <ArrowLeft />
            </Button>
          )}
          {s && <SourceIcon source={s.source} className="text-muted-foreground" />}
          <DialogTitle className="truncate text-[15px]">{s?.title ?? "Conversation"}</DialogTitle>
          {s && <LiveBadge live={s.live} />}
          <div className="ml-auto flex items-center gap-2">{s && <ResumeButton s={s} />}</div>
        </div>
        <DialogDescription className="flex items-center gap-2 text-[12px]">
          {s && (
            <>
              <span>{label}</span>
              {s.parent_title && <span className="truncate">· subagent of {s.parent_title}</span>}
              {s.cwd && <span className="truncate font-mono text-[11.5px]">· {tildify(s.cwd)}</span>}
              <span className="shrink-0">· {ago(s.last_at)}</span>
            </>
          )}
        </DialogDescription>
        <div className="relative mt-1">
          <Search className="pointer-events-none absolute top-1/2 left-2 size-3.5 -translate-y-1/2 text-faint" />
          <Input
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            placeholder="Search the loaded conversation"
            className="h-7 pl-7 text-[12.5px]"
          />
        </div>
      </DialogHeader>
      <div className="min-h-0 flex-1 overflow-y-auto px-5 py-3" data-testid="conversation">
        {latest.isLoading && <Skeleton className="h-4 w-64" />}
        {latest.error && <p className="text-[12.5px] text-rose">{String(latest.error)}</p>}
        {first && first.start > 0 && (
          <div className="pb-2 text-center">
            <Button variant="outline" size="xs" className="h-6 text-[11.5px]" disabled={loading} onClick={loadEarlier}>
              {loading ? "Loading…" : `Load earlier (${first.start} more lines)`}
            </Button>
          </div>
        )}
        <div className="flex flex-col gap-2">
          {shown.map((i, n) => (
            <ItemView key={`${i.kind}-${i.at}-${n}`} item={i} label={label} onAgent={onAgent} />
          ))}
          {q && shown.length === 0 && (
            <p className="py-6 text-center text-[12.5px] text-muted-foreground">Nothing loaded matches.</p>
          )}
        </div>
      </div>
    </>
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
