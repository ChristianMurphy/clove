#!/usr/bin/env python3
"""Times `git worktree add` + setup against `clove new` on public repos.

  scripts/bench_repos.py run <repo> [--iterations N] [--out DIR]   # 0: init (+ cargo diagnosis) only
  scripts/bench_repos.py matrix <repos|all> <oses>
  scripts/bench_repos.py table results/*.json

Mounts disk images (macOS) or a btrfs pool (Linux): run it in CI, not on a
laptop. See docs/benchmarks.md.
"""

import json
import os
import platform
import shutil
import statistics
import subprocess
import sys
import time
import tomllib
from pathlib import Path

# Each repo gets the steps `clove init` detects, minus `drop`, with `override`
# applied, plus `add`: what its docs say to run before working. The baseline
# runs the same steps' commands in a fresh worktree.
REPOS = {
    "next.js": {
        "url": "https://github.com/vercel/next.js",
        "commit": "7225f6786c09b75a375b15c3d26fb9afc970e86e",
        # Local installs fetch the prebuilt SWC binary that `pnpm build` uses; CI skips it.
        "env": {"NEXT_SKIP_NATIVE_POSTINSTALL": "0"},
        "drop": {
            "cargo": "Turbopack's Rust workspace: contributors use the prebuilt SWC binary",
            "cargo-rspack": "same, for rspack",
            "cargo-scripts-send-trace-to-jaeger": "a tracing helper, not part of the setup",
        },
        "add": [{
            "name": "build",
            "warm": "pnpm build",
            "setup": "pnpm build",
            "watch": ["packages/", "turbo.json", "pnpm-lock.yaml"],
            "tool": "pnpm",
        }],
    },
    "cal.com": {
        "url": "https://github.com/calcom/cal.com",
        "commit": "ae027bb70e694e2d2c44569f398d6cbcee0389b1",
        "drop": {
            "bun-packages-embeds-embed-core": "a member of the yarn workspace with a stray bun.lock;"
            " bun install there reruns the root postinstall, which fails",
        },
        # Once, in the main checkout, as its README says; clove copies .env into clones.
        "prepare": "cp .env.example .env"
                   " && sed -i.bak \"s|^NEXTAUTH_SECRET=.*|NEXTAUTH_SECRET=$(openssl rand -hex 32)|\" .env"
                   " && sed -i.bak \"s|^CALENDSO_ENCRYPTION_KEY=.*|CALENDSO_ENCRYPTION_KEY=$(openssl rand -hex 16)|\" .env"
                   " && rm .env.bak",
    },
    "airflow": {
        "url": "https://github.com/apache/airflow",
        "commit": "d900cf21c2ca8bbba5da9b061d3fb12475d6f115",
        # The runner's newest Python (3.15 on macOS) is outside airflow's range.
        "env": {"UV_PYTHON": "3.12"},
        "add": [{
            "name": "ui-assets",
            "warm": "python3 scripts/ci/prek/compile_ui_assets.py",
            "setup": "python3 scripts/ci/prek/compile_ui_assets.py",
            "watch": ["airflow-core/src/airflow/ui/", "airflow-core/src/airflow/api_fastapi/auth/managers/simple/ui/"],
            "tool": "pnpm",
        }],
    },
    "prefect": {
        "url": "https://github.com/PrefectHQ/prefect",
        "commit": "53237ab29d52cc1c9faa2b41c51fc7163ecdf61d",
        "env": {"UV_PYTHON": "3.12"},
    },
    "zed": {
        "url": "https://github.com/zed-industries/zed",
        "commit": "fff0e178b4936f6753de84bff4213ad768ba6f22",
        # Detected: `cargo build --workspace --all-targets`. Its docs build with
        # `cargo run`, i.e. the default member, crates/zed.
        "override": {"cargo": {"warm": "cargo build"}},
        "drop": {"pnpm-script-danger": "Danger, run in CI only; pnpm stops on its unapproved build scripts"},
        # The registry is the cache; the build is what a worktree pays for.
        "no_warmup": ["cargo"],
        "warm_cache": "cargo fetch",
        # Builds have no setup in clones: the developer runs it.
        "after_new": "cargo build",
        "diagnose_cargo": True,
        "max_iterations": 2,
    },
}

OSES = {"macos": "macos-26", "linux": "ubuntu-24.04"}


def log(msg):
    print(f"[bench] {msg}", file=sys.stderr, flush=True)


def sh(cmd, cwd=None, env=None, capture=False):
    log(f"$ {cmd}" + (f"  (in {cwd})" if cwd else ""))
    r = subprocess.run(
        cmd,
        shell=True,
        cwd=cwd,
        env=env,
        text=True,
        stdout=subprocess.PIPE if capture else None,
    )
    if r.returncode != 0:
        if capture:
            print(r.stdout, file=sys.stderr)
        raise SystemExit(f"failed ({r.returncode}): {cmd}")
    return r.stdout if capture else None


def timed(cmd, cwd=None, capture=False):
    t = time.monotonic()
    out = sh(cmd, cwd=cwd, capture=capture)
    return time.monotonic() - t, out


def free_bytes(paths):
    os.sync()
    seen, total = set(), 0
    for p in paths:
        st = os.statvfs(p)
        dev = os.stat(p).st_dev
        if dev not in seen:
            seen.add(dev)
            total += st.f_bavail * st.f_frsize
    return total


def du_bytes(path):
    out = subprocess.run(["du", "-sk", str(path)], text=True, capture_output=True).stdout
    return int(out.split()[0]) * 1024 if out else None


def git_status_s(path):
    t = time.monotonic()
    subprocess.run(["git", "status", "--porcelain"], cwd=path, stdout=subprocess.DEVNULL, check=True)
    return time.monotonic() - t


def machine():
    m = {"os": platform.system().lower(), "arch": platform.machine(), "runner": os.environ.get("BENCH_RUNNER", "")}
    m["cpus"] = os.cpu_count()
    if m["os"] == "darwin":
        q = lambda k: subprocess.run(["sysctl", "-n", k], text=True, capture_output=True).stdout.strip()
        m["cpu"] = q("machdep.cpu.brand_string")
        m["mem_gb"] = round(int(q("hw.memsize") or 0) / 2**30)
        m["os_version"] = subprocess.run(["sw_vers", "-productVersion"], text=True, capture_output=True).stdout.strip()
    else:
        m["os_version"] = platform.release()
        with open("/proc/cpuinfo") as f:
            m["cpu"] = next((l.split(":", 1)[1].strip() for l in f if l.startswith("model name")), None)
        with open("/proc/meminfo") as f:
            m["mem_gb"] = round(int(f.readline().split()[1]) / 2**20)
    return m


def median(xs):
    xs = [x for x in xs if x is not None]
    return statistics.median(xs) if xs else None


def toml_value(v):
    if isinstance(v, bool):
        return "true" if v else "false"
    if isinstance(v, list):
        return "[" + ", ".join(toml_value(x) for x in v) + "]"
    if isinstance(v, dict):
        return "{ " + ", ".join(f"{json.dumps(k)} = {toml_value(x)}" for k, x in v.items()) + " }"
    return json.dumps(v)


def write_config(cfg_dir, name, steps, spare):
    (cfg_dir / "repos").mkdir(parents=True, exist_ok=True)
    (cfg_dir / "config.toml").write_text(
        f'fetch = false\nspare = {"true" if spare else "false"}\n'
        '[refresh]\nauto = false\n[trash]\nkeep = "0"\n[agents]\nauto_update = false\n'
    )
    if steps is not None:
        (cfg_dir / "repos" / f"{name}.toml").write_text("".join(
            "[[step]]\n" + "".join(f"{k} = {toml_value(v)}\n" for k, v in st.items()) for st in steps
        ))


def plan_steps(spec, detected):
    steps = []
    for st in detected:
        if st["name"] in spec.get("drop", {}):
            continue
        steps.append({**st, **spec.get("override", {}).get(st["name"], {})})
    return steps + spec.get("add", [])


LOCAL_FILES = (".env", ".envrc.local", ".dev.vars")


def local_files(repo):
    """Ignored env files in the main checkout: what clove copies, and what a user copies by hand."""
    out = sh("git ls-files -o -i --exclude-standard", cwd=repo, capture=True).split("\n")
    return [f for f in out if f and (Path(f).name in LOCAL_FILES or Path(f).name.startswith(".env."))]


def diagnose_cargo(repo, clone, log_path):
    """Why cargo rebuilds in a clone: the first dirty reasons, and other worktrees' paths in target/."""
    others = [l.split(" ", 1)[1] for l in sh("git worktree list --porcelain", cwd=repo, capture=True).splitlines()
              if l.startswith("worktree ") and Path(l.split(" ", 1)[1]) != Path(clone)]
    found = {}
    for o in others:
        out = subprocess.run(["grep", "-rlI", "--", o, "target/debug/build", "target/debug/deps", "target/debug/.fingerprint"],
                             cwd=clone, text=True, capture_output=True).stdout.split()
        found[o] = {"files": len(out), "examples": out[:10]}
    log(f"target/ files naming other worktrees: {json.dumps(found, indent=1)}")
    log_path.parent.mkdir(parents=True, exist_ok=True)
    with open(log_path, "w") as f:
        subprocess.run("cargo build -v", shell=True, cwd=clone, stdout=f, stderr=subprocess.STDOUT,
                       env={**os.environ, "CARGO_LOG": "cargo::core::compiler::fingerprint=info", "NO_COLOR": "1",
                            "CARGO_TERM_COLOR": "never"})
    dirty = subprocess.run(["grep", "-i", "-m", "40", "dirty", str(log_path)], text=True, capture_output=True).stdout
    log(f"first dirty reasons:\n{dirty}")
    return {"other_worktree_paths_in_target": found, "dirty": dirty}


def run(name, iterations, out_dir):
    spec = REPOS[name]
    iterations = min(iterations, spec.get("max_iterations", iterations))
    work = Path(os.environ.get("BENCH_DIR", "/tmp/clove-bench")).resolve() / name
    if work.exists():
        shutil.rmtree(work)
    work.mkdir(parents=True)
    repo = work / name
    clove_home = Path(os.environ.setdefault("CLOVE_HOME", str(Path.home() / ".clove")))
    clove_home.mkdir(parents=True, exist_ok=True)
    cfg = Path(os.environ.setdefault("CLOVE_CONFIG", str(work / "config" / "config.toml"))).parent
    os.environ.update(spec.get("env", {}))
    os.environ.update(CLOVE_NO_SERVICE="1", CLOVE_NO_UPDATE_CHECK="1", CLOVE_NO_AGENT_HOOKS="1")
    disks = [str(work), str(clove_home)]
    macos = sys.platform == "darwin"

    sh(f"git init -q -b main {repo}")
    sh(f"git remote add origin {spec['url']}", cwd=repo)
    clone_s, _ = timed(f"git fetch -q --depth 1 origin {spec['commit']}", cwd=repo)
    sh("git checkout -q FETCH_HEAD -B main && git update-ref refs/remotes/origin/main HEAD"
       " && git symbolic-ref refs/remotes/origin/HEAD refs/remotes/origin/main", cwd=repo)
    files = int(sh("git ls-files | wc -l", cwd=repo, capture=True))
    if "prepare" in spec:
        sh(spec["prepare"], cwd=repo)

    write_config(cfg, name, None, spare=False)
    (cfg / "repos" / f"{name}.toml").unlink(missing_ok=True)
    detected = tomllib.loads(sh("clove config", cwd=repo, capture=True)).get("step", [])
    steps = plan_steps(spec, detected)
    copies = local_files(repo)
    log("detected: " + ", ".join(st["name"] for st in detected))
    log("steps: " + json.dumps(steps, indent=1))
    log(f"local files: {copies}")

    def setup_worktree(wt, skip=()):
        for f in copies:
            (wt / f).parent.mkdir(parents=True, exist_ok=True)
            shutil.copy2(repo / f, wt / f)
        times = {}
        for st in steps:
            cmd = st.get("warm") or st.get("setup")
            if cmd and st["name"] not in skip:
                times[st["name"]] = timed(cmd, cwd=wt)[0]
        return times

    # Untimed: fills the package managers' caches so the baseline doesn't time the network.
    warm = work / "warm"
    sh(f"git worktree add -q --detach {warm} origin/main", cwd=repo)
    setup_worktree(warm, skip=spec.get("no_warmup", ()))
    if "warm_cache" in spec:
        sh(spec["warm_cache"], cwd=warm)
    sh(f"git worktree remove --force {warm}", cwd=repo)

    baseline = []
    for i in range(iterations):
        wt = work / f"wt-{i}"
        before = free_bytes(disks)
        t = time.monotonic()
        sh(f"git worktree add -q -b base-{i} {wt} origin/main", cwd=repo)
        add_s = time.monotonic() - t
        step_s = setup_worktree(wt)
        total_s = time.monotonic() - t
        disk = before - free_bytes(disks)
        status_s = git_status_s(wt)
        baseline.append({"add_s": add_s, "setup_s": sum(step_s.values()), "total_s": total_s,
                         "disk_bytes": disk, "du_bytes": du_bytes(wt), "status_s": status_s, "steps": step_s})
        log(f"baseline {i}: {baseline[-1]}")
        sh(f"git worktree remove --force {wt} && git branch -q -D base-{i}", cwd=repo)

    clove_version = sh("clove --version", capture=True).strip()
    write_config(cfg, name, steps, spare=False)
    before = free_bytes(disks)
    init_s, init_out = timed("clove init -y --json", cwd=repo, capture=True)
    init = {"total_s": init_s, "disk_bytes": before - free_bytes(disks), "timings": json.loads(init_out).get("timings")}
    log(f"init: {init_s:.1f}s")

    modes = {"cold": []}
    if macos:
        modes["spare"] = []
    for mode, rows in modes.items():
        write_config(cfg, name, steps, spare=mode == "spare")
        for i in range(iterations):
            if mode == "spare":
                for _ in range(600):
                    if "Ready" in sh("clove spare --json", cwd=repo, capture=True):
                        break
                    time.sleep(1)
                else:
                    raise SystemExit("spare never became ready")
            branch = f"{mode}-{i}"
            before = free_bytes(disks)
            new_s, out = timed(f"clove new {branch} --json --no-fetch", cwd=repo, capture=True)
            info = json.loads(out)
            row = {"new_s": new_s, "clove_total_ms": info.get("total_ms"), "timings": info.get("timings"),
                   "failed_steps": info.get("failed_steps")}
            row["after_new_s"] = timed(spec["after_new"], cwd=info["path"])[0] if "after_new" in spec else 0.0
            row["total_s"] = new_s + row["after_new_s"]
            row["disk_bytes"] = before - free_bytes(disks)
            row["status_s"] = git_status_s(info["path"])
            ls = json.loads(sh("clove ls --json", cwd=repo, capture=True))
            mine = [c for c in (ls if isinstance(ls, list) else ls.get("clones", [])) if c.get("name") == branch]
            row["own_bytes"] = mine[0].get("own_bytes") if mine else None
            row["rm_s"] = timed(f"clove rm {branch} --purge --force --json", cwd=repo, capture=True)[0]
            rows.append(row)
            log(f"{mode} {i}: { {k: v for k, v in row.items() if k != 'timings'} }")

    diagnosis = None
    if spec.get("diagnose_cargo"):
        info = json.loads(sh("clove new diag --json --no-fetch", cwd=repo, capture=True))
        diagnosis = diagnose_cargo(repo, info["path"], out_dir / f"{name}-cargo-{sys.platform}.log")
        sh("clove rm diag --purge --force --json", cwd=repo, capture=True)

    d = subprocess.run("clove deinit --json", shell=True, cwd=repo, text=True, capture_output=True)
    if d.returncode != 0:
        log(f"clove deinit failed: {d.stdout.strip()} {d.stderr.strip()}")

    if not iterations:
        out_dir.mkdir(parents=True, exist_ok=True)
        (out_dir / f"{name}-diagnosis-{sys.platform}.json").write_text(json.dumps(diagnosis, indent=2))
        return

    pick = lambda rows, k: median([r[k] for r in rows])
    result = {
        "repo": name,
        "url": spec["url"],
        "commit": spec["commit"],
        "detected": [st["name"] for st in detected],
        "dropped": spec.get("drop"),
        "steps": steps,
        "local_files": copies,
        "env": spec.get("env"),
        "after_new": spec.get("after_new"),
        "tracked_files": files,
        "iterations": iterations,
        "clove_version": clove_version,
        "clove_commit": os.environ.get("GITHUB_SHA"),
        "machine": machine(),
        "fetch_s": clone_s,
        "baseline": {"median": {k: pick(baseline, k) for k in baseline[0] if k != "steps"},
                     "step_median": {n: pick([r["steps"] for r in baseline], n) for n in baseline[0]["steps"]},
                     "runs": baseline},
        "cargo_diagnosis": diagnosis,
        "init": init,
        "clove": {
            m: {"median": {k: pick(rows, k) for k in ("new_s", "after_new_s", "total_s", "disk_bytes", "own_bytes", "status_s", "rm_s")},
                "runs": rows}
            for m, rows in modes.items()
        },
    }
    out_dir.mkdir(parents=True, exist_ok=True)
    out = out_dir / f"{name}-{result['machine']['os']}.json"
    out.write_text(json.dumps(result, indent=2))
    log(f"wrote {out}")


def human_s(s):
    if s is None:
        return "-"
    if s < 1:
        return f"{s * 1000:.0f} ms"
    if s < 120:
        return f"{s:.1f} s"
    return f"{s / 60:.1f} min"


def human_b(b):
    if b is None:
        return "-"
    b = max(b, 0)
    for unit, n in (("GB", 2**30), ("MB", 2**20), ("KB", 2**10)):
        if b >= n:
            return f"{b / n:.1f} {unit}" if b < 10 * n else f"{b / n:.0f} {unit}"
    return f"{b} B"


def table(paths):
    rows = [json.loads(Path(p).read_text()) for p in paths]
    print("| repo | os | `git worktree add` + setup | disk | `clove new` | spare | disk (own) | init |")
    print("|---|---|---|---|---|---|---|---|")
    for r in sorted(rows, key=lambda r: (r["machine"]["os"], r["repo"])):
        b, c = r["baseline"]["median"], r["clove"]
        cold, spare = c["cold"]["median"], c.get("spare", {}).get("median", {})
        print(f"| {r['repo']} | {r['machine']['os']} | {human_s(b['total_s'])} | {human_b(b['disk_bytes'])}"
              f" | {human_s(cold['total_s'])} | {human_s(spare.get('total_s'))}"
              f" | {human_b(cold['disk_bytes'])} ({human_b(cold['own_bytes'])}) | {human_s(r['init']['total_s'])} |")


def matrix(repos, oses):
    names = list(REPOS) if repos in ("", "all") else [r.strip() for r in repos.split(",")]
    for n in names:
        if n not in REPOS:
            raise SystemExit(f"unknown repo {n}; known: {', '.join(REPOS)}")
    include = [{"repo": n, "os": o, "runner": OSES[o]} for o in oses.split(",") for n in names]
    print(json.dumps({"include": include}))


def main(argv):
    if len(argv) >= 2 and argv[0] == "run":
        it = int(argv[argv.index("--iterations") + 1]) if "--iterations" in argv else 5
        out = Path(argv[argv.index("--out") + 1]) if "--out" in argv else Path("bench-results")
        return run(argv[1], it, out)
    if len(argv) == 3 and argv[0] == "matrix":
        return matrix(argv[1], argv[2])
    if len(argv) >= 2 and argv[0] == "table":
        return table(argv[1:])
    raise SystemExit(__doc__)


if __name__ == "__main__":
    main(sys.argv[1:])
