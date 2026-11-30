# Benchmarks

[← README](../README.md)

The charts are on [clove.fast/benchmarks](https://clove.fast/benchmarks/). Two benchmarks:

- [The suite](#the-suite): how long it takes, and how much disk, to get a worktree ready to work in, on 12 public repos at pinned commits. clove against a plain `git worktree add` plus setup, and against worktrunk, git-worktree-runner, wtp and rift. This is where the numbers to quote come from.
- [Synthetic repo](#synthetic-repo): `bench_new` times `clove new` + `clove rm` step by step on a generated repo. Use it to catch regressions in the clone path.

## The suite

`scripts/bench/run` is the entry point. It runs locally on macOS and Linux, in an OrbStack or tart VM from a Mac, and in GitHub Actions. Results are JSON files under `scripts/bench/results/<machine>/<repo>.json`, and `scripts/bench/run site` turns them into `site/src/data/bench-suite.json` for the page.

### What "ready" means

A worktree is ready when a build or a test run could start in it:

1. it exists, on a new branch off `origin/main`;
2. the main checkout's ignored env files (`.env`, `.env.*`, `.envrc.local`, `.dev.vars`) are in it;
3. the repo's setup has run: dependencies installed, codegen done, and the builds its contributing guide runs before work.

The clock starts before the contender's create command and stops when all three are done. For contenders with a post-create hook, that's when the command returns, since every hook used here is synchronous. For the others it includes the setup the harness runs right after.

Then, untimed: the first `git status` (timed separately), the size of the worktree with `du`, and the repo's `check`, a quick command that proves the worktree is usable (the compiler runs, the Python package imports from this worktree and not from the main checkout, the built binary exists). A run whose setup or check fails is recorded as failed, with the error, and left out of the medians.

### Fairness rules

- **Same machine, one run at a time.** Each repo runs alone on the machine; nothing else in the suite runs in parallel.
- **Same setup.** The harness writes the repo's setup as one script, `setup.sh` (it's in each result file). Every contender except clove runs that script, from its own post-create hook where it has one. clove runs the same steps as its configured steps; it skips the ones whose watched inputs didn't change since the golden commit, which is the feature being measured. Builds that clove leaves to the developer (cargo, dotnet, mix, gradle) run after `clove new`, inside the timed part.
- **Same warm caches.** Before any timed run, the full setup runs once in the main checkout. That fills the package managers' caches (pnpm store, yarn, npm, bun, uv, Poetry, Bundler, Composer, Go modules and build cache, Gradle, NuGet, Hex, cargo registry) for everyone, and it's the warm checkout that worktrunk, gtr and rift copy from. Network downloads are not what this measures.
- **Warm-up, then interleaved repetitions.** Each repetition runs every contender once. The order rotates by one each repetition (A B C, then B C A, ...), so machine noise and cache effects spread over all of them. The first repetition is a warm-up and is left out of the summary. Default: 1 warm-up and 7 timed runs per contender. zed gets 3 timed runs and no warm-up: one build is 10 to 30 minutes, and the main checkout's build already warms everything.
- **Same definition of done for all**, checked the same way: setup.sh writes a line per step to a log and `ok` at the end; a run without `ok` failed, whatever the tool's exit code (wtp exits 0 when a hook fails).
- **Medians and spread.** The summary reports the median, the quartiles (p25, p75), min and max of the timed runs. The raw runs stay in the result file.
- **Each tool as its docs recommend.** Configs are below and in each result file (`tools.<name>.config`). Where a tool can't run on a machine, the result says `supported: false` and why; there's no number for it.

### What disk means

- **New disk** (`disk_bytes`): the drop in free space on the work volume between just before the create command and just after the worktree is ready, measured after `sync`. Before each run the harness waits until free space stops moving (deletes on btrfs and APFS finish late). Other processes write to the same volume, so read anything under ~20 MB as "small".
- **Apparent size** (`du_bytes`): `du -sk` of the worktree. Copy-on-write copies, clones of the package caches and hardlinks count in full here, so this is what the worktree would cost without sharing.
- **One-time costs** are reported apart: `clove init` (time and disk), `rift init`, and the main checkout's setup.

### Repos

The steps start from what `clove init` detects at the pinned commit. Detected steps that fail or that contributors don't run are dropped, with the reason in `scripts/bench/suite/repos.py`. The build and codegen steps each contributing guide runs before work are added. The exact list per repo is in each result file (`setup.steps`).

| repo | toolchains | why it's here |
|---|---|---|
| [vercel/next.js](https://github.com/vercel/next.js) | pnpm, turbo | The largest JS monorepo here: pnpm workspaces and turbo, 35k tracked files. |
| [calcom/cal.com](https://github.com/calcom/cal.com) | yarn, Prisma | A yarn (Berry) monorepo whose install writes 5 GB. |
| [microsoft/TypeScript](https://github.com/microsoft/TypeScript) | npm | Few dependencies, 80k tracked files, and a compiler build before work. |
| [monicahq/monica](https://github.com/monicahq/monica) | Composer, PHP, bun | A Laravel app: Composer, bun and a Vite build. |
| [apache/airflow](https://github.com/apache/airflow) | uv, pnpm, npm, Go, Gradle | A Python monorepo with two React UIs and Go and Java SDKs: twelve steps. |
| [python-poetry/poetry](https://github.com/python-poetry/poetry) | Poetry | One `poetry install`: the small Python case. |
| [mastodon/mastodon](https://github.com/mastodon/mastodon) | Bundler, yarn | A Rails app with native gems and a yarn front end. |
| [go-gitea/gitea](https://github.com/go-gitea/gitea) | Go, pnpm, uv | A Go server with a pnpm front end, both built by `make build`. |
| [square/okhttp](https://github.com/square/okhttp) | Gradle | Kotlin on Gradle with its build cache and configuration cache on. |
| [jellyfin/jellyfin](https://github.com/jellyfin/jellyfin) | .NET | `dotnet restore` and `dotnet build` of a 40-project solution. |
| [livebook-dev/livebook](https://github.com/livebook-dev/livebook) | Mix, bun | An Elixir app: Mix deps, compile, and assets. |
| [zed-industries/zed](https://github.com/zed-industries/zed) | cargo | A large Rust workspace with a 20 GB `target/`. |

What each runs, beyond the detected installs:

- **next.js**: dropped the three detected `cargo build`s (its guide has contributors use the prebuilt SWC binary; the Turbopack workspace takes hours). Added `pnpm build`. `NEXT_SKIP_NATIVE_POSTINSTALL=0` lets the install fetch the SWC binary as on a laptop.
- **cal.com**: dropped `bun install` in `packages/embeds/embed-core`, a yarn workspace member with a stray `bun.lock`, which fails. Prep: `.env` from `.env.example` with generated secrets, as its README says. `yarn dx` needs Docker and a database, so it's out.
- **TypeScript**: added `npx hereby local`, its guide's build of the compiler.
- **monica**: added `bun run build` (the Vite assets). Prep: `.env` with a generated `APP_KEY`. Migrations need a database and are out.
- **airflow**: added the UI assets (`compile_ui_assets.py`), which live past the three levels detection looks at. Python pinned to 3.12 with `UV_PYTHON`. System libraries from its guide are installed by the provisioning scripts.
- **poetry**: nothing added. `POETRY_VIRTUALENVS_IN_PROJECT=true` for everyone, as clove sets for Poetry steps, so each worktree gets its own `.venv` instead of one per path in Poetry's cache.
- **mastodon**: nothing added: `bundle install` and `yarn install`. The database setup is out.
- **gitea**: dropped the detected direnv and nix steps (its `.envrc` loads a nix flake its guide doesn't require). Added `make build`.
- **okhttp**: added `./gradlew assemble`. clove doesn't run builds in clones, so for clove it runs after `clove new`.
- **jellyfin**: no `packages.lock.json`, so clove detects nothing. Added its guide's `dotnet restore` (every clone, as clove's dotnet toolchain does, since `obj/` holds absolute paths) and `dotnet build`, which runs after `clove new`.
- **livebook**: dropped the detected Mix installs in `iframe/` and `proto/`, which `mix setup` doesn't touch. Added `mix assets.setup`; `mix compile` runs after `clove new`.
- **zed**: the detected `cargo build --workspace --all-targets` became `cargo build` (what its guide's `cargo run` builds). Dropped the Danger install (CI only, fails) and a maintainer script's `uv sync`. `cargo build` runs after `clove new`.

prefect, in the earlier version of this benchmark, is out: uv is covered by airflow, and poetry is the small Python case now.

### Contenders

Versions are pinned in `scripts/bench/provision/versions.env`.

| contender | version | how it gets a worktree ready |
|---|---|---|
| `git worktree add` + setup | git | `git worktree add -b`, copy the env files, run `setup.sh`. The baseline. |
| [clove](https://github.com/pierre-borckmans/clove) | this checkout | `clove new <branch> --no-fetch`, spare off; then the repo's `after_new` builds. |
| clove (spare) | this checkout | the same with a spare clone mounted ahead of time, untimed. macOS only. |
| [worktrunk](https://github.com/max-sixty/worktrunk) | 0.83.0 | `wt switch --create`, with `wt step copy-ignored` (reflinks every ignored file from the main checkout) and `setup.sh` as `pre-start` hooks. |
| [git-worktree-runner](https://github.com/coderabbitai/git-worktree-runner) | 3.1.0 | `git gtr new`, with `gtr.copy.include` for the env files, `gtr.copy.includeDirs` for the dependency folders, and `setup.sh` as `gtr.hook.postCreate`. |
| [wtp](https://github.com/satococoa/wtp) | 2.11.1 | `wtp add -b`, with `.wtp.yml` `post_create` hooks: copy the env files, run `setup.sh`. |
| [rift](https://github.com/anomalyco/rift) | 0.0.13 | `rift init` once; `rift create --copy-all` makes a copy-on-write copy of the warm main checkout; then `git switch -c` and `setup.sh`. |

Choices, and why:

- **worktrunk** recommends `post-start` hooks, but they run in the background, so `wt switch` would return before anything is installed. `pre-start` runs the same hooks and blocks, which is what "ready" needs. Hooks are in a user config (`WORKTRUNK_CONFIG_PATH`), so no approval prompt. Removal uses `--foreground`.
- **git-worktree-runner**: `includeDirs` lists the ignored dependency folders found in the main checkout (`node_modules`, `.venv`, `vendor`, `target`, `_build`, `deps`, `obj`, `bin`, `build`, `dist`, ...). gtr copies them with `cp -c` (clonefile) on macOS and `cp --reflink=auto` on Linux. Its settings go in the repo's `.git/config`, which needs no `gtr trust`.
- **wtp** copies with a plain byte copy that follows symlinks, so copying a pnpm `node_modules` fails and copying any `node_modules` costs its full size. Its README's setup copies `.env` and runs the install; that's what it does here.
- **rift** makes a copy of the whole directory, `.git` included, not a git worktree, and creates no branch: the harness runs `git switch -c` in the copy, timed. `--copy-all` copies ignored folders too; rift's default leaves out `node_modules`, `target`, `.venv` and other build folders. It needs reflinks: on Linux only btrfs or XFS (`rift init` turns the checkout into a btrfs subvolume), and it ships no linux-arm64 binary (the provisioning builds the tag). It has `postcreate` hooks; running `setup.sh` right after create is the same.
- **Left out**: gwq copies with a plain copy and skips symlinked folders, like wtp; git-twig reflinks tracked files but copies no ignored files and has no hooks, so with setup it's the baseline. grove, cow and ovnfs are macOS-only or need a daemon.

### Machines

Every result file records its machine (`machine` in the file): OS and version, CPU, CPUs and memory the run saw, the Mac it ran on for a VM, the runner for CI, and the file system of the work folder.

- **Linux, OrbStack**: an Ubuntu 24.04 machine in OrbStack on an Apple M4 Max Mac (64 GB). OrbStack's machines share one VM, here with 8 GB of memory. The work folder is on OrbStack's btrfs, so reflinks work: worktrunk, gtr and rift copy for free. On ext4 (a GitHub runner, most Linux laptops), worktrunk and gtr fall back to full copies and rift doesn't run.
- **macOS, tart**: a macOS VM in tart on the same Mac. clove mounts disk images, which is fine in a VM and prompts nobody.
- **GitHub Actions**: `macos-26` (3 vCPU, 7 GB) and `ubuntu-24.04` (4 vCPU, 16 GB, ext4) runners. Small and noisy; one clove release measured twice as slow on one run as on another. Use them as a cross-check, not as the headline.

RESULTS_PLACEHOLDER

### Rerun it

Linux, in OrbStack from a Mac:

```sh
orb create ubuntu:noble clove-bench
orb -m clove-bench bash -c "$PWD/scripts/bench/provision/linux.sh"
scripts/bench/run --target orb --machine linux-orbstack --resume            # all repos
scripts/bench/run --target orb --machine linux-orbstack --repos poetry,gitea --tools clove,worktrunk
```

`--target orb` copies this checkout into the machine, builds clove there, runs the suite and writes results back into `scripts/bench/results/`. It never touches your `~/.clove`.

macOS, in a tart VM (clove mounts disk images; run that in a VM, not on your Mac):

```sh
tart clone ghcr.io/cirruslabs/macos-tahoe-base:latest clove-bench-macos
tart set clove-bench-macos --cpu 10 --memory 32768 --disk-size 200
tart run clove-bench-macos --no-graphics --dir=clove:$PWD &
tart exec clove-bench-macos bash -c '"/Volumes/My Shared Files/clove/scripts/bench/provision/macos.sh"'
scripts/bench/run --target tart --machine macos-tart --resume
```

On a Linux machine or a macOS VM directly (`BENCH_IN_VM=1` on macOS):

```sh
scripts/bench/provision/linux.sh        # or macos.sh
cargo build --release -p clove-cli && export PATH="$PWD/target/release:$PATH"
scripts/bench/run --machine my-laptop --repos next.js --runs 7
```

In GitHub Actions, one job per repo and OS:

```sh
scripts/bench/run --target ci --repos all --ci-os macos,linux    # gh workflow run bench-repos.yml
gh run download <run id> -D runs && cp -R runs/*/* scripts/bench/results/
```

Options: `--repos a,b|all`, `--tools a,b|all` (`git-worktree`, `clove`, `clove-spare`, `worktrunk`, `gtr`, `wtp`, `rift`), `--runs N`, `--warmup N`, `--work DIR` (default `/var/tmp/clove-bench`), `--keep` (keep the work folder). `scripts/bench/run list` lists repos and contenders.

**Resume.** The result file is rewritten after every run. A repo whose file is `complete` is skipped. With `--resume`, an unfinished file keeps its runs and the suite picks up at the next missing (repetition, contender); the main checkout and `clove init` are reused if their work folder survived, else redone. `--force` reruns complete repos. A repo that fails doesn't stop the others; the run ends with the list to rerun.

**Rebuild the site data** from every result file:

```sh
scripts/bench/run site      # writes site/src/data/bench-suite.json
scripts/bench/run table     # the markdown tables in this page
```

Each repo runs in its own folder under the work dir and is deleted when it's done (`--keep` keeps it). zed needs ~70 GB free while it runs, the others under 20 GB.

### Data

**Result file** (`scripts/bench/results/<machine>/<repo>.json`, schema `clove-bench/1`), one per repo and machine:

| key | what |
|---|---|
| `repo`, `url`, `commit`, `why`, `toolchains`, `tracked_files` | the repo |
| `machine` | `id`, `target` (`local`, `orb`, `tart`, `ci`), `os`, `os_version`, `arch`, `cpu`, `cpus`, `mem_gb`, `host` (the Mac a VM runs on), `model`, `runner` |
| `fs` | file system of the work folder (`btrfs`, `apfs`, `ext4`) |
| `clove_commit` | the clove build measured |
| `plan` | `runs`, `warmup`, `order` |
| `setup` | `detected`, `dropped` (name: reason), `added`, `steps` (as clove config), `after_new`, `local_files`, `dep_dirs`, `check`, `setup_sh` |
| `tools.<name>` | `url`, `version`, `config` (text), `supported`, `reason` |
| `one_time` | `fetch_s`, `main_setup_s`, `main_setup_steps`, `clove_init_s`, `clove_init_disk_bytes`, `clove_init_timings`, `rift_init_s` |
| `runs[]` | one per (repetition, contender): `rep`, `tool`, `order`, `warmup`, `ok`, `error`, `ready_s`, `create_s`, `setup_s` (when the harness ran setup), `steps` (seconds per step), `disk_bytes`, `du_bytes`, `status_s`, `check_ok`, `check_s`, `rm_s`, `clove` (`clove new`'s own timings) |
| `summary.<tool>` | `runs`, `failed`, and `{median, p25, p75, min, max, n}` for `ready_s`, `disk_bytes`, `du_bytes`, `status_s`, over the non-warm-up runs that succeeded |
| `complete`, `started_at`, `finished_at` | |
| `cargo_diagnosis` | zed only: crates cargo recompiles in a fresh clone, and the first reasons |

**Site data** (`site/src/data/bench-suite.json`, schema `clove-bench-site/1`), built by `scripts/bench/run site`:

| key | what |
|---|---|
| `tools[]` | `id`, `label`, `url`, `versions` (per machine id), `config` |
| `machines[]` | `id`, `os`, `target`, `arch`, `host`, `model`, `runner`, `cpu`, `cpus`, `mem_gb`, `os_version`, `fs` |
| `repos[]` | `id`, `url`, `commit`, `why`, `toolchains`, `tracked_files`, `steps`, `detected`, `dropped`, `added`, `after_new`, `check` |
| `results[]` | one per repo, machine and tool: `repo`, `machine`, `os`, `tool`, `supported`, `reason`, `complete`, `runs`, `failed`, `ready_s`, `disk_bytes`, `du_bytes`, `status_s` (each `{median, p25, p75, min, max, n}` or null), `raw[]` (`ready_s`, `disk_bytes`, `ok`, `error` per timed run) |
| `one_time[]` | per repo and machine: `clove_init_s`, `clove_init_disk_bytes`, `rift_init_s`, `main_setup_s`, `fetch_s`, `clove_version`, `clove_commit`, `plan`, `started_at`, `finished_at` |

Times are seconds, sizes bytes. A contender that can't run on a machine has `supported: false` and a `reason`, and null stats.

The older real-repo data, `site/src/data/bench-repos.json` (from the previous `bench_repos.py`), stays until the page moves to `bench-suite.json`.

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

The `bench` workflow times each release's own CLI on GitHub's `macos-26` runner, so every release since v0.1.0 is measured the same way. It runs on every release tag (`v*`) and by hand from Actions. It is macOS only and not a gate.

### Workloads

Two synthetic repos, built the same way in every job by `site/scripts/bench-release.mjs`:

- `mono`, the one the page leads with. 36,000 tracked files in a deep tree (5 top dirs, 60 projects each, 1 to 6 levels below), sizes from 200 B to 25 KB. 100,000 ignored files under `node_modules`, from an `add_step` whose warm copies them into the golden image and whose setup watches `deps.lock`, so clones skip it. A uv project at the root with three editable local packages (setuptools) and a `uv.lock`. Its step is not configured: each release sets it up with the uv step it detects, as it would in a real repo. `git` on the PATH is `/usr/bin/git`, the Xcode launcher macOS ships, as on most Macs.
- `small`, `bench_new`'s repo: 5,000 tracked files, 20,000 ignored under `node_modules`, explicit steps (`deps` watching `package-lock.json`, and `env`), no uv. Git as the runner has it.

Both have an `env` setup step that runs in every clone and an ignored `.env` to copy.

The small repo hides most of what changed: cold `clove new` on it stays near 0.6 s from v0.1.0 to v0.1.34. The changes were in work that grows with the repo, and the mono workload shows them. Cold `clove new` medians, with the step clove reports:

| release | cold | with a spare | what changed |
|---|---|---|---|
| v0.1.22 | 4.6 s | - | checkout 1.4 s, `uv sync` 1.9 s |
| v0.1.23 | 2.5 s | - | checkout 48 ms: no `git switch` at the golden commit, real git instead of the launcher (#13) |
| v0.1.25 | 3.0 s | 2.2 s | the spare skips the mount; `uv sync` still runs (#16) |
| v0.1.27 | 0.95 s | 0.22 s | venvs moved in 36 ms instead of `uv sync` (#20) |
| v0.1.34 | 1.5 s | 0.40 s | |

The data also shows two slowdowns: `clove rm` went from 3.6 s to 6.3 s at v0.1.7 (and 270 to 350 ms on the small repo), and checkout went from about 0.85 s to 1.3 s at v0.1.12 and 1.9 s at v0.1.13, then stayed near 1.5 s until v0.1.23 skipped it. `clove init` shows no trend on either repo: about 3 to 5 minutes on mono and 11 to 15 s on the small one, with three to six runs per release.

### How a release is timed

For each tag, the script:

1. Downloads the release asset `clove-<tag>-aarch64-apple-darwin.tar.gz`.
2. Clones the job's copy of the repo and runs `clove init --json` once. Its wall time is `init`.
3. Runs 1 warm-up and 10 timed cycles of `clove new <branch> --no-fetch --no-cd --json` then `clove rm <clone> --json`, with `spare = false` in the personal config (`CLOVE_CONFIG`): cold.
4. For releases with a spare (`clove spare --help` works, v0.1.25 on), the same with `spare = true`. Before each cycle `clove spare --json` runs until it says `Ready`, untimed.
5. Mono only: moves `origin/main` one commit past the golden image (a new file, set with `git update-ref`, no fetch) and runs 1 warm-up and 5 cold cycles. That is the case where `new` has to check out the base.

The clock is wall time around each command, CLI start-up included. Before each timed command the script waits until no process of that release's binary is left, so background work (the spare refill `new` starts, a deferred removal) never overlaps a timed command.

Each release gets its own `CLOVE_HOME`, clone root and config file, with `CLOVE_NO_SERVICE`, `CLOVE_NO_AUTO_REFRESH`, `CLOVE_NO_UPDATE_CHECK`, `CLOVE_NO_AGENT_HOOKS` and `CLOVE_NO_AGENT_UPDATE` set; a release ignores the ones it doesn't know. stdin is closed, so no release prompts. Afterwards the script ejects every image the release attached and deletes its files.

What differs between releases:

- The flags it uses all exist in v0.1.0: `--json` (global), `new --no-fetch --no-cd` and `rm`. No `--yes` or `--force` is needed: prompts only show in a terminal, and the clones are clean.
- The uv step each release detects: v0.1.0 to v0.1.26 run `uv sync --frozen` in every clone; from v0.1.27 the step watches `uv.lock`, `pyproject.toml` and `.python-version` and moves the venv instead. v0.1.0 looks for `uv.lock` at the root only, which is where the repo has it.
- From v0.1.34, `clove rm` moves the clone to the trash and deletes the branch. The script times each release's default `clove rm`.
- v0.1.9 and v0.1.17 have tags but no published release, so no binary; there is no v0.1.15. They are listed under `skipped`.

### Noise

One job on a shared runner is not enough: two reruns of v0.1.34 with `bench_new` gave 678 ms and 274 ms cold. So several jobs, each on its own runner, share the releases. Each job shuffles its releases (seeded by the job number), so no version is always first or last on a runner. A release's `new` and `rm` are the median over all timed cycles of all its jobs, with p25 and p75 over the same cycles. `init` runs once per job, so its median and quartiles are across jobs. `job_medians` keeps each job's `new` median, to spot a runner that was off.

The history was built with:

- mono: 10 jobs, each release in 3 of them (`--per 3`): about 10 releases per job, 30 cold cycles per release. A mono release takes about 8 minutes, init alone 2 to 3.
- small: 6 jobs, every release in each: 60 cold cycles per release.

### Runs

On a tag, the plan job waits for `release.yml` to upload the macOS asset (up to 100 minutes), 3 jobs per workload bench the release, and the record job adds it to `site/src/data/bench-history.json` with `site/scripts/bench-history.mjs`, pushes `bench/<tag>` and opens a PR against `main`. It never pushes to `main`. A release benched alone is compared with releases measured in other runs, on other runners: a change smaller than the bands is noise.

- It starts on the tag push, not `release: published`. `release.yml` publishes the release with `GITHUB_TOKEN`, and events from that token start no workflows.
- A PR opened with `GITHUB_TOKEN` gets no `pull_request` runs, so the job starts `ci` on the branch itself, for the required checks.
- Opening the PR needs "Allow GitHub Actions to create and approve pull requests" (Settings, Actions). Without it the job still pushes the branch and links the compare page in the run summary.
- By hand: `tags` takes a list (`v0.1.33 v0.1.34`) or `all` (every `v*` tag), `workload` is `mono`, `small` or `both`, `jobs` is per workload, `per` is how many of them each release runs in (empty: all), and unticking `record` skips the PR. With `tags` empty it builds this ref's CLI, benches it and records nothing.

macOS runners run 5 at a time on this account; the rest queue.

To rebuild the history:

```
gh workflow run bench.yml --ref <branch> -f tags=all -f workload=mono -f jobs=10 -f per=3 -f record=false
gh workflow run bench.yml --ref <branch> -f tags=all -f workload=small -f jobs=6 -f record=false
gh run download <run id> -D runs/<run id>    # each run
node site/scripts/bench-history.mjs add runs/<mono run>/*/bench-release.json --runner macos-26 --run <mono run url> --reset
node site/scripts/bench-history.mjs add runs/<small run>/*/bench-release.json --runner macos-26 --run <small run url>
```

### bench-history.json

```
workloads   {mono, small}, each:
  method    files, ignored, uv_packages (mono), warmup, cycles, runner, machine, git
  releases  one per release, oldest first:
    version, date (published), runner, run (Actions URL), jobs, failed_jobs and error (if any)
    init          {median, p25, p75, n} in ms across jobs, and steps: median per step clove reports
    cold, spare (null before v0.1.25), moved (mono):
      new, rm       {median, p25, p75, n} in ms, over every timed cycle of every job
      job_medians   each job's median for new
      steps         median per step clove reports in `new --json` (names vary by release)
      missed_spare  cycles where new found no spare (spare only, if any)
      failed_steps  setup steps a clone reported as failed (if any)
  skipped   {version, reason}: releases with no result
```

The history holds CI runs only. The M4 Max numbers above come from another machine; in the same chart they would read as a speed-up or a regression that isn't one.

## On the site

[The benchmarks page](https://clove.fast/benchmarks/) reads:

- `site/src/data/bench-suite.json`, the suite's results, built by `scripts/bench/run site` (schema [above](#data)).
- `site/src/data/bench-history.json`, one entry per release: version, commit, date, runner, machine, and the per-step medians of `bench_new` for cold and spare.
- `site/src/data/bench-repos.json`, the previous real-repo benchmark, until the page reads `bench-suite.json`.
