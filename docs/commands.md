# Commands and interfaces

[← README](../README.md)

## Commands

```
# create
clove new feat/login             # branch from origin/main, or check out an existing branch
clove new feat/login -x claude   # ...and start an agent in it
clove new pr:123                 # check out pull request #123 as branch pr/123
clove adopt ../old-worktree      # turn a plain git worktree into a clone on its branch

# work
clove ls                         # clones, branch, dirty/ahead/behind, own disk; forks as a tree (--flat: one list)
clove cd feat-login              # jump to a clone; `clove cd` alone goes back to the main checkout
clove run feat-login -- pnpm test   # run inside the clone's dev environment
clove diff                       # in a clone: its changes against the base, committed or not
clove diff feat-login --packages # changed lines per package (--stat: per file)
clove rename swift-basil login   # rename a clone; its branch follows if named after it and unpushed
clove update                     # in a clone: rebase onto the latest base, rerun changed setup steps
clove setup                      # in a clone, after a pull: rerun the setup steps that changed

# clean up
clove rm feat-login              # unmount, delete, and delete the branch unless it has unpushed work (--keep-branch keeps it)
                                 # with forks: --with-forks removes them too (deepest first), --keep-forks leaves them; a terminal asks
clove prune                      # remove clones whose PR is merged, and their branches
clove log                        # what clove removed, when, why, and how to get the branch back
clove stats                      # how fast clones come: median, p90, where the time goes, reruns

# checkpoints and forks (see docs/design/checkpoints.md)
clove checkpoint feat-login      # freeze it as it is now, uncommitted and ignored files included (~0.05s)
clove checkpoints feat-login     # its checkpoints, and the disk each one holds
clove rewind feat-login          # back to the newest one (~1.5s); `clove rewind feat-login before-rewind` undoes it
clove fork feat-login a b c      # three new clones of its current state, on their own branches

# maintain
clove refresh                    # bring the golden image to the latest base (incremental)
clove doctor                     # check the setup, with a fix for each problem
clove repos                      # every repo clove manages, golden state, merged clones
clove repos --candidates         # git repos in your code folders clove could manage
clove upgrade                    # Homebrew upgrade of clove and the app, then restart the service (--check: just look)

# configure
clove config get                 # each setting, its value, and the file it comes from
clove config set fetch false     # change one setting (--layer team|all; default: you, this repo)
clove config --edit              # open your settings for this repo (--edit team, --edit all)
```

## Interfaces

Every feature is in three places:

- **The CLI** above. Every command takes `--json`; `clove new --json` prints the clone's path, branch and timings.
- **The terminal UI:** `clove` on its own (or `clove tui`), with mouse support.
  - A sidebar lists every repo, its clones, and whether its golden image is fresh.
  - `s` settings (Enter edits or toggles, ←/→ picks the file it saves to, `x` resets) · `g` clean up · `L` removal history · `t` clone timings · `A` add a repo · Enter quits into the selected clone.
  - `v` shows a clone's changes: a file list (`g` groups it by package) beside a split or unified diff (`s`), syntax-highlighted, with changed words marked. Lockfiles, generated and large files start folded (`z` opens one); `e` opens a file in `$EDITOR`.
- **The desktop app** (macOS and Linux): the same sidebar, settings, cleanup and history, plus a popover listing every clone. `D` on a clone opens the same diff view, built on [@pierre/diffs](https://diffs.com). On macOS it opens from the menu bar; on Linux from the tray icon's menu ("Quick open…").

## Updating a clone

`clove update [clone]` (or `--all`):

1. fetches the base
2. rebases the clone's branch onto it (`--merge` merges instead; `update.strategy = "merge"` makes that the default)
3. reruns only the setup steps whose inputs changed, so a new lockfile or proto change comes with it

- **Uncommitted changes are refused,** unless `--autostash`, which sets them aside and reapplies them after.
- **On a conflict it stops** in git's usual state and lists the files. Fix them and `git add` them, then `clove update --continue`, or `clove update --abort` to put the branch back.
- **It offers to resolve conflicts with Claude.** At a terminal, `clove update` asks `Resolve with Claude? [y/N]`; `--resolve` skips the question, or starts it on a clone already stopped. Claude runs interactively in the clone, told to resolve only what's clear, regenerate lockfiles and generated code rather than merge them, build or test what it touched, then `clove update --continue`, and to stop and explain anything that needs your call. It never pushes or aborts. The TUI's `R` and the app's "Resolve with Claude" (in your chosen terminal) do the same. `update.resolver` picks the command (`claude --model opus`, `codex`) or turns it `off`.
- **With `--all`,** a conflict in one clone doesn't stop the others.
- **It never pushes.** After rebasing a branch that was already pushed, it reminds you to push with `--force-with-lease`.
- In the terminal UI, `U` updates the selected clone (or continues once the conflicts are fixed) and `X` aborts; the desktop app has the same in the clone's menu. All three show a clone stopped on conflicts.

## Renaming a clone

`clove rename <clone> <new-name>` (alias `mv`) gives a clone a better name than the generated one, or one that matches its work:

- **Everything named after the clone moves:** its folder (`<repo>.clove/<new-name>/<repo>`), its disk image or subvolume, its git registration (`.git/worktrees/clove-<new-name>`), its record and logs.
- **The branch follows** when it was named after the clone (`feat/login` for `feat-login`, or the generated name) and has no upstream. A pushed branch keeps its name, since renaming it would leave the remote branch and any PR behind; `--branch <name>` renames it anyway, `--keep-branch` never touches it.
- **It refuses while something works in the clone** (a shell, an editor, a dev server, an agent), naming them: they'd lose their working directory. Close them, or pass `--force`. A shell with clove's shell integration that runs the rename from inside the clone follows it to the new path.
- **If it fails partway, everything goes back.** A rename that was killed is put back by the next rename or `clove gc --apply` (`clove doctor` points at it).
- In the terminal UI, `N` renames the selected clone; in the desktop app, "Rename…" is in the clone's menu (on the list and on the map) and the command palette, and `r` renames the selected clone on the list.

## Shell integration

`clove shell-init --install`:

- lets `clove new`, `clove cd` and the terminal UI change your directory
- completes clone and branch names
- gives your shell each clone's environment while you're in it:
  - clove writes a `.clove-env` next to the clone's worktree, outside git, with the variables its steps use (pnpm's store, your config's `env`)
  - the shell loads it on `cd` and restores your variables on the way out
  - without it, a plain `pnpm i` in a clone would start an empty store and rebuild `node_modules`
  - only files clove wrote are loaded: each carries a per-user token, so a repo can't ship one

Shells without the integration can use `clove run <clone> -- <command>`.

## Plain git worktrees

Worktrees made before clove, or by an agent's `git worktree add`, show up in `clove ls` too.

- **`clove rm <path or folder name>`** removes one with `git worktree remove`, never forced. A locked or modified worktree stays, and so does a detached one holding commits on no branch.
- **`clove adopt`** turns one into a clone on the same branch, and puts it back if that fails. Ignored files in it (build output, `.env`) aren't carried over.
