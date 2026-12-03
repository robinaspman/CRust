# CRust 16.0 — Surgical Trial Pipeline

## Goal

Connect real Cargo compilation evidence, source-bound Cargo tests, and
Ada/SPARK-inspired acceptance contracts into one repeatable, *fail-closed*
experimental workflow. This is not a modified rustc or an alternative compiler.

## What's delivered

- `tools/crust_surgery_pipeline.py`: single `run`/`verify` CLI, standard-library-only Python.
- Refuses untrusted sources unless `--trusted-source` is provided.
- Rejects overlapping inputs/output, symlinked source entries, incompatible
  `Cargo.lock` files, invalid experiment counts, and existing output folders.
- Calls CRust's existing A/B benchmark with **isolated** per-variant, per-repeat
  Cargo target directories. Alternates measurement order across repetitions.
- Calls CRust's `test-attest` mechanism, running actual `cargo test --offline
  --locked` against fresh staged copies, with per-run timeouts.
- Uses `crust_ada_gate.verdict` for explicit speed, retained-disk, build,
  toolchain, and test-attestation contracts.
- Persists `policy.json`, `benchmark/evidence.json`, `tests/attestation.json`,
  `verdict.json`, `report.md`, and `evidence-chain.json` (SHA-256 inventory).
- `verify` rehashes stored artifacts and independently recomputes the Ada
  verdict. It **does not execute Cargo**.
- Existing benchmark gains a per-build timeout and stricter requirement that
  Cargo emits a `build-finished` success event.
- Cross-platform Python offline unit tests and a Linux GitHub Actions CI
  smoke test for the *real* Rust source fixture.

## Threat and trust model

1. Cargo build scripts, proc macros, and tests run arbitrary code. CRust's
   source-copy isolation is **not a security sandbox**. Only run trusted code.
2. Direct-child timeouts do not guarantee all spawned descendants are killed.
3. The tool does not delete user caches or rewrite user Cargo sources.
4. SHA-256 chain provides accidental alteration detection, not a signed
   authentication mechanism or external supply-chain attestation.
5. Source SHA-256 identifies bytes, **not an API compatibility signature**.
6. Cargo JSON events reveal rebuilt/fresh artifacts, but do not grant rights to
   reuse binaries whose inputs changed.
7. Budget contracts compare **retained logical bytes after builds**, not peak
   disk requirements and not RAM. There is **no hard storage quota**.
8. Compiling a candidate and passing its tests are not proof that its runtime
   behavior equals the baseline's runtime behavior.
9. The 5% cold-build target / 64 GiB retained target are *experimental
   thresholds*, not demonstrated performance results.

## Run with trusted local source trees

```bash
python3 tools/crust_surgery_pipeline.py run \
  --baseline /path/to/clean \
  --candidate /path/to/changed \
  --output /tmp/crust16-001 \
  --operation build --repeats 3 --jobs 2 \
  --build-timeout 600 --test-timeout 600 --trusted-source

python3 tools/crust_surgery_pipeline.py verify \
  --output /tmp/crust16-001 --json
```

The `run` command exits 0 **only** for `READY_FOR_REVIEW`, and exits 2 for
`REJECTED` or `INCOMPLETE`. This is NOT code acceptance, formal verification,
or authority to skip recompilation. The user must inspect the evidence and
must never treat a green contract as proof of safety.

The provided `examples/surgery-research/` project is intentionally minimal;
its two versions compute the same example result, and neither uses third-party
crates. That fixture is a test of the **pipeline**, not an optimization claim.

## Important upstream context

- Cargo emits structured `compiler-artifact`/`build-finished` records with
  `--message-format=json`: https://doc.rust-lang.org/cargo/reference/external-tools.html
- Cargo regards intermediate build artifacts as internal:
  https://doc.rust-lang.org/cargo/reference/build-cache.html
- Rust's proposed `Relink Don't Rebuild` needs compiler-derived safe interface
  fingerprints and Cargo integration:
  https://goals.rust-lang.org/2026/relink-dont-rebuild.html

## CRust 17 research directions

- Integrate first-party rustc public-interface evidence once stable/nightly
  interfaces become usable, with strict compiler-version checks.
- Measure peak target-directory usage using sample-based telemetry **without
  treating polling as a hard cap**.
- Extend runs across multiple hardware profiles, OS targets and dependency
  graphs. Publish raw measurements and comparisons, never universal claims.
- Investigate safe, upstream-compatible cache sharing and artifact eviction
  with explicit tests for build scripts, proc macros, const generics and
  inlining.
- Consider cryptographically signed provenance only if an actual trust root
  is defined; plain hash manifests do not authenticate the producer.

## Testing caveat

Python tests have been run in the release authoring environment. `cargo`
(`rustc`) was unavailable there, so real Rust build/test execution and the
GitHub Actions workflow remain **unverified** until run on a Rust-capable
machine or CI. The Ada SPARK reference also remains unproved without GNATprove.
