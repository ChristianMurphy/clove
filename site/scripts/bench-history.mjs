// Adds release bench results (bench-release.mjs output, one file per job) to
// src/data/bench-history.json, the per-release history the /benchmarks/ page
// charts. The bench workflow runs it after its jobs.
//
//   node scripts/bench-history.mjs add job-0.json job-1.json ... \
//     --runner macos-26 [--run <actions run url>] [--reset]
//
// A release in the files replaces its entry; --reset starts the file over.
// Each value is the median of every timed cycle of every job; p25 and p75 are
// over the same cycles.
import { readFile, writeFile } from "node:fs/promises";

const FILE = new URL("../src/data/bench-history.json", import.meta.url);

function flag(args, name, fallback) {
  const i = args.indexOf(`--${name}`);
  if (i < 0) {
    if (fallback === undefined) throw new Error(`--${name} is required`);
    return fallback;
  }
  return args[i + 1];
}

/** "0.1.9" < "0.1.10"; prereleases sort before their release. */
function semver(a, b) {
  const parse = (v) => {
    const [core, pre = ""] = v.split("-");
    return [...core.split(".").map(Number), pre];
  };
  const [x, y] = [parse(a), parse(b)];
  for (let i = 0; i < 3; i++) if (x[i] !== y[i]) return x[i] - y[i];
  if (x[3] === y[3]) return 0;
  if (!x[3]) return 1;
  if (!y[3]) return -1;
  return x[3] < y[3] ? -1 : 1;
}

const round = (ms) => Math.round(ms * 10) / 10;

function quantile(sorted, q) {
  const i = (sorted.length - 1) * q;
  const lo = Math.floor(i);
  return sorted[lo] + (sorted[Math.min(lo + 1, sorted.length - 1)] - sorted[lo]) * (i - lo);
}

function stats(samples) {
  const s = [...samples].sort((a, b) => a - b);
  return {
    median: round(quantile(s, 0.5)),
    p25: round(quantile(s, 0.25)),
    p75: round(quantile(s, 0.75)),
    n: s.length,
  };
}

/** Per mode: new and rm over all cycles, each job's new median, and the
 * median of each step clove reported for new. */
function mode(runs) {
  const steps = {};
  for (const r of runs)
    for (const row of r.steps)
      for (const [k, v] of Object.entries(row)) (steps[k] ??= []).push(v);
  const out = {
    new: stats(runs.flatMap((r) => r.new_ms)),
    rm: stats(runs.flatMap((r) => r.rm_ms)),
    job_medians: runs.map((r) => stats(r.new_ms).median),
    steps: Object.fromEntries(Object.entries(steps).map(([k, v]) => [k, stats(v).median])),
  };
  const missed = runs.reduce((a, r) => a + (r.missed_spare ?? 0), 0);
  if (missed) out.missed_spare = missed;
  return out;
}

async function add(args) {
  const valued = new Set(["--runner", "--run"]);
  const files = args.filter((a, i) => !a.startsWith("--") && !valued.has(args[i - 1]));
  if (!files.length) throw new Error("usage: bench-history.mjs add <job.json>... --runner R");
  const reports = [];
  for (const f of files) {
    const r = JSON.parse(await readFile(f, "utf8"));
    if (r.bench !== "clove-release") throw new Error(`${f}: not a bench-release.mjs report`);
    reports.push(r);
  }
  const runner = flag(args, "runner");
  const run = flag(args, "run", null);

  let history = { method: null, releases: [], skipped: [] };
  if (!args.includes("--reset")) {
    try {
      const old = JSON.parse(await readFile(FILE, "utf8"));
      if (!Array.isArray(old)) history = old;
    } catch (e) {
      if (e.code !== "ENOENT") throw e;
    }
  }
  const p = reports[0].params;
  history.method = {
    files: p.files,
    ignored: p.ignored,
    warmup: p.warmup,
    cycles: p.cycles,
    runner,
    machine: reports[0].machine,
  };

  const versions = [...new Set(reports.flatMap((r) => r.releases.map((x) => x.version)))];
  for (const tag of versions) {
    const version = tag.replace(/^v/, "");
    const rows = reports.flatMap((r) =>
      r.releases.filter((x) => x.version === tag).map((x) => ({ ...x, machine: r.machine })),
    );
    const ok = rows.filter((x) => x.cold?.new_ms?.length);
    history.releases = history.releases.filter((h) => h.version !== version);
    history.skipped = history.skipped.filter((h) => h.version !== version);
    if (!ok.length) {
      const why = rows.find((x) => x.skipped)?.skipped ?? rows.find((x) => x.error)?.error;
      history.skipped.push({ version, reason: (why ?? "no results").split("\n")[0] });
      continue;
    }
    const spare = ok.filter((x) => x.spare?.new_ms?.length);
    const failed = rows.filter((x) => x.error);
    history.releases.push({
      version,
      date: ok.find((x) => x.published)?.published ?? null,
      runner,
      run,
      jobs: ok.length,
      ...(failed.length ? { failed_jobs: failed.length } : {}),
      init_ms: stats(ok.map((x) => x.init_ms)).median,
      cold: mode(ok.map((x) => x.cold)),
      spare: spare.length ? mode(spare.map((x) => x.spare)) : null,
    });
  }
  history.releases.sort((a, b) => semver(a.version, b.version));
  history.skipped.sort((a, b) => semver(a.version, b.version));
  await writeFile(FILE, `${JSON.stringify(history, null, 2)}\n`);
  for (const h of history.releases.filter((h) => versions.includes(`v${h.version}`))) {
    console.log(
      `${h.version}: new ${h.cold.new.median} ms cold` +
        (h.spare ? `, ${h.spare.new.median} ms spare` : "") +
        ` (${h.jobs} jobs, ${h.cold.new.n} cycles)`,
    );
  }
  for (const s of history.skipped) console.log(`${s.version}: skipped, ${s.reason}`);
}

const [cmd, ...rest] = process.argv.slice(2);
if (cmd === "add") await add(rest);
else {
  console.error("usage: bench-history.mjs add <job.json>... --runner R [--run URL] [--reset]");
  process.exit(1);
}
