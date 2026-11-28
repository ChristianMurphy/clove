# Benchmarks

[← README](../README.md)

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

## Numbers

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

## CI

Not a gate: runners are noisy. The `bench` workflow (Actions, run by hand) runs it on macOS and uploads the JSON as an artifact.
