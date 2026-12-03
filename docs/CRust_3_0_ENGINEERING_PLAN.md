# CRust 3.0 — Engineering blueprint and research roadmap

**Project:** Compression Rust (CRust)  
**Release:** Storage Observatory v0.3.0 (project milestone 3.0)  
**Date:** 2026-12-01  
**Status:** Source prototype; tests included, compilation not verified in the authoring environment

## Executive thesis

Rust optimizes application performance aggressively, but building large Rust projects can still demand substantial development time, RAM, disk space and manual care. CRust aims to make that *development process* resource-predictable.

**North-star outcome:** developers can make changes, compile, test and deploy substantial Rust projects without regularly intervening to manage accumulation of build artifacts. Where feasible, the same computation should not be performed or stored redundantly.

The project must never promise mathematically impossible limits, such as compiling an arbitrarily large codebase under a fixed 10 GiB cap. A future storage-budgeted compiler could prioritize useful caches, evict only eligible data, recompute some results as needed, and fail transparently when a build cannot fit.

## 1. The five optimization surfaces

| Surface | Waste mechanisms | Potential interventions | Key failure modes |
|---|---|---|---|
| **Compiler work** | Redundant passes, over-invalidation, repeated monomorphization | Fine-grained reuse, query-system improvements, alternative codegen profiles | Incorrect results, longer cold builds |
| **Build storage** | Unused intermediates, duplicate metadata, sprawling incremental caches | GC, metadata reduction, compressed artifacts, artifact-aware budgets | Cache corruption, concurrent-build races |
| **Compiler RAM** | Unnecessary materialization, oversized internal structs, parallel peaks | Stream processing, better data structures, bounded concurrency | Slower builds, OOM, unstable heuristics |
| **Link and binary** | Large debug info, redundant code, repeated link work | Linker choice, debuginfo strategies, incremental linking, smaller outputs | Worse debug experience or runtime performance |
| **Delivery and CI** | Redownloads, redundant cache layers, duplicated worktrees | Cache design, measured retention, container-size optimization | Cache poisoning, reproducibility breaks |

**Non-goal for the initial CRust tool:** changing Rust's language semantics, borrow checking rules, ABI, or standard library.

## 2. Architecture at milestone 3.0 (implemented in source)

```mermaid
flowchart TD
  A[Cargo build directory] --> B[CRust read-only scanner]
  B --> C[Logical bytes and file counts]
  B --> D[Allocated-block estimate on Unix]
  B --> E[Heuristic artifact classification]
  B --> F[Optional byte-for-byte duplicate scan]
  B --> G[Versioned file-size snapshot]
  G --> H[CRust diff]
  H --> I[New, removed and resized artifacts]
  C --> J[Text / JSON report]
  D --> J
  E --> J
  F --> J
  I --> J
```

The scanner uses `symlink_metadata` and ignores symbolic links; ordinary scans retain only the `N` largest paths, not all files. Snapshot mode collects relative file names and lengths. Duplicate mode stores candidates above a configured size threshold and verifies them with chunked file reads, charged against an I/O budget. On Unix, repeated `(device, inode)` identities are not reported as distinct duplicate candidates.

**Build artifact categories** are advisory. Paths such as `debug/incremental`, `debug/deps`, `debug/build` and `doc` are useful patterns, not stable guarantees. Cargo 1.100 changed the internal build-directory layout; CRust must follow official changes, not treat guessed paths as an API.

### Snapshot design

```
CRUSTSNAP<TAB>1
ROOT<TAB>path
FILE<TAB>size_in_bytes<TAB>relative_path
```

Tabs/newlines/carriage returns/percent symbols are percent-escaped; UTF-8 labels are preserved. Snapshots are deterministic for the same file set, sorted by relative path. The file is created with `create_new` (no overwriting), and contains no file contents.

### Report schema

The JSON `scan` report includes: `schema_version`, `root`, `logical_bytes`, `allocated_bytes` (Unix-only estimate), `files`, `directories`, `symlinks_skipped`, `unreadable_entries`, `budget_gib`, `budget_exceeded`, `by_top_directory`, `by_category`, `by_extension`, `largest_files`, and duplicate-analysis measurements.

The JSON `diff` report includes: `before_bytes`, `after_bytes`, `delta_bytes`, counts of added, removed, modified, and unchanged paths, and the largest file-size changes.

## 3. Future architecture: CRust Budget Engine (NOT implemented)

```mermaid
flowchart LR
  A[Build request] --> B{Estimate storage needs}
  B --> C[Check resource budget]
  C --> D{Enough headroom?}
  D -->|Yes| E[Compile normally]
  D -->|No| F[Choose eligible cache policy]
  F --> G[Simulate reclaim / recomputation cost]
  G --> H{Enough safe headroom?}
  H -->|Yes| I[Apply opt-in policy under Cargo coordination]
  H -->|No| J[Fail clearly with required space]
  I --> E
  E --> K[Verify and record build result]
```

**Key insight:** there are distinct *logical size*, *allocated block* and *peak temporary space* constraints. A 10 GiB baseline does not imply that a 10 GiB drive can execute a build, because peak transient usage may be higher.

### Potential policy tiers

1. **Observe** (implemented): record footprint without changing anything.
2. **Advise** (next): recommend *safe actions*, identify likely waste and estimate what changes could achieve.
3. **Simulate** (next): calculate an estimated retention strategy on a snapshot, without touching disk.
4. **Apply opt-in** (future): coordinate with Cargo before any cache deletion; use robust ownership rules and rollback where possible.
5. **Compiler integration** (future): design smaller intermediate representations, invalidation improvements and cache APIs together with upstream contributors.

A standalone deletion tool cannot reliably know which artifact is needed by a concurrent Cargo process. Early production-quality work should therefore prefer upstream integration over invasive filesystem surgery.

## 4. Benchmark protocol

**Benchmarks must cover multiple conditions; percentage results must never be reported without these.**

| Test | Procedure | Report |
|---|---|---|
| Cold build | Clean, build all artifacts | Wall time, CPU time, peak RAM, total/peak bytes |
| Warm no-change build | Run same build again | Time, extra bytes, cache hit profile |
| Small internal edit | Modify one function body | Dependent rebuilds, compile time, storage delta |
| Public API edit | Change signature visible to dependents | Correct invalidation, rebuild coverage |
| `cargo check` → `cargo build` | Measure overlapping work | Additional artifacts and time |
| Branch/worktree switch | Alternate two source revisions | Duplication, rebuild latency, disk peak |
| Debug ↔ release | Build both profiles | Reusable objects, bloating, correctness |
| Test/doc generation | Run `cargo test` and `cargo doc` | Additional disk growth |
| Low-space environment | Work under a controlled quota | Safe failure, correct error messaging |
| Hardware sensitivity | HDD, SSD, USB flash, tmpfs where appropriate | I/O budget, write amplification, latency |

Record the Rust/Cargo commit, host OS, filesystem, target triple, processor, RAM, storage type, linker, `RUSTFLAGS`, features, compiler profile and package lockfile. Controlled environmental changes are essential for reproducibility.

Suggested benchmark repositories: **serde** (small), **Tokio** (async), **Cargo** (complex), **Bevy** (generics + large workspaces), **Servo** (very large). Benchmarks on user-owned projects must be opt-in and must never leak private source code or absolute paths.

### Metric definitions

- **Logical final size** = sum of file lengths in the measured directory.
- **Allocated-byte estimate** = OS-reported block occupancy, accounting for repeat inode identities on Unix; may overstate physical consumption on copy-on-write filesystems.
- **Duplicate-content candidate** = distinct files whose bytes were read and verified equal. This does **not** prove deduplication is safe for Cargo.
- **Peak transient storage** = highest used storage during the entire build (not measured in v0.3).
- **Storage savings (%)** = `(baseline - candidate) / baseline` on identical test inputs and equivalent build results.
- **Speed gain (%)** = `(baseline_time - candidate_time) / baseline_time` under consistent experimental conditions.
- **Correctness** = identical expected functionality, compiler tests, reproducible artifact comparisons where applicable, and no silently missing invalidations.

## 5. Milestone sequence

### CRust 3.0 — Observatory (implemented in source)

- Recursive, symlink-safe logical size accounting.
- Linux/Unix block-allocation estimate with hardlink identity awareness.
- Snapshot capture and diff.
- Category breakdown and bounded largest-file tracking.
- Verified, opt-in duplicate-content candidates with an I/O budget.
- JSON output for external dashboards and CI integration.
- Unit/integration tests for representative edge cases.

**Release gate:** compile/test under current stable Rust on Linux, macOS and Windows; correct portability and filesystem behavior. No release gate has been passed here because Rust tooling was unavailable.

### CRust 3.1 — Budget advisory

- Show over-budget hotspots by category.
- Estimate how much is tied to incremental, debug, and duplicate-content artifacts.
- Accept a resource policy `--budget-gib` and explain *why* the build exceeds it.
- Add snapshot-series trends and CSV/JSON integration.

### CRust 3.2 — Experiment runner

- Standardized benchmark harness for cold, warm, small-edit, branch-switch scenarios.
- Track actual peak disk occupancy and build duration while running controlled Cargo workloads.
- Stable machine-readable metrics and statistical summaries (multiple runs).

### CRust 4.0 — Safe artifact lifecycle research

- Design **ownership-aware retention simulation** informed by Cargo's real fingerprint data.
- Model eviction policy: last access, regeneration cost, free-space pressure and compatibility identity.
- Explore compression ratio vs decompression cost in offline experiments.
- Propose validated API additions to Cargo. Avoid private build-dir mutations.

### CRust 5.0 — Compiler efficiency research

- Target specific rustc bottlenecks shown in `rustc-perf`, metadata and query profiling.
- Test cross-crate reuse in collaboration with ongoing upstream compiler projects.
- Compare LLVM and Cranelift where supported; measure *end-to-end* speed and generated code quality.
- Prefer patching upstream subsystems rather than building a permanently divergent compiler fork.

### CRust 6.0 — Integrated resource budgets (research vision)

- Configurable CPU, memory, storage and latency policies.
- Adaptive cache retention and scheduling inside a supported build graph.
- Transparent fallback when space is genuinely insufficient.
- Continuous performance-regression monitoring across toolchains and workloads.

## 6. Risk register

| Risk | Severity | Mitigation |
|---|---|---|
| Removing active build artifacts | Critical | No deletion in 3.0; future Cargo-coordinated ownership and locking |
| Incorrect cache reuse | Critical | Sound dependency/fingerprint tracking; upstream compiler test suite |
| Misleading savings claims | High | Verify content, distinguish logical from physical and safe reclaimable bytes |
| Hardware-dependent benchmark results | High | Run on multiple drives, report environment and error bars |
| Disk wear on USB devices | Medium | Keep large transient builds on an internal SSD; use USB as portable source/workspace |
| CLI memory overhead on huge trees | Medium | Avoid retaining file manifests except in snapshot mode; bounded largest list |
| Duplicate scanning time | Medium | Opt-in minimum size and I/O budget; expose incomplete results |
| Cargo internal layout change | High | Document heuristic categories; use public Cargo APIs when introduced |
| Upstream feature duplication | Medium | Coordinate with cargo/rustc goals and open issues |
| Scope creep into frontend/language design | High | Keep CRust's initial mission measurable and resource-oriented |

## 7. Project success criterion

A compelling first public result would be: **three different substantial Rust projects, identical correct outputs, independently reproducible benchmarks, and a material improvement in at least one resource metric without an unacceptable regression in the other metrics.**

A much stronger result would demonstrate that a 128 GiB-constrained development environment remains usable across many edits and branch switches with materially less manual cleanup than stock Cargo. The goal is not to claim magical universal compression; it is to improve the default experience where real data proves that is possible.
