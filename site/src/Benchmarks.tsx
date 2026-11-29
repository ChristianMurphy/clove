// /benchmarks/: real repos from the benchmark suite (scripts/bench), then bench_new per
// release. Both read committed data files; see docs/benchmarks.md.
import type { CSSProperties, ReactNode } from "react";
import { Mark } from "./brand-icons";
import { REPO } from "./components";
import history from "./data/bench-history.json";
import repos from "./data/bench-repos.json";
import { Backdrop, FooterLinks, Nav } from "./layout";
import { Bar, Kicker } from "./visuals";

type RepoRow = (typeof repos)[number];
type Release = {
  version: string;
  commit: string | null;
  date: string;
  runner: string;
  source: string;
  run: string | null;
  machine: string;
  cold: Record<string, number>;
  spare: Record<string, number>;
};
// Step names differ between releases, so the JSON's inferred types don't line up.
const releases = history as unknown as Release[];

const d = (ms: number) => ({ "--d": `${ms}ms` }) as CSSProperties;

export function seconds(s: number): string {
  if (s < 1) return `${Math.round(s * 1000)} ms`;
  if (s < 120) return `${s.toFixed(1)} s`;
  return `${(s / 60).toFixed(1)} min`;
}

export function bytes(b: number): string {
  const n = Math.max(b, 0);
  for (const [unit, size] of [
    ["GB", 2 ** 30],
    ["MB", 2 ** 20],
    ["KB", 2 ** 10],
  ] as const) {
    if (n >= size) return `${(n / size).toFixed(n < 10 * size ? 1 : 0)} ${unit}`;
  }
  return `${n} B`;
}

const times = (x: number) => `${x >= 10 ? Math.round(x) : x.toFixed(1)}×`;

/** Why each repo is in the set, and what its setup runs. Toolchains are keys of MARKS. */
const PICKS: Record<string, { why: string; tools: string[] }> = {
  "next.js": {
    why: "A large pnpm monorepo with a turbo build. pnpm already links from a shared store, so the baseline is cheap.",
    tools: ["pnpm", "turbo", "node"],
  },
  "cal.com": {
    why: "A yarn monorepo whose install writes 5 GB of real files, then runs Prisma codegen.",
    tools: ["yarn", "prisma", "node"],
  },
  airflow: {
    why: "Many toolchains in one repo: Python with uv, React UIs, and Go and Java SDKs.",
    tools: ["uv", "python", "pnpm", "react", "go", "gradle"],
  },
  prefect: {
    why: "A mid-size Python project with two JavaScript front ends.",
    tools: ["uv", "python", "npm", "react"],
  },
  zed: {
    why: "A large Rust app, to see what happens to a 20 GB target folder.",
    tools: ["cargo"],
  },
};

const ORDER = ["next.js", "cal.com", "airflow", "prefect", "zed"];
const rank = (r: string) => (ORDER.includes(r) ? ORDER.indexOf(r) : ORDER.length);

/** Where clove gains little, said next to the row. Derived from the data, so it can't drift. */
function weakNote(r: RepoRow): string | null {
  const ratio = r.worktree_s / r.clove_s;
  if (r.after_new && r.os === "macos")
    return `Includes "${r.after_new}" in the clone. On macOS, cargo rebuilds about 130 crates because their build outputs point to the golden image, which gets unmounted after init. This is a known clove bug.`;
  if (r.after_new)
    return `Includes "${r.after_new}" in the clone, which just relinks the zed binary.`;
  if (ratio < 4)
    return "The package manager links straight from its local cache, so a regular worktree is already fast here.";
  return null;
}

function RepoCard({
  r,
  i,
  className = "",
  style,
}: {
  r: RepoRow;
  i: number;
  className?: string;
  style?: CSSProperties;
}) {
  const max = r.worktree_s;
  const pct = (s: number) => Math.max((s / max) * 100, 0.6);
  const note = weakNote(r);
  const ratio = r.worktree_s / r.clove_s;
  const disk = r.worktree_bytes / r.clove_bytes;
  return (
    <div
      data-reveal
      style={{ ...d(i * 80), ...style }}
      className={`glass min-w-0 px-5 py-4 ${className}`}
    >
      <div className="flex flex-wrap items-baseline justify-between gap-x-3 gap-y-1">
        <a
          href={r.url}
          className="inline-flex items-center gap-2 font-mono text-[1rem] text-ink no-underline hover:text-bottle"
        >
          <Mark name={r.repo} size={15} />
          {r.repo}
        </a>
        <span
          className={`font-mono text-[0.75rem] ${ratio < 4 ? "text-peel" : "text-bottle"}`}
          title="worktree + setup, divided by clove new"
        >
          {times(ratio)} faster · {times(disk)} less disk
        </span>
      </div>
      <p className="mt-1 font-mono text-[0.68rem] break-words text-dim">{r.setup}</p>
      <div className="mt-4 grid gap-3 font-mono text-[0.75rem]">
        <Line label="worktree + setup" value={seconds(r.worktree_s)} disk={bytes(r.worktree_bytes)}>
          <Bar w={pct(r.worktree_s)} color="var(--peel)" h={6} at={i * 80} />
        </Line>
        <Line
          label={r.after_new ? "clove new + build" : "clove new"}
          value={seconds(r.clove_s)}
          disk={bytes(r.clove_bytes)}
        >
          <Bar w={pct(r.clove_s)} color="var(--bottle)" h={6} at={i * 80 + 150} />
        </Line>
        {r.spare_s !== null && (
          <Line label="with a spare" value={seconds(r.spare_s)}>
            <Bar w={pct(r.spare_s)} color="rgba(124,196,155,0.55)" h={6} at={i * 80 + 300} />
          </Line>
        )}
      </div>
      <p className="mt-3 font-mono text-[0.68rem] text-dim">
        clove init (one-time): {seconds(r.init_s)} ·{" "}
        {r.iterations === 1 ? "1 run" : `median of ${r.iterations}`}
      </p>
      {note && (
        <p className="mt-3 border-l-2 border-peel/50 pl-3 text-[0.85rem] leading-[1.45] text-ink-2">
          {note}
        </p>
      )}
    </div>
  );
}

function Line({
  label,
  value,
  disk,
  children,
}: {
  label: string;
  value: string;
  disk?: string;
  children: ReactNode;
}) {
  return (
    <div>
      <div className="mb-1.5 flex justify-between gap-3 text-muted">
        <span>{label}</span>
        <span>
          <span className="text-ink">{value}</span>
          {disk && <span className="text-dim"> · {disk}</span>}
        </span>
      </div>
      {children}
    </div>
  );
}

const OS_LABEL: Record<string, string> = { macos: "macOS", linux: "Linux" };
const OS_HOW: Record<string, string> = {
  macos:
    "Clones are APFS disk images. Cold mounts a new image; with a spare, one is already mounted and ready.",
  linux: "Clones are btrfs snapshots. Since there's nothing to mount, there's no spare.",
};

function OsHeader({
  os,
  rows,
  className = "",
}: {
  os: string;
  rows: RepoRow[];
  className?: string;
}) {
  // One line per runner image. The shortest description: not every run recorded the CPU.
  const byRunner = new Map<string, string>();
  for (const r of rows) {
    const key = r.runner ?? r.machine;
    const seen = byRunner.get(key);
    if (seen === undefined || r.machine.length < seen.length) byRunner.set(key, r.machine);
  }
  const machines = [...byRunner.values()];
  return (
    <div className={`min-w-0 pb-1 ${className}`}>
      <h3 className="m-0 flex items-center gap-2.5 text-[1.5rem] font-normal">
        <Mark name={os} size={20} className="text-ink-2" />
        {OS_LABEL[os] ?? os}
      </h3>
      <p className="mt-1 mb-0 text-[0.9rem] leading-[1.5] text-muted">
        {OS_HOW[os]} Runner: {machines.join("; ")}.
      </p>
    </div>
  );
}

function Picks() {
  const seen = new Map<string, RepoRow>();
  for (const r of repos) if (!seen.has(r.repo)) seen.set(r.repo, r);
  const rows = [...seen.values()].sort((a, b) => rank(a.repo) - rank(b.repo));
  return (
    <ul className="m-0 mb-14 grid list-none gap-3 p-0 sm:grid-cols-2 lg:grid-cols-3">
      {rows.map((r, i) => {
        const pick = PICKS[r.repo];
        return (
          <li key={r.repo} data-reveal style={d(i * 60)} className="glass min-w-0 px-5 py-4">
            <a
              href={r.url}
              className="inline-flex items-center gap-2 font-mono text-[1rem] text-ink no-underline hover:text-bottle"
            >
              <Mark name={r.repo} size={16} />
              {r.repo}
            </a>
            <span className="ml-2 font-mono text-[0.68rem] text-dim">
              {r.tracked_files.toLocaleString("en-US")} files
            </span>
            {pick && (
              <>
                <p className="mt-2 mb-0 text-[0.9rem] leading-[1.5] text-ink-2">{pick.why}</p>
                <div className="mt-3 flex flex-wrap gap-1.5">
                  {pick.tools.map((t) => (
                    <span
                      key={t}
                      className="inline-flex items-center gap-1.5 rounded border border-rule px-1.5 py-0.5 font-mono text-[0.68rem] text-muted"
                    >
                      <Mark name={t} size={11} />
                      {t}
                    </span>
                  ))}
                </div>
              </>
            )}
          </li>
        );
      })}
    </ul>
  );
}

function RepoGrid() {
  const repoNames = [...new Set(repos.map((r) => r.repo))].sort(
    (a, b) => rank(a) - rank(b) || a.localeCompare(b),
  );
  const byOs = (os: string) =>
    repos
      .filter((r) => r.os === os)
      .sort((a, b) => rank(a.repo) - rank(b.repo) || a.repo.localeCompare(b.repo));
  const macos = byOs("macos");
  const linux = byOs("linux");
  const rowOf = (repo: string) => ({ "--row": repoNames.indexOf(repo) + 2 }) as CSSProperties;
  return (
    <div className="grid gap-4 lg:grid-cols-2 lg:gap-x-8 lg:gap-y-4">
      {macos.length > 0 && (
        <>
          <OsHeader os="macos" rows={macos} className="lg:col-start-1 lg:row-start-1" />
          {macos.map((r, i) => (
            <RepoCard
              key={`macos-${r.repo}`}
              r={r}
              i={i}
              style={rowOf(r.repo)}
              className="lg:col-start-1 lg:row-start-[var(--row)]"
            />
          ))}
        </>
      )}
      {linux.length > 0 && (
        <>
          <OsHeader
            os="linux"
            rows={linux}
            className="mt-8 lg:col-start-2 lg:row-start-1 lg:mt-0"
          />
          {linux.map((r, i) => (
            <RepoCard
              key={`linux-${r.repo}`}
              r={r}
              i={i}
              style={rowOf(r.repo)}
              className="lg:col-start-2 lg:row-start-[var(--row)]"
            />
          ))}
        </>
      )}
    </div>
  );
}

/* ---------------------------------------------------------------- chart */

function niceMax(v: number): number {
  const step = 10 ** Math.floor(Math.log10(v));
  for (const m of [1, 1.5, 2, 2.5, 3, 4, 5, 6, 8, 10]) if (m * step >= v) return m * step;
  return 10 * step;
}

const SERIES = [
  { key: "cold" as const, label: "cold", color: "var(--peel)" },
  { key: "spare" as const, label: "with a spare", color: "var(--bottle)" },
];

/** `clove new` total per release. One release is drawn as points, never a line. */
function Chart({ width, height, font }: { width: number; height: number; font: number }) {
  const pad = { l: font * 5.2, r: font * 2.5, t: font * 1.5, b: font * 2.8 };
  const iw = width - pad.l - pad.r;
  const ih = height - pad.t - pad.b;
  const top = niceMax(Math.max(...releases.map((r) => r.cold["new total"])) * 1.1);
  const ticks = [0, 0.25, 0.5, 0.75, 1].map((f) => f * top);
  const n = releases.length;
  const x = (i: number) => pad.l + (n === 1 ? iw / 2 : (i / (n - 1)) * iw);
  const y = (ms: number) => pad.t + ih - (ms / top) * ih;
  // Thin the version labels so they never overlap.
  const every = Math.max(1, Math.ceil((n * font * 5.5) / iw));
  return (
    <svg
      viewBox={`0 0 ${width} ${height}`}
      className="block h-auto w-full"
      role="img"
      aria-label="clove new time per release, cold and with a spare"
      style={{ fontFamily: "var(--font-mono)" }}
    >
      {ticks.map((t) => (
        <g key={t}>
          <line
            x1={pad.l}
            x2={width - pad.r}
            y1={y(t)}
            y2={y(t)}
            stroke="var(--rule)"
            strokeDasharray={t ? "2 4" : undefined}
          />
          <text
            x={pad.l - font * 0.6}
            y={y(t)}
            dy="0.35em"
            textAnchor="end"
            fontSize={font}
            fill="var(--dim)"
          >
            {t >= 1000 ? `${(t / 1000).toFixed(t % 1000 ? 1 : 0)} s` : `${Math.round(t)} ms`}
          </text>
        </g>
      ))}
      {releases.map((r, i) =>
        i % every && i !== n - 1 ? null : (
          <text
            key={r.version}
            x={x(i)}
            y={height - pad.b + font * 1.7}
            textAnchor="middle"
            fontSize={font}
            fill="var(--muted)"
          >
            v{r.version}
          </text>
        ),
      )}
      {SERIES.map((s) => {
        const pts = releases.map((r, i) => [x(i), y(r[s.key]["new total"])] as const);
        const last = releases[n - 1][s.key]["new total"];
        const [lx, ly] = pts[n - 1];
        return (
          <g key={s.key}>
            {n > 1 && (
              <polyline
                points={pts.map((p) => p.join(",")).join(" ")}
                fill="none"
                stroke={s.color}
                strokeWidth={2}
                strokeLinejoin="round"
              />
            )}
            {pts.map(([px, py], i) => (
              <circle
                key={releases[i].version}
                cx={px}
                cy={py}
                r={font * 0.38}
                fill="var(--paper)"
                stroke={s.color}
                strokeWidth={2}
              >
                <title>{`v${releases[i].version}, ${s.label}: ${Math.round(releases[i][s.key]["new total"])} ms`}</title>
              </circle>
            ))}
            <text
              x={lx + font * 0.8}
              y={ly}
              dy="0.35em"
              fontSize={font}
              fill={s.color}
              textAnchor={n === 1 ? "start" : "end"}
              transform={n === 1 ? undefined : `translate(${-font * 1.6} ${-font * 1.1})`}
            >
              {seconds(last / 1000)}
            </text>
          </g>
        );
      })}
    </svg>
  );
}

function Legend() {
  return (
    <div className="flex flex-wrap gap-5 font-mono text-[0.75rem] text-muted">
      {SERIES.map((s) => (
        <span key={s.key} className="inline-flex items-center gap-2">
          <span className="h-[3px] w-5 rounded-full" style={{ background: s.color }} />
          {s.label}
        </span>
      ))}
    </div>
  );
}

const STEPS = ["mount", "checkout", "copy files", "new other", "new total"];

function Releases() {
  if (!releases.length) {
    return <p className="glass px-5 py-4 text-ink-2">No releases benchmarked yet.</p>;
  }
  const latest = releases[releases.length - 1];
  const runners = [...new Set(releases.map((r) => `${r.runner} (${r.machine})`))];
  return (
    <div className="grid gap-8 lg:grid-cols-[minmax(0,1.6fr)_minmax(0,1fr)]">
      <figure data-reveal className="glass m-0 px-4 py-5 sm:px-6">
        <div className="mb-4 flex flex-wrap items-baseline justify-between gap-3">
          <span className="font-mono text-[0.8rem] text-ink">clove new (median)</span>
          <Legend />
        </div>
        <div className="sm:hidden">
          <Chart width={340} height={240} font={11} />
        </div>
        <div className="hidden sm:block">
          <Chart width={760} height={300} font={12} />
        </div>
        <figcaption className="mt-3 text-[0.82rem] leading-[1.5] text-muted">
          {runners.join("; ")}. Most of the cold time is mounting the disk image, which swings quite
          a bit on shared CI runners.
          {releases.length === 1 ? " One release recorded so far." : null}
        </figcaption>
      </figure>
      <div data-reveal style={d(120)} className="min-w-0">
        <p className="mb-3 font-mono text-[0.75rem] text-muted">
          v{latest.version} by step{" "}
          {latest.run && (
            <a className="text-bottle" href={latest.run}>
              view run
            </a>
          )}
        </p>
        <table className="w-full border-collapse font-mono text-[0.78rem]">
          <thead>
            <tr className="text-left text-dim">
              <th className="py-1.5 font-normal">step</th>
              <th className="py-1.5 text-right font-normal">cold</th>
              <th className="py-1.5 text-right font-normal">spare</th>
            </tr>
          </thead>
          <tbody>
            {[...(latest.spare["claim spare"] !== undefined ? ["claim spare"] : []), ...STEPS].map(
              (s) => (
                <tr
                  key={s}
                  className={`border-t border-rule ${s === "new total" ? "text-ink" : "text-ink-2"}`}
                >
                  <td className="py-1.5">{s}</td>
                  <td className="py-1.5 text-right">{ms(latest.cold[s])}</td>
                  <td className="py-1.5 text-right">{ms(latest.spare[s])}</td>
                </tr>
              ),
            )}
          </tbody>
        </table>
      </div>
    </div>
  );
}

function ms(v: number | undefined): string {
  if (v === undefined) return "-";
  return v < 10 ? `${v.toFixed(1)} ms` : `${Math.round(v)} ms`;
}

function Section({
  id,
  kicker,
  title,
  copy,
  children,
}: {
  id: string;
  kicker: string;
  title: string;
  copy: ReactNode;
  children: ReactNode;
}) {
  return (
    <section id={id} className="mx-auto max-w-[76rem] px-5 py-14 sm:px-8 sm:py-20">
      <div data-reveal>
        <Kicker>{kicker}</Kicker>
      </div>
      <h2 className="mt-4 text-[2rem] leading-[1.1] font-normal tracking-[-0.02em] sm:text-[2.8rem]">
        {title}
      </h2>
      <div className="mt-4 max-w-[44rem] text-[1.05rem] leading-[1.6] text-ink-2">{copy}</div>
      <div className="mt-10">{children}</div>
    </section>
  );
}

const code = (s: string) => <code className="font-mono text-[0.9em] text-ink">{s}</code>;

export function Benchmarks() {
  const versions = [...new Set(repos.map((r) => r.clove_version))].join(", ");
  return (
    <>
      <Backdrop />
      <Nav />
      <header className="mx-auto max-w-[76rem] px-5 pt-10 sm:px-8 sm:pt-16">
        <Kicker>benchmarks</Kicker>
        <h1 className="mt-5 max-w-[18ch] text-[2.8rem] leading-[1.02] font-normal tracking-[-0.03em] sm:text-[4.4rem]">
          How fast is clove?
        </h1>
        <p className="mt-6 max-w-[42rem] text-[1.15rem] leading-[1.55] text-ink-2">
          We timed creating a ready-to-work branch on five open-source repos, comparing a normal{" "}
          {code("git worktree")} setup against {code("clove new")} on macOS and Linux. Further down,
          we also track {code("clove new")} across every release.
        </p>
      </header>
      <main>
        <Section
          id="repos"
          kicker="macOS and Linux"
          title="Five open-source repos"
          copy={
            <>
              For each repo, we compare {code("git worktree add")} plus its install and build steps
              against {code("clove new")}. Both run the steps {code("clove init")} detects, plus any
              build the project's contributing guide asks for. Disk usage is the drop in free space
              on the volume. All numbers are medians, measured with clove {versions}.
            </>
          }
        >
          <Picks />
          <RepoGrid />
        </Section>
        <Section
          id="releases"
          kicker="release history"
          title="Tracking every release"
          copy={
            <>
              On every release tag, {code("bench_new")} creates a synthetic repo with 5,000 tracked
              files and 20,000 ignored files, then times {code("clove new")} to catch slowdowns
              early. macOS only for now.
            </>
          }
        >
          <Releases />
        </Section>
        <Section
          id="method"
          kicker="method"
          title="Caveats"
          copy={
            <>
              Want every detail?{" "}
              <a className="text-bottle" href="/docs/benchmarks/">
                Read the full methodology in the docs →
              </a>
            </>
          }
        >
          <ul className="m-0 grid max-w-[46rem] list-none gap-4 p-0 text-[0.98rem] leading-[1.55] text-ink-2">
            <Item>
              GitHub Actions runners are small VMs, slower and noisier than a laptop. Run times can
              vary by around 30%, so every number here is a median.
            </Item>
            <Item>
              Package caches are warmed up beforehand. If a branch changes a lockfile, downloading
              new packages isn't timed here.
            </Item>
            <Item>
              Setup covers installs and local builds only. Anything that needs Docker or a database,
              like cal.com's {code("yarn dx")}, is left out.
            </Item>
            <Item>
              {code("clove init")} takes longer than setting up a single worktree, because tools
              like pnpm and uv have to copy files into the new volume instead of linking from their
              cache. You only pay that cost once per repo, or when a lockfile changes.
            </Item>
            <Item>
              Disk usage is measured from free space on the volume, which other background processes
              touch too. Treat anything under 20 MB as noise.
            </Item>
          </ul>
          <p className="mt-8 font-mono text-[0.75rem] text-dim">
            Data:{" "}
            <a className="text-muted hover:text-ink" href={`${REPO}/tree/main/site/src/data`}>
              site/src/data
            </a>{" "}
            · scripts:{" "}
            <a
              className="text-muted hover:text-ink"
              href={`${REPO}/tree/main/scripts/bench`}
            >
              scripts/bench
            </a>
            ,{" "}
            <a
              className="text-muted hover:text-ink"
              href={`${REPO}/blob/main/crates/clove-core/examples/bench_new.rs`}
            >
              bench_new.rs
            </a>
          </p>
        </Section>
      </main>
      <footer className="pt-8 pb-14">
        <FooterLinks />
      </footer>
    </>
  );
}

function Item({ children }: { children: ReactNode }) {
  return <li className="border-l-2 border-bottle/30 pl-4">{children}</li>;
}
