# CRust 8.0 — Compiler Artifact Evidence and Sound Reuse Research

## Executive summary

CRust 8.0 introduces **artifact evidence**, not compiler integration or safe artifact reuse. It compares selected Cargo/rustc outputs **byte for byte** before and after a controlled edit in an isolated four-crate workspace. This creates a bridge between CRust 7.0's Cargo rebuild-event observations and an eventual, compiler-provided public-interface fingerprint.

The Rust Project's official **Relink Don't Rebuild** initiative already pursues compiler-derived public interface information to avoid unnecessary recompilation of dependent crates. CRust is a complementary experimental measurement tool. Any optimization needs upstream integration or an equivalently rigorous correctness model; a matching filename, public signature, or `.rmeta` binary alone is not sufficient.

Sources:
- <https://goals.rust-lang.org/2026/relink-dont-rebuild.html>
- <https://github.com/rust-lang/rust/issues/158844>
- <https://github.com/rust-lang/cargo/issues/14604>
- <https://doc.rust-lang.org/cargo/reference/external-tools.html>
- <https://goals.rust-lang.org/2026/target-dir-size.html>

## Release scope

1. Preserve all 7.0 tools: scan, diff, plan, experiment, benchmark, impact, trace, trial and matrix.
2. Add **bounded artifact snapshots** for both `trial` and every `matrix` scenario.
3. Compare output files byte for byte rather than assuming equal size means equal content.
4. Recognize metadata (`.rmeta`), Rust archives (`.rlib`), object code (`.o`/`.obj`/`.bc`), native libraries and selected binary formats.
5. Report **byte-identical**, **modified**, **added**, **removed** and **unverified** artifacts separately.
6. Produce `artifact-evidence/report.json` and `artifact-evidence/report.md` in every scenario, plus the 8.0 matrix-level JSON and Markdown summaries.
7. Introduce 5 unit tests for exact comparisons, partial captures, no-clobber behavior, and symlink protection (one Unix-only).
8. Leave all source code and Cargo target directories under Cargo's control. CRust never rewrites, relinks, swaps, reuses, compresses or deletes those artifacts.

## Experimental lifecycle

```text
CRust new disposable experiment directory
   │
   ├─ fixture with core → adapter → app, and isolated
   │
   ├─ cargo check/build (COLD) ── record Cargo JSON events
   ├─ cargo check/build (WARM) ── record Cargo JSON events
   │
   ├─ collect compiler artifacts from Cargo's target directory
   │       └─ COPY baseline files to artifact-evidence/before
   │           (max 128 MiB total per scenario)
   │
   ├─ change ONLY the fixture's core crate source
   │
   ├─ cargo check/build (EDITED) ─ record Cargo JSON events
   │
   ├─ compare copied baseline with live target directory
   │       └─ exact chunked byte comparisons
   │
   └─ reports (JSON + Markdown) + retained evidence files
```

A 128 MiB snapshot copy cap prevents unbounded *additional* storage consumption for baseline evidence; actual Cargo builds may still exceed this. Files that cannot be captured are classified as **unverified**, never presumed unchanged. Symlinks and special files are not traversed. The tool will reject pre-existing output directories, including symlinks.

## Usage

```bash
cargo test --all-targets
cargo run -- trial --output /tmp/crust8-trial-001 --operation check --json
cargo run -- matrix --output /tmp/crust8-matrix-001 --operation check --scenarios all --json
cargo run -- matrix --output /tmp/crust8-matrix-002 --operation build --scenarios private-equivalent,inline-value,public-const --json

# Per scenario:
cat /tmp/crust8-matrix-001/private-equivalent/artifact-evidence/report.md
# Matrix-level summary:
cat /tmp/crust8-matrix-001/report.md
```

These commands execute Rust compiler processes and the bundled fixture. They are **not** benchmarks of new compiler speedups. First time users need Rust and Cargo installed. Fixture builds use `--offline --locked` and isolated target caches.

## Safety and soundness model

- **Exact bytes do not imply safe reuse.** They establish only the equality of observed file contents on one machine/build. They do not prove ABI stability, linker compatibility, correct dependency invalidation or no hidden build-script/proc-macro inputs.
- **A changed metadata artifact does not prove a semantic API change.** Compiler-internal encodings, paths and other details can vary.
- **Same path is not a cache key.** Paths can contain hashes and may be changed between builds. Added/removed counts may reflect naming/retention, not strictly semantic changes.
- **No executable binaries without extensions?** Some target files (including Linux executables without extensions) are intentionally outside the current audit. This is a conservative artifact subset, not a full accounting of all compilation output.
- **All storage figures are workload-specific.** Workspaces, profile flags, target triples, host toolchains and Cargo features influence results.
- **No general isolated sandbox.** Cargo/rustc and any build scripts run with normal process permissions, even when the target directory is isolated. The bundled fixture contains no untrusted dependencies.

## What successful research should demonstrate

A sound future reuse strategy needs: 

1. Compiler-provided public interface / dependency fingerprints (including the codegen-relevant surface).
2. A model for inlining, generics, constants, proc macros, build scripts, `cfg`, rustc flags, target triples and native linkage.
3. Conservative invalidation: when in doubt, recompile normally.
4. An artifact store with atomic transactions, ownership, concurrent-build safety, reproducibility protections and garbage collection.
5. Differential builds with tests comparing optimized versus ordinary Cargo outputs and running executable behavior tests.
6. Continuous upstream coordination and feature gates instead of shipping silent cache overrides.

## CRust 9.0 candidate scope (proposal, not implemented)

**Build Fingerprint Observatory**: preserve and diff structured Cargo build reasons *when officially exposed in a stable protocol*; otherwise rely on authenticated compiler outputs rather than reverse-engineering unstable internals. Coordinate with Rust's RDR and Cargo build-analysis teams. Explicitly document versioning and fallback behavior. Aim for auditable build input sets and validated no-op changes before any compilation skipping.

## Development quality gates

- [x] New 8.0 Rust artifact comparison module written.
- [x] 8.0 experiment output and CLI wired into 7.0 workflow.
- [x] Unit and CLI assertions written.
- [x] Rust package and ZIP integrity validators implemented.
- [ ] `cargo fmt --check` / `cargo test --all-targets` executed locally — **not possible in this authoring environment** (no Rust toolchain).
- [ ] 8.0 CI passing on Linux, macOS and Windows — **requires publishing or an external Rust-equipped runner**.
- [ ] Empirical compilation and storage improvement — **not yet claimed or measured**.

## CRust's success criteria (long-term)

Measure real performance using controlled test suites; example stretch targets: 30–50% less iterative build latency and 50% smaller build storage **for a defined and published workload**. No all-project guarantee. Do not silently trade larger RAM use for smaller disk use or risk correctness. CRust remains an opt-in research tool until these properties are demonstrated.
