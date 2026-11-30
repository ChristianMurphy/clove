// The per-release chart: bench_new's `clove new` on every release tag, from
// bench-history.json.
import type { CSSProperties } from "react";
import history from "../data/bench-history.json";
import { seconds } from "./data";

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

export function Releases() {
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
