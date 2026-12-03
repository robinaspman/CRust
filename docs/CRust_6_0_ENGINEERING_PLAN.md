# CRust 6.0 — Controlled Rebuild Lab & Roadmap

**Status (2026-12-01):** Source milestone. Tests are included but could not be executed in this authoring environment because Cargo/rustc and package-download access are unavailable. This is not a faster Rust compiler yet.

## Why this milestone exists

CRust is pursuing a specific question raised by the "stack of blocks" idea: **can Cargo rebuild a changed crate without unnecessarily rebuilding its unaffected dependents?** Existing stable Rust uses Cargo fingerprints and rustc incremental compilation; those systems already avoid some work, but private implementation changes can still cause downstream crates to recompile depending on metadata, codegen, macros, features, optimizations and configuration.

Before bypassing any compiler invalidation, CRust needs reproducible, *correct* evidence of which builds happen and how much time/storage they consume. CRust 6 automates the previously manual experiment using the `trial` subcommand.

## What the executable actually does

```text
            core (changed)           isolated (unrelated)
               |
            adapter
               |
              app

  CRust CLI
      |
      +-- creates brand-new experiment directory
      |     +-- embeds and writes disposable workspace
      |     +-- creates dedicated Cargo target/build cache
      |
      +-- phase 1: cold Cargo build  ----> compiler-artifact events
      +-- phase 2: warm Cargo build  ----> compiler-artifact events
      +-- edits only experiment/workspace/core/src/lib.rs
      +-- phase 3: edited Cargo build -> compiler-artifact events
      |
      +-- Cargo metadata reverse dependency closure
      +-- classify observed rebuilt crates relative to closure
      +-- report times, sizes and artifact counts (text or JSON)
```

The controlled source edit changes `40 + 2` to `6 * 7` inside a public function that still returns 42. A stable-looking public function signature is **not** sufficient proof that downstream generated code is unaffected. CRust does not tamper with Cargo fingerprints or substitute compiled objects; Cargo and rustc decide what to rebuild. A ~2.1 s delay before the source edit is excluded from reported compilation timings to accommodate coarse timestamp granularity.

### Command

```bash
# Parent directory /tmp must exist. The final path MUST NOT already exist.
cargo run -- trial --output /tmp/crust-v6-lab-001 --operation check
cargo run -- trial --output /tmp/crust-v6-lab-002 --operation build --json > /tmp/crust-v6-report.json
```

No dependency downloads in the isolated example (`--offline --locked`). The CRust project itself depends on serde_json and may need a dependency fetch to compile the tool.

### Report schema v6

- `kind`: `crust_controlled_rebuild_trial`
- `edited_package`, `edit`: declared change made by CRust
- `candidate_downstream_packages`: conservative resolved graph closure length
- `phases[]`: `cold`, `warm`, `implementation_edit`
- Per phase: `elapsed_ms` (decimal string), `logical_cache_bytes`, compiler-artifact `rebuilt_artifacts`, `fresh_artifacts`, actual package IDs and unexpected JSON message count
- `after_edit_rebuilt_within_candidate_closure`: named crates both observed rebuilt and present in the relevant graph closure
- `after_edit_rebuilt_outside_candidate_closure`: observed rebuilt crates outside that closure; **not automatically a Cargo bug** (config/script-related invalidation may be legitimate)
- `after_edit_rebuilt_unknown_packages`: events not found in loaded metadata

Rust/Cargo timing and cache size numbers are environment-specific. The report never calls rebuilt crates "unnecessary" or asserts an avoidable compilation percentage. Cargo's JSON `fresh` field means *Cargo reports that artifact as fresh*, which is a useful signal but not a proof of maximal compiler reuse.

## Proposed next architecture (unimplemented)

### Layer A — Observable source and build state

- Graph from `cargo metadata --format-version 1`.
- Cargo compiler-artifact event trace.
- Correctly associate compiler flags, target, profile and feature sets with each artifact.
- Capture peak RSS and peak storage with appropriate OS-specific sampling, not just post-build size.
- Add methodology to separate truly cold filesystem caches from logically cold Cargo output.

### Layer B — Compatibility proof research

- Identify the rustc-exposed metadata and ABI properties actually consumed by downstream crates.
- Track generic monomorphization, inlining, `const`, proc macros, `build.rs`, codegen attributes, panic strategy and target features.
- Investigate native rustc query dependency hashes and Relink Don't Rebuild, rather than inventing unsound heuristics.
- Validate object-code identity or equivalence where feasible; pair with runtime/test/fuzz results.

### Layer C — Opt-in resource strategies

- Immutable content-addressed storage for demonstrably identical artifacts.
- Configurable storage budgets (128/64/32/16/10 GiB study benchmarks, not universal promises).
- Compression only where measured decompression costs and file-format semantics justify it.
- Explicit cache retention policies safe under concurrent compilation; never blindly delete an active `target` tree.
- Fully reversible experiments on CRust-owned scratch space before any integration into upstream Cargo.

### Layer D — Upstream integration

- Prefer small, auditable PRs to Cargo or rustc where measurements demonstrate an advantage.
- Check the current Rust Project AI-assisted contribution policies and reviewer/maintainer guidance.
- Separate upstream-friendly performance fixes from CRust-specific orchestration features.

## Engineering success gates

1. `cargo test --all-targets` passes on Linux, Windows and macOS.
2. A pinned toolchain and fixture produce reproducible event counts (allow variance for timings).
3. Source edits happen exclusively inside the newly created experiment tree.
4. Existing user paths, including symbolic links, are never overwritten by `trial`.
5. Any suspected reduction in recompilation is backed by a known compiler-safe mechanism, not merely a graph guess.
6. Correctness tests run with debug/release, feature changes, macros and different target triples where possible.
7. CPU time, wall-clock time, RAM, logical and allocated bytes, and peak disk consumption are measured separately.
8. Regressions to compile time or artifact correctness are treated as blockers, not acceptable side effects of a compression number.

## Upstream references, verified 2026-12-01

- Cargo external-tools JSON protocol: <https://doc.rust-lang.org/cargo/reference/external-tools.html>
- Cargo metadata: <https://doc.rust-lang.org/cargo/commands/cargo-metadata.html>
- Cargo 1.100 changelog: <https://doc.rust-lang.org/cargo/CHANGELOG.html> — new build directory structure and warnings against depending on its internal layout
- Rust Project Goals 2026: <https://goals.rust-lang.org/2026/>
- Rust Relink Don't Rebuild project goal: <https://goals.rust-lang.org/2026/relink-dont-rebuild.html>
- Rust Target Directory Size Reduction project goal: <https://goals.rust-lang.org/2026/target-dir-size.html>

**Important distinction:** The Rust project's own Cargo/rustc work may already implement some proposed mechanisms. CRust's added value must be measured and coordinated, not presumed.
