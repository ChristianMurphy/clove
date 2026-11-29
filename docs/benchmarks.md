# Benchmarks

[← README](../README.md)

The charts and the real-repo numbers are on [clove.fast/benchmarks](https://clove.fast/benchmarks/). Two benchmarks:

- [Real repositories](#real-repositories): `git worktree add` plus each project's own setup, against `clove new`, on public repos at pinned commits. This is where the numbers to quote come from.
- [Synthetic repo](#synthetic-repo): `bench_new` times `clove new` + `clove rm` step by step on a generated repo. Use it to catch regressions in the clone path.

## Real repositories

`scripts/bench_repos.py` runs one repo at a time. It mounts disk images or a btrfs pool, so run it through the `bench-repos` workflow (Actions, run by hand), not on your machine. The workflow takes a repo filter (`next.js,zed` or `all`), the OSes and the number of runs, and uploads one JSON file per repo and OS. `scripts/bench_repos.py table *.json` prints the table below.

Each repo is set up the way a user would set clove up for it: the steps `clove init` detects, plus the codegen and build steps its contributing guide runs before you can work, as golden steps with `watch` on their inputs. Detected steps that don't belong to a contributor's setup, or that fail, are dropped, and the list under [repos](#repos) says which. The baseline runs the same steps' commands in a fresh worktree.

For each repo the script:

1. fetches the pinned commit (`--depth 1`), makes it `origin/main`, and runs the one-time prep its guide asks for in the main checkout (cal.com: `.env` with generated secrets);
2. reads the detected steps from `clove config`, drops and adds as below, and writes the result to the repo's personal config (`~/.config/clove/repos/<repo>.toml`). Detected behaviour that comes with a step's `tool` stays: uv's venv move, pnpm's shared store. clove copies the ignored `.env` files into the image and clones as usual;
3. warms the package managers' caches, untimed: one worktree with every step but the Rust build, then removes it. The baseline then installs from a warm pnpm store, yarn and npm caches, uv cache and cargo registry, so it doesn't time the network;
4. **baseline**, N times: `git worktree add -b <branch>`, copy the main checkout's ignored `.env` files, then every step's `warm` command in order, timed together. New disk is the drop in free space on the volume, measured after `sync`;
5. `clove init`, once, timed;
6. **clove**, N times each: `clove new <branch>` with the spare off (cold), then on macOS with a spare mounted ahead of time (spare). Timed from outside, so CLI start-up counts. Setup steps whose `watch` paths didn't change are skipped, as for any branch cut from the golden commit. For zed, the same `cargo build` follows in the clone, timed with it, since cargo steps have no setup;
7. the first `git status` in every worktree and clone.

Settings: `fetch = false`, no background service, no auto refresh.

### Repos

| repo | commit | tracked files |
|---|---|---|
| [vercel/next.js](https://github.com/vercel/next.js) | `7225f67` | 35,534 |
| [calcom/cal.com](https://github.com/calcom/cal.com) | `ae027bb` | 7,712 |
| [apache/airflow](https://github.com/apache/airflow) | `d900cf2` | 15,795 |
| [PrefectHQ/prefect](https://github.com/PrefectHQ/prefect) | `53237ab` | 5,561 |
| [zed-industries/zed](https://github.com/zed-industries/zed) | `fff0e17` | 4,425 |

What each side runs. "Detected" is what `clove init` found at that commit; the baseline runs the same list.

- **next.js.** Detected: `pnpm install` at the root and in four nested projects (`.github`, `rspack`, `rspack/crates/binding`, `turbopack/benchmark-apps`), and three `cargo build --workspace --all-targets` (the root, `rspack`, `scripts/send-trace-to-jaeger`). Dropped: the three cargo builds. Its guide has contributors use the prebuilt SWC binary and build Rust only for Rust changes, and the Turbopack workspace takes hours on a runner. Added: `pnpm build` (its guide's build of every package), watching `packages/`, `turbo.json` and `pnpm-lock.yaml`. `NEXT_SKIP_NATIVE_POSTINSTALL=0` lets the install fetch the SWC binary as it does on a laptop; `CI=true` on the runner would skip it.
- **cal.com.** Detected: `yarn install --immutable` (its postinstall runs `prisma generate` and builds the app-store CLI and platform types) and `bun install` in `packages/embeds/embed-core`. Dropped: the bun install, which fails (see [what detection got wrong](#what-detection-got-wrong)). Added: nothing. Prep: `.env` from `.env.example` with `NEXTAUTH_SECRET` and `CALENDSO_ENCRYPTION_KEY` generated, as the README says; clove copies it into clones, the baseline copies it by hand. `yarn dx` needs Docker and a database, so it's out.
- **airflow.** Detected: `uv sync` at the root, in `dev/breeze` and `providers-summary-docs`; `pnpm install` in four nested projects; `npm ci` in `ts-sdk/docs`; `go mod download` in two Go modules; Gradle dependencies for `java-sdk`. Added: the UI assets (`scripts/ci/prek/compile_ui_assets.py`: `pnpm install` + `pnpm build` of the main UI and the simple auth manager UI), watching both UI folders. clove's detection looks three levels down and misses them. System packages from its guide are installed first (unixODBC, pkgconf, MySQL client, graphviz, librdkafka; Kerberos and the like on Linux), and Python is pinned to 3.12 with `UV_PYTHON`: the macOS runner's newest, 3.15, is outside airflow's range.
- **prefect.** Detected: `uv sync` and `npm ci` in `ui` and `ui-v2`. Added: nothing. Building the UI is optional in its guide. Meant as the small case, which the UI installs changed. Python 3.12 as for airflow.
- **zed.** Detected: `pnpm install` in `script/danger`, `uv sync` in `script/update_top_ranking_issues`, and `cargo build --workspace --all-targets`. Dropped: the Danger install, a CI-only tool that fails. Changed: the cargo step builds the default member (`cargo build`, which is what its guide's `cargo run` builds); every test and example target doesn't fit twice in a runner's time and disk. zed's `script/linux` installs its system packages on Linux.

### Results

Medians of 5 runs (zed: 2). clove is built from `6d87a9c`, v0.1.34 plus four commits; the binary reports 0.1.22, the version placeholder in `Cargo.toml`. "Disk" is new disk per worktree or clone, as the drop in free space.

macOS: GitHub's `macos-26` arm64 runner (Apple M1, virtualized, 3 vCPU, 7 GB, macOS 26.7.2), APFS disk images.

| repo | worktree + setup | disk | `clove new` | with spare | disk |
|---|---|---|---|---|---|
| next.js | 38 s | 711 MB | 1.0 s | 436 ms | 13 MB |
| cal.com | 2.6 min | 5.1 GB | 2.0 s | 388 ms | 7.8 MB |
| airflow | 3.0 min | 647 MB | 847 ms | 398 ms | 13 MB |
| prefect | 28 s | 1.4 GB | 731 ms | 306 ms | 12 MB |
| zed | 19.6 min | 20 GB | 7.4 min | 4.4 min | 9.9 GB |

Linux: GitHub's `ubuntu-24.04` x86_64 runner (4 vCPU, 16 GB, an AMD EPYC or Intel Xeon depending on the job), the btrfs pool in a loop-mounted image on ext4.

| repo | worktree + setup | disk | `clove new` | disk |
|---|---|---|---|---|
| next.js | 11 s | 932 MB | 239 ms | 13 MB |
| cal.com | 59 s | 5.1 GB | 64 ms | 5.2 MB |
| airflow | 86 s | 629 MB | 162 ms | 16 MB |
| prefect | 31 s | 1.5 GB | 321 ms | 11 MB |
| zed | 9.7 min | 22 GB | 32 s | 1.6 GB |

For zed, the `clove new` column includes the `cargo build` that follows it (see [below](#zed-and-cargo)).

Where the baseline's time goes, macOS medians per step:

- next.js: root `pnpm install` 18 s, the nested installs 10 s, `pnpm build` 3.7 s.
- cal.com: `yarn install` 151 s.
- airflow: UI assets 74 s, Gradle 39 s, root `uv sync` 29 s, nested `uv sync` 15 s, the JS installs 19 s.
- prefect: `npm ci` in `ui` 8 s and `ui-v2` 14 s, `uv sync` 4 s.

`clove init`, once per repo:

| repo | macOS | Linux |
|---|---|---|
| next.js | 2.4 min | 32 s |
| cal.com | 3.5 min | 63 s |
| airflow | 4.5 min | 2.2 min |
| prefect | 52 s | 38 s |
| zed | 21 min | 10.1 min |

The first `git status` was as fast or faster in a clone than in a fresh worktree. On macOS: airflow 2.3 s in a worktree against 0.25 s in a clone, cal.com 0.77 s against 0.15 s, next.js 0.72 s against 0.6 s.

### What the numbers say

- **The gain follows what the setup writes.** cal.com's yarn install writes 5.1 GB of real files: 1 to 2.6 minutes per worktree, against 64 ms on Linux and 0.4 to 2 s on macOS per clone. prefect's two `npm ci` copy 1.4 GB. airflow builds two UIs and resolves Gradle dependencies: 3 minutes on macOS.
- **pnpm, uv and turbo already share work between worktrees.** pnpm and uv clone or hardlink from their caches, so next.js costs 711 MB and 38 s on macOS, 11 s on Linux. turbo keeps one cache for all worktrees of a repo, so after the first build, `pnpm build` in a new worktree restores its outputs (3.7 s) instead of building.
- **`clove new` skips every step**, since no lockfile or watched path changed between the golden commit and the new branch. What's left is the mount (macOS), the checkout, copying `.env` and moving uv venvs (0.1 to 0.3 s).
- **The small case is a project with only cheap installs.** prefect stopped being one once the detected UI installs ran: 28 s. Its `uv sync` alone takes 1.7 to 4 s, against 0.3 to 0.7 s for a clone.
- **On macOS, most of a cold `clove new` is the mount** (0.4 to 1.5 s). The spare takes it out: 0.3 to 0.45 s for every repo. Linux has no mount per clone: 60 to 320 ms.
- **`clove init` costs more than a baseline worktree.** It installs into a new volume, where pnpm and uv can't clone or hardlink from their caches and copy instead, and creating, indexing and unmounting the image adds 10 to 20 s on macOS.

### Zed and cargo

The golden image's `target/` comes along in a clone, but cargo still rebuilds some crates there, so zed's clove side is `clove new` followed by `cargo build`, timed together. `CARGO_LOG=cargo::core::compiler::fingerprint=info` on a fresh clone gives the reasons (the workflow's `--iterations 0` runs just that). The result: on Linux a clone is 32 s and 1.6 GB from a build, against 9.7 min and 22 GB for a worktree; on macOS 4.4 to 7.4 min and about 10 GB, against 19.6 min and 20 GB.

- **On both systems, `cli` and `zed` rebuild.** Their build scripts watch `.git/logs/HEAD`, and in a clone, as in any git worktree, `.git` is a file pointing at the main repository. Compiling and linking `zed` is most of the 27 to 36 s on Linux.
- **On macOS, about 130 crates rebuild.** `release_channel` includes `crates/zed/RELEASE_CHANNEL` through a path that leaves its crate, and cargo records such paths as absolute. About 1,500 files in the clone's `target/` name the golden worktree, `~/.clove/repos/<id>/mnt/golden/zed`. macOS unmounts the golden image after `clove init`, so cargo finds the file missing and rebuilds `release_channel` and everything above it (`settings`, `language`, `client`, `project`, ...). `gpui_apple`'s build script also prints absolute `rerun-if-changed` paths, which change with the clone's path.
- **On Linux the golden stays mounted** at `<repo>.clove/.clove-golden/zed`, so the same absolute paths resolve and cargo counts those crates as fresh. The flip side: a clone's `release_channel` is checked against the golden's `RELEASE_CHANNEL`, so editing that file in a clone wouldn't trigger a rebuild.

So for Rust on macOS this is a clove limitation, not a benchmark setting: any build output that records an absolute path into the golden worktree goes stale once the image is unmounted. Keeping the golden image mounted at its path would give macOS the Linux behaviour, stale-path caveat included.

### What detection got wrong

Starting from the detected steps showed four problems in `clove init`'s detection on these repos:

- **next.js**: three `cargo build --workspace --all-targets` (the Turbopack workspace and two others), hours of compiling no JavaScript contributor runs. Rust builds are detected for any `Cargo.lock` up to three levels down.
- **cal.com**: `bun install` in `packages/embeds/embed-core`, which has a stray `bun.lock` but is part of the yarn workspace. bun runs the root's postinstall again from there, which repeats the Prisma and type builds and failed: in `clove init` on Linux, in the warm-up on macOS. Detection now leaves workspace members to their workspace.
- **airflow**: its two UIs live five levels down, past the three levels detection looked at, so their installs and builds had to be added by hand. Detection now looks at any depth; the builds are still steps to add.
- **zed**: `pnpm install` in `script/danger` fails (`ERR_PNPM_IGNORED_BUILDS`): the project pins no pnpm version, and the one corepack picks refuses unapproved build scripts. And `cargo build --workspace --all-targets` builds every test and example, where the docs build only the app.

### Caveats

- **Runners are noisy.** Across 5 runs on macOS, cal.com's baseline ranged from 2.0 to 3.2 min, airflow's from 2.9 to 3.2 min, and a cold `clove new` of airflow once took 5.3 s against 0.8 s for the others. The Linux runs were tight within a job but not across machines: zed's baseline took 9.7 min on one runner and 13.6 min on an earlier one. Compare medians from the same job.
- **Warm caches flatter the baseline.** The package caches and turbo's cache are warm, as on a laptop that has worked on the repo before. A lockfile change means downloads that this benchmark doesn't time, on both sides.
- **"Ready" stops before services.** cal.com's `yarn dx` and anything else that needs Docker or a database is left out, on both sides.
- **Disk is free space on the volume**, which other processes also touch: read anything under ~20 MB as "small". A spare's blocks are written when it's made, before the timed `clove new`, so its disk isn't shown. `du` on a baseline worktree reports 2 to 5 GB for the JS and Python repos: the difference with the disk column is clones or hardlinks of the package caches, which cost no new disk.
- **The runners are small.** A 3-vCPU, 7 GB VM is slower than a developer Mac. The ratios matter more than the absolute times.

### Repos left out

None of the planned repos had to go. Each runs in its own job: macOS runners have ~95 GB free, Linux ~100 GB after removing preinstalled toolchains, and zed's 20 GB `target/` fits on both. n8n was the alternative to cal.com; it is another pnpm monorepo, and cal.com covers yarn. airflow needed its system packages and a pinned Python before `uv sync` would build on a runner.

## Synthetic repo

`bench_new` times `clove new` + `clove rm` cycles, step by step, on a throwaway repo. Run it before and after a change to the clone path.

```
cargo run --release -p clove-core --example bench_new                 # table
cargo run --release -p clove-core --example bench_new -- --json > a.json
cargo run --release -p clove-core --example bench_new -- compare a.json b.json
```

Options: `--files N` (tracked files, default 5000), `--ignored N` (files under an ignored `node_modules`, default 20000), `--iterations N` (default 10), `--warmup N` (default 1), `--mode cold|spare|both` (default both).

What it does:

- builds a bare origin and a checkout in a temp dir, with its own `CLOVE_HOME`, clone root and `CLOVE_NO_SERVICE=1`. Your repos and service are never touched.
- runs `clove init` once. A `deps` step's warm copies the ignored tree into the golden image; its setup watches `package-lock.json`, so clones skip it. An `env` setup step runs in every clone.
- times each cycle through the library, so CLI start-up is not counted. `cold` turns the spare off: clone image + mount. `spare` refills the spare before each cycle, untimed, then claims it.
- reports median, min and max per step. `new other` and `rm other` are the time outside any reported step. For `rm`, that is the dirty check and stopping fsmonitor and orphan daemons.
- ejects every image it attached, on success, error or Ctrl-C.

macOS only for now. Machines are noisy: compare runs from the same machine, back to back, and look at medians. `mount` and `rm unmount` swing by hundreds of ms between runs.

### Numbers

Mac16,6, Apple M4 Max, 64 GB, macOS 27.2, clove 0.1.22 (9cdbcd5). Defaults: 5000 files, 20000 ignored, 10 iterations. Init took 11.5 s.

| step | cold | spare |
|---|---|---|
| claim spare | - | 0.4 ms |
| clone image | 0.1 ms | - |
| mount | 864 ms | - |
| checkout | 34 ms | 33 ms |
| copy files | 0.5 ms | 0.5 ms |
| setup env | 9 ms | 9 ms |
| new other | 17 ms | 16 ms |
| **new total** | **926 ms** | **61 ms** |
| rm unmount | 491 ms | 569 ms |
| rm delete image | 4 ms | 3 ms |
| rm other | 368 ms | 235 ms |
| **rm total** | **925 ms** | **816 ms** |

## Per release

The `bench` workflow runs `bench_new` on GitHub's `macos-26` runner, the same as the real repos, for every release tag (`v*`), and by hand from Actions. It is macOS only, like `bench_new`. It is not a gate: runners are noisy. The real repos (`bench-repos`) run by hand only.

On a tag, a second job adds the run's medians to `site/src/data/bench-history.json` with `site/scripts/bench-history.mjs`, pushes `bench/<tag>` and opens a PR against `main`. The site charts that file. It never pushes to `main`.

- It starts on the tag push, not `release: published`. `release.yml` publishes the release with `GITHUB_TOKEN`, and events from that token start no workflows.
- A PR opened with `GITHUB_TOKEN` gets no `pull_request` runs, so the job starts `ci` on the branch itself, for the required checks.
- Opening the PR needs "Allow GitHub Actions to create and approve pull requests" (Settings, Actions). Without it the job still pushes the branch and links the compare page in the run summary.
- By hand, with `tag` set, it benches that release and records it. Releases older than `bench_new` get the current copy of the example. With `tag` empty it benches the branch and only uploads the JSON. Unticking `record` benches a tag without opening the PR.

The history holds CI runs only. The M4 Max numbers above come from another machine; in the same chart they would read as a speed-up or a regression that isn't one.

## On the site

[The benchmarks page](https://clove.fast/benchmarks/) reads two files:

- `site/src/data/bench-history.json`, one entry per release: version, commit, date, runner, machine, and the per-step medians for cold and spare.
- `site/src/data/bench-repos.json`, one row per repo and OS, built from the `bench-repos` workflow's JSON files. A row is replaced only when a new file has the same repo and OS:

```
$ gh run download <run id> -D runs
$ node site/scripts/bench-repos.mjs runs
```
