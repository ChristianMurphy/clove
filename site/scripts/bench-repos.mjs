// Builds src/data/bench-repos.json, the real-repo table on /benchmarks/, from
// the JSON files the bench-repos workflow uploads (scripts/bench_repos.py).
//
//   gh run download <run id> -D runs/
//   node scripts/bench-repos.mjs [--clove "<label>"] runs/
//
// --clove names the clove build when the binary's own version is the
// Cargo.toml placeholder (a run from a branch, not a release).
// Takes files or directories. A repo and OS already in the data file is
// replaced; the others stay, so a run of one repo updates only its rows.
import { readdir, readFile, stat, writeFile } from "node:fs/promises";
import { join } from "node:path";

const FILE = new URL("../src/data/bench-repos.json", import.meta.url);

async function jsonFiles(path) {
  if (!(await stat(path)).isDirectory()) return [path];
  const out = [];
  for (const name of await readdir(path)) out.push(...(await jsonFiles(join(path, name))));
  return out.filter((p) => p.endsWith(".json"));
}

const os = (m) => (m.os === "darwin" ? "macos" : m.os);

function machine(m) {
  const mem = m.mem_gb ? `${m.mem_gb} GB` : null;
  return [m.runner, m.cpu, `${m.cpus} vCPU`, mem].filter(Boolean).join(", ");
}

/** The setup as one line: the command for a single step, else the steps by tool. */
function setup(r) {
  if (r.setup) return r.setup;
  const steps = r.steps ?? [];
  if (steps.length === 1) return steps[0].warm;
  const count = new Map();
  for (const s of steps) {
    const k = s.tool ?? s.name;
    count.set(k, (count.get(k) ?? 0) + 1);
  }
  const tools = [...count].map(([k, n]) => (n > 1 ? `${k} ×${n}` : k));
  return `${steps.length} steps: ${tools.join(", ")}`;
}

function row(r) {
  const b = r.baseline.median;
  const cold = r.clove.cold.median;
  const spare = r.clove.spare?.median;
  return {
    repo: r.repo,
    url: r.url,
    commit: r.commit,
    os: os(r.machine),
    runner: r.machine.runner || null,
    machine: machine(r.machine),
    clove_version: label ?? r.clove_version.replace(/^clove /, ""),
    clove_commit: r.clove_commit ? r.clove_commit.slice(0, 7) : null,
    iterations: r.iterations,
    tracked_files: r.tracked_files,
    setup: setup(r),
    after_new: r.after_new ?? null,
    worktree_s: b.total_s,
    worktree_bytes: b.disk_bytes,
    clove_s: cold.total_s,
    spare_s: spare?.total_s ?? null,
    clove_bytes: cold.disk_bytes,
    init_s: r.init.total_s,
  };
}

const args = process.argv.slice(2);
const at = args.indexOf("--clove");
const label = at >= 0 ? args.splice(at, 2)[1] : null;
const paths = args;
if (!paths.length) {
  console.error("usage: bench-repos.mjs <bench_repos.py json files or dirs>...");
  process.exit(1);
}
let rows = [];
try {
  rows = JSON.parse(await readFile(FILE, "utf8"));
} catch (e) {
  if (e.code !== "ENOENT") throw e;
}
for (const p of paths) {
  for (const f of await jsonFiles(p)) {
    const r = JSON.parse(await readFile(f, "utf8"));
    if (!r.repo || !r.baseline || !r.clove) {
      console.error(`skipping ${f}: not a bench_repos.py result`);
      continue;
    }
    const next = row(r);
    rows = rows.filter((x) => !(x.repo === next.repo && x.os === next.os));
    rows.push(next);
    console.log(`${next.repo} (${next.os}) from ${f}`);
  }
}
rows.sort((a, b) => a.os.localeCompare(b.os) || a.repo.localeCompare(b.repo));
await writeFile(FILE, `${JSON.stringify(rows, null, 2)}\n`);
