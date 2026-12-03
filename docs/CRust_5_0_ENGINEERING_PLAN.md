# CRust 5.0 Engineering Plan — Intelligent Build Reuse Research

**Version:** 5.0, source release (December 1, 2026)

## Mission and stage boundary

The mission is to make Rust builds smaller and faster with less manual management of build resources. Version 5.0 is a **research instrument**, not a compiler optimizer. A correct incremental compilation system must preserve all Rust compilation semantics, including const evaluation, codegen flags, generics, trait resolution, inlining, procedural macro behavior, target triples, relevant environment variables and build-script inputs.

CRust 5.0 adds:

- An offline dependency-impact analysis based on actual Cargo `metadata` resolve edges.
- A trace of real Cargo `compiler-artifact` `fresh` values, emitted by Cargo rather than guessed from timestamps.
- A four-crate synthetic workspace and fixture metadata for reproducible experiments.
- 14 new test functions (11 unit and 3 CLI integration) in addition to the prior 17.

## Architecture

```mermaid
flowchart TD
  A[Cargo metadata JSON] --> B[CRust Impact]
  B --> C[Reverse dependencies by distance]
  D[Cargo compiler-artifact JSON] --> E[CRust Trace]
  E --> F[Built vs Fresh Counts]
  E --> G[Disk footprint and time]
  C --> H[Research evidence]
  F --> H
  G --> H
  H --> I[Future compiler-aware cache fingerprints]
  I --> J[Candidate Rust/Cargo upstream contributions]
```

## Important interpretation rules

1. **Potential impact is NOT actual rebuild.** Traversing the reverse dependency graph overestimates relevant changes. Build and dev dependencies are conservatively included.
2. **Actual rebuild is NOT necessary rebuild.** A `fresh=false` Cargo artifact shows compilation happened, not that it was semantically indispensable.
3. **A successful build is NOT a sound cache strategy.** A new reuse system needs proof/strong testing against invalid compiler state and diverse build configurations.
4. **No automatic deletion, hardlinking or modification** of Cargo-managed compilation artifacts in 5.0.
5. **No measured savings** are claimed until comparative workspaces and benchmarks are run.

## Engineering milestones

### Phase A — Measuring and validation (5.0, implemented as unverified source)

- [x] Cargo metadata parser with named package resolution and ambiguity checks.
- [x] Reverse dependency closure including direct and transitive dependents.
- [x] JSON and text output.
- [x] Cargo machine-message tracing with actual `fresh` flags.
- [x] New isolated trace build directory; repeat builds and explicitly guarded `--reuse` after source edits.
- [x] Minimal, dependency-free workspace fixture plus metadata fixture.
- [x] Source-level unit/integration tests and existing three-OS CI workflow (31 Rust tests declared).
- [ ] Execute `cargo test --all-targets` in a real Rust environment.
- [ ] Run controlled benchmarks and publish reproducible metrics.

### Phase B — Explain recompilation causes (proposed 5.1)

- Explain rebuilds by comparing saved Cargo fingerprints and stable compiler telemetry (where supported).
- Classify invalidation causes: source content, build flags, features, environment, toolchain, link inputs.
- Capture peak temporary disk usage and compiler RAM with portable measurement options.
- Implement opt-in snapshot replay across benchmark runs **without modifying source**.

### Phase C — Sound artifact reuse experiments (proposed 6.0)

- Investigate Rust's official Relink Don't Rebuild design rather than developing competing incompatible cache keys.
- Build equivalence tests: full rebuild vs selectively reused artifacts for a representative Rust corpus.
- Include correctness and reproducibility test matrices (platform, profile, compiler, features, build scripts, proc macros, `-Z` features).
- Evaluate whether savings exceed cache bookkeeping/validation overhead.
- Avoid claiming arbitrary fixed storage ceilings; surface explicit infeasibility.

### Phase D — Optimize storage and compilation together (future)

- Integrate measured safe cache eviction and deduplication policies.
- Explore compression where decompression overhead is acceptable.
- Add budget-aware retention strategies (128, 64, 32, 16, 10 GiB research targets for defined workloads).
- Coordinate accepted changes upstream through Rust/Cargo RFC and issue procedures.

## Suggested benchmark metrics

| Metric | Measurement | Why |
|---|---|---|
| Cold build time | Wall-clock; repeated trials | User onboarding/deploy cost |
| Warm no-change build | Cargo trace counts and wall-clock | Redundant work |
| Implementation-only edit | Rebuilt/fresh package events | Relink potential |
| Public API edit | Rebuilt/fresh events | Correct invalidation |
| Total target directory | Logical and allocated bytes | Storage budget |
| Peak temporary storage | OS sampler, not yet implemented | Actual hardware capacity |
| Compiler peak RAM | OS sampler, not yet implemented | Low-RAM accessibility |
| Output equivalence | Differential checks under fixed inputs | Prevent wrong-code optimizations |
| Energy | Optional power measurement | Hardware & operating cost |

## Official Rust points of contact

- Cargo external tools: https://doc.rust-lang.org/cargo/reference/external-tools.html
- Cargo metadata: https://doc.rust-lang.org/cargo/commands/cargo-metadata.html
- Relink Don't Rebuild: https://goals.rust-lang.org/2026/relink-dont-rebuild.html
- Target directory size reduction: https://goals.rust-lang.org/2026/target-dir-size.html
- Cargo cross-workspace cache: https://github.com/rust-lang/goals/issues/626

## Testing status

A structural/package validator can run without Rust. Cargo/rustc are not installed in the packaging environment, so Rust syntax checks, compilation, integration tests and performance claims **remain unverified**. The included GitHub Actions workflow is configured but its execution is not attested by this artifact.

## Packaging notes

Preserves CRust 4.0 commands and associated documentation. Adds `serde_json = "1"` for safe Cargo JSON parsing. The code targets Rust 1.75+ at the project level and must be validated against installed dependency MSRVs before stating a verified minimum supported Rust version. The project license remains unselected, intentionally.
