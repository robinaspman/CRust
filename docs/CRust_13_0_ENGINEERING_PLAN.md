# CRust 13.0 — Compiler Surgeon Engineering Plan

**Released:** 1 December 2026. **Scope:** Cross-language compiler research integrated with CRust 12.0. **Implemented:** a machine-readable 29-candidate catalog, CLI, 84-problem crosswalk, offline tests and CI. **Not implemented:** compiler patch, distributed cache, live Rust binary reuse or language changes.

## Four surgical phases

| Phase | Deliverable | Entry gate | Safety rule |
|---|---|---|---|
| 0. Triage | Identify slowest rebuild, biggest artifact category and exact invalidation input | Existing CRust `trial`, `matrix`, `fingerprints`, rustdoc `api-probe` | Observational only |
| 1. Prototype | Implement one independent experimental cache/metering tool or reproducible fixture | Before/after measurements on ≥2 configurations | Clean-room data; no writes to normal Cargo caches |
| 2. Compiler integration | Upstream-aligned rustc interface hashes or Cargo action-key support | Rust compiler change tests and stable fallback | Only compiler can authorize semantic reuse |
| 3. Surgical release | Validated optimization with regressions documented | Multiplatform CI, compile-fail, unit/integration, rustc-perf, memory/disk/CPU | Safe fallback, explicit opt-in, upstream review |

## First concrete P0 targets

1. **GO-CACHE-EXPLAIN**: consume Cargo observations and report which inputs caused a rebuild.
2. **SWIFT-BUILD-TRACES**: combine timing and cache reports in one causal view, preserving uncertainty.
3. **CSHARP-INCREMENTAL-GENERATORS**: prototype a *declared-input*, cache-friendly generator on a disposable fixture.
4. **CPP-MODULE-INTERFACES / OCAML-COMPILED-INTERFACES**: compare compiler-derived interface validity across change classes, then coordinate with Relink Don't Rebuild.
5. **BAZEL-CAS-BUILD-ACTIONS / GO-SHARED-BUILD-CACHE**: immutable local cache experiments, strict action keys and poisoning tests.
6. **ADA-PREDICTABLE-RESOURCES**: advisory storage/RAM budgets, never delete live build artifacts by default.

## Three precise technical interfaces

- **Instrumentation adapter:** `cargo --timings`, JSON artifact messages, available Cargo fingerprint diagnostics (marked unstable), and `RUSTC_WRAPPER` for opt-in experiments.
- **Semantic compatibility layer:** Any skip/relink logic *requires verified rustc compiler information*, not public signatures or repository file hashes. Track compiler revision, target triple, flags, proc-macro/build script inputs, generics/inlining, codegen and link identity.
- **Storage subsystem:** Immutable content-addressed artifacts + policies for disk caps, reference reachability, lease/lock awareness, integrity and safe regeneration. Do not promise hard cap when outputs themselves exceed the budget.

## Benchmark scorecard

Record wall/CPU time, compiler and peak process RSS, peak and retained disk, artifact counts, cache hit rate, clean/warm/edit builds, result correctness, final binary size, toolchain/platform, and an uncertainty/variance measure. Compare against an unmodified rustc/Cargo baseline. Separate machine-specific results from general claims.

## Access and license restrictions

Reading public docs is not permission to copy source. CRust 12's MIT source fetcher remains distinct and does not transfer third-party source into CRust automatically. No root LICENSE has been selected: pick an explicit license before publication. Review license compatibility for each optional dependency or code transplant. Rust/Cargo/LLVM components are not necessarily MIT-only.

## Verification status

The new Python command-line tool can run offline tests in this environment. Rust compiler source/tests are preserved from CRust 12.0 and cannot be compiled in this authoring environment (no rustc/Cargo). Do not interpret catalog priority as compiler performance evidence.
