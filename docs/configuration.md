# Configuration

[← README](../README.md)

Every key with its type and default: [configuration reference](reference/configuration.md).

- **clove detects steps from the repo**, per directory:
  - environments: mise, direnv (including nix-direnv's cache)
  - JavaScript: pnpm, bun, yarn, npm or deno (the first lockfile found, in that order)
  - Python: uv, Poetry or PDM (likewise)
  - Ruby (Bundler), PHP (Composer), Go, Gradle or Maven (with a wrapper, or `mvn` installed), .NET (`packages.lock.json`), Dart or Flutter, Elixir (Mix), SwiftPM, CocoaPods, Zig
  - Rust builds: cargo
- Anything else (codegen, a build) is a step you add. `clove suggest` proposes some, from what agents ran by hand in your clones. → [Setup suggestions](suggestions.md)
- `clove config` shows what it found; `clove config --write` saves it to `.clove.toml` so the team gets the same setup.

```toml
base = "origin/main"

[[step]]
name = "pnpm"
warm = "pnpm install --frozen-lockfile"                 # in the golden image, on init/refresh
setup = "pnpm install --prefer-offline --frozen-lockfile" # in each new clone...
watch = ["pnpm-lock.yaml", "pnpm-workspace.yaml"]       # ...only if these changed

[[step]]
name = "api-deps"
warm = "cd api && uv sync --frozen"
setup = "cd api && uv sync --frozen"
watch = ["api/uv.lock"]
tool = "uv"                                             # optional, see below

[[step]]
name = "codegen"
warm = "make generate"
setup = "make generate"
watch = ["proto/"]
```

**Nested projects** with their own lockfile (a `site/`, a Tauri app, a monorepo's packages kept outside its workspace) are warmed too:

- **Dependency installs** (everything above but environments and cargo): up to `nested_installs` per kind (JavaScript, Python, Go, JVM, ...), 10 by default. Clones share them, and each reruns only when its own lockfile changes. A kind with more nested projects than the limit gets none of them installed, rather than an arbitrary few, and the other kinds are unaffected; `clove status` and `clove doctor` name the skipped ones. Raise the limit, or add steps for the ones you work on. `0` turns nested installs off.
- **Rust builds** (cargo): up to 3, since compiling is the costly part.

```toml
nested_installs = 15
```

**Local-only files** like `.env` or `.envrc.local` never reach a fresh checkout. clove:

- detects the ones git ignores (`**/.env`, `**/.env.*`, `**/.envrc.local`, `**/.dev.vars`)
- copies them into the golden image before warming, so codegen can read them
- copies them again into each new clone, so it gets their current contents

List them yourself to override:

```toml
copy = [".env", "apps/*/.env.local", "config/dev.secrets.json"]

[refresh]
auto = true        # refresh in the background when `clove new` finds the image stale
max_age = "24h"     # safety net; steps' watch paths are the main signal
max_behind = 100   # commits

spare = true       # macOS: keep one clone mounted ahead of time, so `clove new` skips the mount

[prune]
auto = false       # the service removes merged, clean, idle clones; `clove log` lists them

[trash]
keep = "7d"        # removed clones stay restorable (`clove restore`) this long; "0" deletes at once

[update]
strategy = "rebase"  # how `clove update` brings a clone onto the base: rebase or merge
resolver = "claude"  # offered on conflicts, run in the clone with a prompt; "off" turns it off

[agents]
auto_update = true   # after an upgrade, refresh what `clove agents install` wrote; read from ~/.config/clove/config.toml only
```

- Steps run inside the repo's environment (`direnv exec` or `mise exec`).
- `[[step]]` replaces the detected steps; `[[add_step]]` appends to them.
- `tool` names the toolchain a step runs: `mise`, `direnv`, `pnpm`, `bun`, `yarn`, `npm`, `deno`, `uv`, `poetry`, `pdm`, `bundler`, `composer`, `go`, `gradle`, `maven`, `dotnet`, `flutter`, `dart`, `mix`, `swiftpm`, `cocoapods`, `zig` or `cargo`. Detected steps have it. It makes `clove doctor` check the tool is on PATH and applies what clove does for it: pnpm's shared store, Poetry's in-project venv, moving Python venvs into each clone before setup. Left out, it comes from the step's name for the original eight (`uv`, `uv-api`) or, for pnpm, from a command that runs it. `clove doctor` flags an id it doesn't know.
- Settings layer in this order, last wins:
  1. `~/.config/clove/config.toml`: personal defaults for every repo
  2. `.clove.toml` in the repo: shared with the team
  3. `~/.config/clove/repos/<repo>.toml`: personal overrides for one repo

For example, a monorepo whose workspace libraries must be built before the app typechecks:

```toml
# ~/.config/clove/repos/app.toml
[[add_step]]
name = "build-deps"
warm = "pnpm run build-deps"
setup = "pnpm run build-deps"
watch = ["packages/shared", "packages/ui", "pnpm-lock.yaml"]
```

## Clone identity and teardown

Every command clove runs in a clone (setup and teardown steps, `clove run`) gets:

| Variable | Value |
|---|---|
| `CLOVE_CLONE` | the clone's name, e.g. `feat-login` |
| `CLOVE_ID` | a random 8-hex id, e.g. `3fa2c91b`, that never changes |
| `CLOVE_PATH` | its worktree |
| `CLOVE_REPO` | the repo's name |
| `CLOVE_BRANCH` | its branch; empty when detached |
| `CLOVE_PORT_OFFSET` | its slot times 10: `10`, `20`, ... |

- **The port offset** comes from a slot each clone gets when it's made: the lowest one free among the repo's clones, from 1, so the main checkout keeps offset 0. It stays with the clone, renames included, and frees up when the clone is removed. Add it to your dev servers' ports: `PORT=$((3000 + CLOVE_PORT_OFFSET))`.
- **The id** is made with the clone and kept for its whole life: `clove rename`, the trash and `clove restore` (`--as` too) don't change it, while `CLOVE_CLONE` follows the name. Clones made before it existed get one the next time clove uses them. Name anything that has to outlive a rename after the id, not the name.
- **Warm steps** run in the golden image, not a clone: they get `CLOVE_PATH` and `CLOVE_REPO` only.
- **In your shell:** the shell integration loads them on `cd` (all but `CLOVE_BRANCH`, which a checkout can change). Elsewhere, or for the branch, `eval "$(clove env)"` inside a clone, or `clove env <clone> --json`.

A step's `teardown` runs in the clone before it's removed, by `clove rm`, prune, cleanup, the service's auto-prune, the terminal UI or the app. Pair it with the `setup` that started what it stops:

```toml
[[add_step]]
name = "services"
setup = "docker compose -p clove-$CLOVE_ID up -d"
teardown = "docker compose -p clove-$CLOVE_ID down -v"
```

The project is named after `CLOVE_ID` rather than `CLOVE_CLONE`: after `clove rename feat-login login`, a `-p clove-$CLOVE_CLONE` teardown would look for `clove-login`, miss the `clove-feat-login` containers and leave them running.

- Teardowns run last step first, with the clone mounted and its environment set; output streams and lands in `~/.clove/repos/<id>/logs/<clone>-teardown-<step>.log`.
- They run before clove waits on processes using the clone, since a container with it bind-mounted may be one of them.
- A failing teardown is a warning, and the removal goes on. `clove rm --strict-teardown` keeps the clone instead (every teardown has still run); `--no-teardown`, or unticking it in the terminal UI or the app, skips them.
- A teardown change doesn't make the golden image stale.
