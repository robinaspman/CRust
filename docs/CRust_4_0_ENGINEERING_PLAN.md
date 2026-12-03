# CRust 4.0 Engineering Blueprint

**Date:** 2026-12-01  
**Release:** Source milestone 4.0 (`cargo-crust` v0.4.0)  
**Primary principle:** Measure before optimizing; preserve correctness and existing build files.

## Architecture

```mermaid
flowchart TD
  A[Cargo target/build dirs] --> B[CRust scan]
  B --> C[Snapshots + diff]
  B --> D[Budget advisor]
  B --> E[Byte verified duplicate analysis]
  F[Selected artifact file] --> G[Offline zstd lab]
  G --> H[Compressed size / time]
  G --> I[Decode + byte verification]
  J[Cargo project manifest] --> K[Isolated benchmark runner]
  K --> L[New isolated build-dir]
  K --> M[Cold-like and warm build timings]
  L --> B
  C --> N[Evidence for upstream Cargo/rustc fixes]
  D --> N
  H --> N
  I --> N
  M --> N
```

## Delivered source features

| Module | Responsibility | Mutates original build artifacts? |
|---|---|---|
| `scan.rs` | Directory size, allocation estimates, artifact categories, verified duplicates | No |
| `snapshot.rs` | Versioned path/size manifests, snapshots and diff | No (creates explicitly requested manifest) |
| `advisor.rs` | Rank affected storage categories against a user budget | No |
| `compression.rs` | Offline zstd compression/decompression timing and byte verification | No (creates short-lived temp files outside input tree) |
| `benchmark.rs` | Run Cargo builds in a NEW isolated output directory; measure time and storage | No to pre-existing build trees (Cargo itself builds into the new directory) |
| `main.rs` | CLI, JSON/text rendering, validation, exit codes | As above |

## What the experiments tell us

**Measured:** file-level compression ratio and total encode/decode wall time, cold-like and repeated Cargo build wall times, build directory logical bytes and Unix allocated-block estimates, before/after artifact growth, likely hotspots.

**Not measured:** peak RAM, CPU cycles, peak temporary disk occupancy, warm-cache hit rate, true filesystem physical usage with CoW sharing, guaranteed safe deletion, compression benefits in real Cargo workflows, correct incremental reattachment of compiled blocks.

## CRust improvements grounded in Rust architecture

1. **Artifact lifecycle:** Map individual Cargo build artifacts to their owning build units using upstream-supported metadata. Never infer ownership from filename alone.
2. **Rebuild minimization:** Test Rust's existing dep-graph/green query and Cargo fingerprint strategies before designing new hash models. Generics, const evaluation, macros, inline attributes, and codegen assumptions complicate sound reuse.
3. **Storage tiering:** Compare no compression, compression of idle artifacts, and regeneration instead of storage. Include decompression cost in warm builds and flash wear/write amplification.
4. **Budget-aware scheduling:** Build a simulated policy that assigns each eligible artifact regeneration cost, recent use and ownership; require Cargo-coordinated locking before any active-cache mutation.
5. **Compiler efficiency:** Identify regressions with rustc-perf or self-profile data. Prioritize reductions in redundant work with correctness tests over arbitrary compression ratios.

## 128 GiB research targets

The user's USB capacity motivates the research, but target size must be scoped to a **specified workload** rather than all possible Rust projects.

| Stage | Research target | Definition |
|---|---|---|
| Baseline | 128 GiB maximum reference | Real project, cargo build, test, doc and branch-switch cycles |
| Storage phase A | 64 GiB aspirational | Same workload, correct outputs and acceptable build-time regression |
| Storage phase B | 32 GiB aspirational | Cross-project duplication and cache retention evaluated |
| Storage phase C | 16 GiB aspirational | Efficient cache sharing and artifact compression where safe |
| Frontier | 10 GiB aspirational | Representative fixed benchmarks only, not universal guarantee |

Measure all four: **final disk size, peak transient disk size, wall time and peak RAM**. v4 directly measures only final size and wall time.

## Near-term development checklist

- [x] 3.0 observability, snapshots, duplicate verification, read-only accounting.
- [x] 4.0 budget advisor and actionable category breakdown.
- [x] 4.0 zstd file experiment (reversible with byte verification).
- [x] 4.0 isolated Cargo benchmark runner.
- [x] Cross-platform CI configuration.
- [ ] **Run `cargo test` and validate build on Linux, macOS and Windows.**
- [ ] Benchmark real projects (Serde, Tokio, Bevy, Cargo, Servo) on consistent hardware and toolchains.
- [ ] Integrate peak RSS + peak disk sampling without requiring elevated privileges.
- [ ] Model Cargo artifact ownership and build-unit lifetimes using public metadata.
- [ ] Gather original-project upstream design feedback before writing any invasive cache manager.
- [ ] Produce a measured experiment comparing default Cargo vs specific compression/caching variants.

## Guardrails

Build caches can contain files in use by concurrent compiler processes. Never delete or rewrite files in an active build-dir from a standalone scanner. Cargo is changing its layout and has ongoing cross-workspace-cache and cleanup proposals; avoid hardcoded assumptions about ownership and reuse.

Compression is *not automatically an optimization*: a compressed artifact may add CPU time, writes, memory and latency. Benchmark total workflow cost, not just archive size. A successful optimization requires reproducible evidence, compatibility with compiler correctness and no material regression in developer experience.

## Upstream references

- Cargo build cache: https://doc.rust-lang.org/cargo/reference/build-cache.html
- Cargo clean: https://doc.rust-lang.org/cargo/commands/cargo-clean.html
- Cargo cross-workspace cache: https://github.com/rust-lang/goals/issues/626
- Cargo artifact compression discussion: https://github.com/rust-lang/cargo/issues/16462
- rustc incremental compilation: https://rustc-dev-guide.rust-lang.org/queries/incremental-compilation.html
