// Adds one bench_new run (its --json output) to src/data/bench-history.json,
// the per-release history the /benchmarks/ page charts. The bench workflow
// runs it on every release tag.
//
//   node scripts/bench-history.mjs add bench-new.json --version 0.1.35 \
//     --date 2026-11-30 --runner macos-15 [--run <actions run url>] [--source ci|local]
//
// A version already in the file is replaced, so re-running a release is safe.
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

async function add(args) {
  const [path] = args;
  if (!path) throw new Error("usage: bench-history.mjs add <bench-new.json> --version V ...");
  const report = JSON.parse(await readFile(path, "utf8"));
  if (report.bench !== "clove-new") throw new Error(`${path}: not a bench_new report`);
  const version = flag(args, "version").replace(/^v/, "");
  const entry = {
    version,
    commit: report.clove_commit ?? null,
    date: flag(args, "date"),
    runner: flag(args, "runner"),
    source: flag(args, "source", "ci"),
    run: flag(args, "run", null),
    machine: report.machine,
    params: report.params,
    init_ms: round(report.init_ms),
  };
  for (const m of report.modes) {
    entry[m.mode] = Object.fromEntries(m.steps.map((s) => [s.step, round(s.median_ms)]));
  }
  if (!entry.cold?.["new total"] || !entry.spare?.["new total"]) {
    throw new Error(`${path}: needs both cold and spare runs with a "new total" step`);
  }

  let history = [];
  try {
    history = JSON.parse(await readFile(FILE, "utf8"));
  } catch (e) {
    if (e.code !== "ENOENT") throw e;
  }
  history = history.filter((h) => h.version !== version);
  history.push(entry);
  history.sort((a, b) => semver(a.version, b.version));
  await writeFile(FILE, `${JSON.stringify(history, null, 2)}\n`);
  console.log(
    `${version}: new ${entry.cold["new total"]} ms cold, ${entry.spare["new total"]} ms spare; ${history.length} entries`,
  );
}

const [cmd, ...rest] = process.argv.slice(2);
if (cmd === "add") await add(rest);
else {
  console.error("usage: bench-history.mjs add <bench-new.json> --version V --date D --runner R");
  process.exit(1);
}
