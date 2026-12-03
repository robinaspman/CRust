# Safety Contract — CRust 4.0

## No direct modification of Cargo caches

`scan`, `plan` and `diff` read existing build files without modifying or deleting them. `scan --snapshot` creates a new explicitly named manifest and refuses overwrites. `experiment` reads one explicitly selected regular file and uses a newly allocated temporary directory for compressed and decoded copies; it verifies the byte-for-byte roundtrip before reporting success. `benchmark` creates a new isolated build directory and refuses to reuse an existing path; Cargo itself writes into the new directory.

## Important caveats

- Real Cargo `build.rs` scripts and procedural macros execute during compilation and must be treated as untrusted project code. Only benchmark projects you trust.
- Cargo may download dependencies or touch its global cache; `--offline` is supported for the benchmark runner but depends on pre-fetched dependencies.
- Live Cargo activity can change input files between inspection and read; run experiments when builds are idle. The lab checks file length and mtime after each roundtrip but cannot prevent all concurrent access races.
- Compression timings depend on filesystem, caching, CPU, and tool versions; never advertise them as Cargo build speedups.
- The benchmark runner measures final storage after each run, **not peak usage during the run**.
- No unsafe guessing about artifact deletion or cross-crate reuse. Fingerprints, incremental files and debug metadata are not disposable simply because they are large.
- Custom Cargo target/build directories and target layouts require careful testing. Separate `build-dir` and `target-dir` can exist in modern Cargo.
- Reports include filesystem paths, possibly sensitive when shared publicly.
- No Rust compiler was available in the authoring environment; independent compilation and correctness verification are required before use.

## Addendum for CRust 5.0 — Impact and Trace

- `impact --metadata FILE` reads a saved JSON file and performs an in-memory graph traversal. It does not execute Cargo or modify source/build caches. When metadata is obtained directly, it runs `cargo metadata --locked --offline`, which may fail rather than changing `Cargo.lock`.
- `impact` is an **upper-bound dependency analysis**, not a safe rebuild-skip recommendation. It cannot infer when `rustc` metadata hashes, generics, inlining or const evaluation permit skipping downstream compilation.
- `trace` normally creates its target directory with `create_dir`; existing paths and symlinks are refused unless `--reuse` is explicitly supplied and the output has an exact CRust ownership marker matching the original manifest. Cargo is directed to place build artifacts there and receives `--locked`. The tool does not delete build directories, and its output is intentionally retained.
- `trace` refuses concurrent CRust traces in the same directory through a create-new lock marker (stale markers require manual inspection). `trace` invokes Cargo with the project manifest. Build scripts and procedural macros execute with the permissions of the developer. It is not a security sandbox. Cargo may write outside the target directory through project code; never run untrusted workspaces.
- JSON compiler diagnostics are echoed to stderr while the trace summary is emitted on stdout. Unexpected Cargo messages are counted and flagged instead of being silently represented as successful compilation data.
- The version 5.0 source has not been compiled in the authoring environment and the added tests have not run. Do not assume its CLI is production-ready until test results are observed in a Rust toolchain.

## Addendum for CRust 6.0 — Controlled build trials

- `trial --output NEW_DIR` requires a **new, previously nonexistent directory**. It refuses to open or overwrite any pre-existing file, directory, or symlink at that location. Its parent directory must exist. Only files within the newly created tree are created or changed by CRust itself.
- The entire four-crate trial fixture is embedded in the binary; the experiment does not copy, modify or execute code from the user's production projects.
- The test edit is applied to `NEW_DIR/workspace/core/src/lib.rs` and nowhere else. Cargo may write to its normal global caches/settings as part of executing even a trusted project; `--offline` prevents fetching dependencies, and the fixture has no external crates or build scripts.
- The experiment invokes Cargo **three times** and uses one CRust-owned target directory; `trace` controls reuse through an ownership marker and a lock file. Output is retained for audit rather than removed automatically.
- The absolute output location should be chosen on a disk with ample free space; CRust does not enforce a storage ceiling here.
- Cargo JSON artifact counts and dependency closure classifications are **not a proof of unnecessary builds**. In particular, changing the private body of a public function may require rebuilding or relinking clients because of code generation or metadata dependencies.
- The environment used to author CRust 6.0 had no Rust toolchain or external package download access; the Rust sources and included tests remain **unexecuted** here.
