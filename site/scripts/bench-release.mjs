// Times released clove CLIs from the outside, the same way for every release:
// on one synthetic repo, `clove init` once, then cycles of `clove new <branch>`
// and `clove rm <clone>`, wall clock around each command. Cold (spare off), and
// with a spare for releases that have one (v0.1.25 on), refilled untimed
// between cycles. The bench workflow runs it on macOS runners; its output goes
// to bench-history.mjs.
//
//   node scripts/bench-release.mjs --tags "v0.1.0 v0.1.34" [--local NAME=PATH]
//     [--job 0] [--cycles 10] [--warmup 1] [--out bench-release.json]
//
// Releases run in an order shuffled by --job, so in a set of jobs no version
// is always first or last on its runner. Needs `gh` (downloads release assets),
// git and macOS (APFS disk images). Never run it on a machine you care about:
// it mounts and ejects disk images.
import { execFileSync, spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";

const FILES = 5000;
const IGNORED = 20000;
const TARGET = "aarch64-apple-darwin";

function flag(name, fallback) {
  const i = process.argv.indexOf(`--${name}`);
  return i < 0 ? fallback : process.argv[i + 1];
}
const flags = (name) =>
  process.argv.flatMap((a, i) => (a === `--${name}` ? [process.argv[i + 1]] : []));

const job = Number(flag("job", "0"));
const cycles = Number(flag("cycles", "10"));
const warmup = Number(flag("warmup", "1"));
const out = path.resolve(flag("out", "bench-release.json"));
const tags = (flag("tags", "") ?? "").split(/[\s,]+/).filter(Boolean);
const locals = flags("local").map((s) => {
  const [name, bin] = s.split("=");
  return { name, bin: path.resolve(bin) };
});
const work = fs.realpathSync(
  fs.mkdtempSync(path.join(process.env.RUNNER_TEMP ?? "/tmp", "clove-rel-")),
);

const ms = (t0) => Number(process.hrtime.bigint() - t0) / 1e6;
const sleep = (n) => Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, n);
const log = (s) => console.error(`[job ${job}] ${s}`);
const tail = (s, n = 1500) => (s.length > n ? `...${s.slice(-n)}` : s);

function sh(cmd, args, opts = {}) {
  return execFileSync(cmd, args, { encoding: "utf8", stdio: ["ignore", "pipe", "pipe"], ...opts });
}

/** Seeded shuffle (mulberry32), so a job's order can be reproduced. */
function shuffle(xs, seed) {
  let a = seed >>> 0;
  const rnd = () => {
    a = (a + 0x6d2b79f5) >>> 0;
    let t = a;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
  const r = [...xs];
  for (let i = r.length - 1; i > 0; i--) {
    const j = Math.floor(rnd() * (i + 1));
    [r[i], r[j]] = [r[j], r[i]];
  }
  return r;
}

function machine() {
  const q = (cmd, args) => {
    try {
      return sh(cmd, args).trim();
    } catch {
      return null;
    }
  };
  const mem = q("sysctl", ["-n", "hw.memsize"]);
  return [
    q("sysctl", ["-n", "hw.model"]),
    q("sysctl", ["-n", "machdep.cpu.brand_string"]),
    mem && `${Number(BigInt(mem) >> 30n)} GB`,
    q("sw_vers", ["-productVersion"]) && `macOS ${q("sw_vers", ["-productVersion"])}`,
  ]
    .filter(Boolean)
    .join(", ");
}

/* ------------------------------------------------------------- fixture */

// The same repo as crates/clove-core/examples/bench_new.rs: FILES tracked
// files, a lockfile whose warm step puts IGNORED files under node_modules, an
// always-run setup step and an ignored .env to copy.
function writeTree(dir, n, ext) {
  for (let i = 0; i < n; i++) {
    const d = path.join(dir, `d${String(i % 64).padStart(2, "0")}`);
    if (i < 64) fs.mkdirSync(d, { recursive: true });
    fs.writeFileSync(
      path.join(d, `f${String(i).padStart(6, "0")}.${ext}`),
      `// file ${i}\n${"x".repeat(i % 512)}\n`,
    );
  }
}

const GIT_ENV = {
  GIT_CONFIG_GLOBAL: "/dev/null",
  GIT_DISCOVERY_ACROSS_FILESYSTEM: "1",
  GIT_AUTHOR_NAME: "bench",
  GIT_AUTHOR_EMAIL: "bench@localhost",
  GIT_COMMITTER_NAME: "bench",
  GIT_COMMITTER_EMAIL: "bench@localhost",
};

function fixture() {
  const root = path.join(work, "fixture");
  const template = path.join(root, "node_modules-template");
  writeTree(template, IGNORED, "js");
  const config = `image_size = "4G"
[refresh]
auto = false
[[step]]
name = "deps"
warm = "cp -R ${template} node_modules"
setup = "rm -rf node_modules && cp -R ${template} node_modules"
watch = ["package-lock.json"]
[[step]]
name = "env"
setup = "echo ok > .bench-env"
`;
  const env = { ...process.env, ...GIT_ENV };
  const remote = path.join(root, "remote.git");
  const seed = path.join(root, "seed");
  sh("git", ["init", "-q", "--bare", "-b", "main", remote], { env });
  sh("git", ["clone", "-q", remote, seed], { env });
  fs.writeFileSync(path.join(seed, ".clove.toml"), config);
  fs.writeFileSync(path.join(seed, ".gitignore"), "node_modules/\n.env\n.bench-env\n");
  fs.writeFileSync(path.join(seed, "package-lock.json"), "{}\n");
  writeTree(path.join(seed, "src"), FILES, "ts");
  sh("sh", ["-c", "git add -A && git commit -qm init && git push -q origin main"], {
    cwd: seed,
    env,
  });
  return remote;
}

/* ------------------------------------------------------------ binaries */

function download(tag) {
  const meta = JSON.parse(sh("gh", ["release", "view", tag, "--json", "publishedAt,assets"]));
  const asset = meta.assets.find((a) => a.name === `clove-${tag}-${TARGET}.tar.gz`);
  if (!asset) return { skipped: `no ${TARGET} release asset` };
  const dir = path.join(work, "bin", tag);
  fs.mkdirSync(dir, { recursive: true });
  sh("gh", ["release", "download", tag, "-p", asset.name, "-D", dir]);
  sh("tar", ["xzf", path.join(dir, asset.name), "-C", dir]);
  const bin = sh("find", [dir, "-type", "f", "-name", "clove", "-perm", "-u+x"])
    .split("\n")
    .find(Boolean);
  if (!bin) return { skipped: `no clove binary in ${asset.name}` };
  return { bin, published: meta.publishedAt.slice(0, 10) };
}

/* --------------------------------------------------------------- bench */

function cloveEnv(dir) {
  const env = { ...process.env, ...GIT_ENV };
  // Shell integration and a person's settings stay out of it.
  for (const k of Object.keys(env)) if (k.startsWith("CLOVE_")) delete env[k];
  return {
    ...env,
    CLOVE_HOME: path.join(dir, "state"),
    CLOVE_CLONE_ROOT: path.join(dir, "clones"),
    CLOVE_CONFIG: path.join(dir, "config.toml"),
    // Each is read only by the releases that have it.
    CLOVE_NO_SERVICE: "1",
    CLOVE_NO_AUTO_REFRESH: "1",
    CLOVE_NO_UPDATE_CHECK: "1",
    CLOVE_NO_AGENT_HOOKS: "1",
    CLOVE_NO_AGENT_UPDATE: "1",
    NO_COLOR: "1",
  };
}

/** Ejects every image clove attached under `dir`, mounted or not. */
function eject(dir) {
  for (const line of sh("mount", []).split("\n")) {
    const m = line.match(/^(\S+) on (.+) \(/);
    if (m?.[2].startsWith(dir)) spawnSync("diskutil", ["unmount", "force", m[2]]);
  }
  for (const block of sh("hdiutil", ["info"]).split(/^=+$/m)) {
    const img = block.match(/^image-path\s*:\s*(.+)$/m)?.[1]?.trim();
    const dev = block.match(/^(\/dev\/disk\d+)\b/m)?.[1];
    if (img?.startsWith(dir) && dev) spawnSync("hdiutil", ["detach", "-force", dev]);
  }
}

function benchRelease(name, bin) {
  const dir = path.join(work, `r-${name}`);
  const app = path.join(dir, "app");
  const env = cloveEnv(dir);
  fs.mkdirSync(dir, { recursive: true });
  sh("git", ["clone", "-q", remote, app], { env });
  fs.writeFileSync(path.join(app, ".env"), "SECRET=1\n");

  const run = (args) => {
    const r = spawnSync(bin, args, {
      cwd: app,
      env,
      encoding: "utf8",
      stdio: ["ignore", "pipe", "pipe"],
      timeout: 600_000,
    });
    if (r.status !== 0)
      throw new Error(`clove ${args.join(" ")}: exit ${r.status}\n${tail(r.stderr + r.stdout)}`);
    return r.stdout;
  };
  const timed = (args) => {
    const t0 = process.hrtime.bigint();
    const stdout = run(args);
    return { ms: ms(t0), stdout };
  };
  // Background work a command leaves (spare fill, deferred removal) finishes
  // before the next timed command.
  const quiet = () => {
    for (let i = 0; i < 1200; i++) {
      if (spawnSync("pgrep", ["-f", bin]).status !== 0) return;
      sleep(100);
    }
    throw new Error("clove processes still running after 120 s");
  };
  const json = (s) => {
    try {
      return JSON.parse(s);
    } catch {
      try {
        return JSON.parse(s.trim().split("\n").at(-1));
      } catch {
        return null;
      }
    }
  };
  const spare = (on) => fs.writeFileSync(env.CLOVE_CONFIG, hasSpare ? `spare = ${on}\n` : "");
  const spareReady = () => {
    for (let i = 0; i < 120; i++) {
      quiet();
      const st = String(json(run(["spare", "--json"]))?.spare ?? "");
      if (st.startsWith("Ready")) return;
      if (st.startsWith("Unsupported") || st === "Off") throw new Error(`spare: ${st}`);
      sleep(500);
    }
    throw new Error("the spare never got ready");
  };

  const res = {
    version: name,
    cli_version: spawnSync(bin, ["--version"], { env, encoding: "utf8" }).stdout?.trim() ?? null,
  };
  const hasSpare = spawnSync(bin, ["spare", "--help"], { env, stdio: "ignore" }).status === 0;
  spare(false);
  const init = timed(["init", "--json"]);
  res.init_ms = init.ms;
  log(`${name}: init ${Math.round(init.ms)} ms`);

  let n = 0;
  const mode = (m) => {
    const r = { new_ms: [], rm_ms: [], steps: [], missed_spare: 0 };
    for (let i = 0; i < warmup + cycles; i++) {
      if (m === "spare") spareReady();
      quiet();
      const branch = `bench-${m}-${++n}`;
      const nw = timed(["new", branch, "--no-fetch", "--no-cd", "--json"]);
      const info = json(nw.stdout);
      quiet();
      const rm = timed(["rm", info?.name ?? branch, "--json"]);
      const steps = Object.fromEntries(
        (info?.timings ?? []).map((t) => [t.step, Math.round(t.ms * 10) / 10]),
      );
      const warm = i < warmup;
      log(
        `${name} ${m} ${i + 1}${warm ? " (warmup)" : ""}: new ${Math.round(nw.ms)} ms, rm ${Math.round(rm.ms)} ms`,
      );
      if (warm) continue;
      r.new_ms.push(Math.round(nw.ms * 10) / 10);
      r.rm_ms.push(Math.round(rm.ms * 10) / 10);
      r.steps.push(steps);
      if (m === "spare" && !("claim spare" in steps)) r.missed_spare++;
    }
    return r;
  };
  res.cold = mode("cold");
  if (hasSpare) {
    spare(true);
    res.spare = mode("spare");
  } else res.spare = null;
  return res;
}

/* ---------------------------------------------------------------- main */

const report = {
  bench: "clove-release",
  job,
  machine: machine(),
  runner: process.env.ImageOS ? `${process.env.ImageOS} ${process.env.ImageVersion ?? ""}`.trim() : null,
  params: { files: FILES, ignored: IGNORED, cycles, warmup },
  started: new Date().toISOString(),
  releases: [],
};
const save = () => fs.writeFileSync(out, `${JSON.stringify(report, null, 2)}\n`);

const targets = [];
for (const tag of tags) {
  try {
    const d = download(tag);
    if (d.skipped) report.releases.push({ version: tag, skipped: d.skipped });
    else targets.push({ name: tag, bin: d.bin, published: d.published });
  } catch (e) {
    report.releases.push({ version: tag, skipped: `download failed: ${e.message.split("\n")[0]}` });
  }
}
for (const l of locals) targets.push({ ...l, published: null });

log(`fixture: ${FILES} files, ${IGNORED} ignored, in ${work}`);
const remote = fixture();
const order = shuffle(targets, 0x9e3779b1 ^ (job * 2654435761));
log(`order: ${order.map((t) => t.name).join(" ")}`);
save();

for (const [i, t] of order.entries()) {
  const dir = path.join(work, `r-${t.name}`);
  const started = process.hrtime.bigint();
  let res;
  try {
    res = benchRelease(t.name, t.bin);
  } catch (e) {
    log(`${t.name}: failed: ${e.message}`);
    res = { version: t.name, error: e.message };
  }
  eject(dir);
  fs.rmSync(dir, { recursive: true, force: true });
  report.releases.push({ ...res, published: t.published, order: i, took_s: ms(started) / 1000 });
  save();
}
log(`done: ${out}`);
