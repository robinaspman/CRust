# CRust 18.0 — Relink Don't Rebuild Readiness and Trace Evidence

**Status (2026-12-02): experimental observability; NOT an optimizing Rust compiler.**

## Why this milestone exists

CRust 17 records real `rustc` calls via `RUSTC_WRAPPER`, but it does not know
which calls might be avoidable. The Rust compiler team's **Relink Don't Rebuild**
(RDR) research proposes compiler-generated public API hashes that can help Cargo
avoid rebuilding downstream crates when changes do not affect the usable
compiler interface. Simple surface signatures, rustdoc JSON, Cargo cache
fingerprints and byte-identical `.rmeta` artifacts **are not interchangeable**
with those upstream compiler-derived hashes.

Official research status checked **2026-12-02**:

- 2026 accepted goal: https://goals.rust-lang.org/2026/relink-dont-rebuild.html
- Tracking issue (experimental `public_api_hash`): https://github.com/rust-lang/rust/issues/158844
- Draft reference implementation (still under review): https://github.com/rust-lang/rust/pull/156940
- Cargo downstream rebuild issue: https://github.com/rust-lang/cargo/issues/14604
- Stable Cargo wrapper API: https://doc.rust-lang.org/cargo/reference/environment-variables.html

The *draft* rustc implementation advertises `-Z public-api-hash` and documents
an experimental `-Z ls=public_hash` inspection facility. Neither is assumed to
be available on an installed stable or nightly toolchain. **This release does
not invoke either flag**; it only probes `rustc -Z help` for availability.

## CRust 18 additions

### (1) Compiler capability probe

```sh
python3 tools/crust_rdr_readiness.py probe --rustc rustc --json
```

Only calls `rustc --version --verbose` and `rustc -Z help` with a timeout. Returns
`EXPERIMENTAL_FLAG_ADVERTISED`, `NOT_ADVERTISED`, or `UNAVAILABLE`. It hashes the
version output rather than saving potentially sensitive compiler data. A flag
being advertised is **not proof** of feature correctness or Cargo integration.

### (2) Compare real rustc traces from existing CRust 17+ builds

```sh
python3 tools/crust_rdr_readiness.py compare \
  --before /tmp/crust18-ab/runs/01-baseline/rustc-traces-cold \
  --after  /tmp/crust18-ab/runs/01-candidate/rustc-traces-cold \
  --output /tmp/crust18-rdr-report --json
```

Produces `comparison.json` and `report.md` in an **unoccupied, new** directory:

- Actual rustc calls and probe invocations in each trace.
- Per hashed crate name/type compiler-call counts and summed process times.
- SHA-256 digests of the exact trace file sets used in each report.
- Hotspots ranked by observed compiler execution time.
- Explicit false values for `public_api_hashes_observed`,
  `downstream_rebuild_necessity_proven`, and `recompilation_reuse_authorized`.

**Important:** Summing overlapping compiler-process elapsed durations is not
build wall-clock time. Crate names are not unique Cargo compilation units.
Compiler versions, compilation flags, CPU utilization, build modes and target
triples are not part of CRust 17 trace events. This report is a *diagnostic*
comparison; use CRust's 14/16 A/B benchmarking for proper end-to-end timing.

### (3) End-to-end CI research fixture

`.github/workflows/rdr-readiness.yml` runs Python regression tests, Rust tests,
a small real Cargo A/B comparison using the existing fixture, and then the new
read-only RDR comparison command. This requires a Linux CI runner with Rust.
It does not set special `RUSTFLAGS`, patch `rustc`, run arbitrary repositories,
or skip downstream compilation.

## Critical safety and correctness constraints

1. No cache invalidation bypass, artifact rewriting, `cargo clean`, or deletion.
2. No inference that an unchanged function signature or rustdoc API means reuse.
3. Recorded `rustc` invocations can collide by crate *name* if two separate
   packages share that name; do not infer unique package IDs.
4. Feature probe only checks advertised options; upstream hashes require an
   experimentally enabled compiler and correct metadata dependency accounting.
5. Source projects must be **trusted** before invoking Cargo, since build scripts
   and procedural macros execute arbitrary code.
6. A report's SHA-256 check detects later changes; it does not cryptographically
   attest to the true origin of its input traces.

## Next technical research: compiler-backed compatibility evidence

When upstream's experimental compiler hash and Cargo handshake become available
on a documented toolchain, add an opt-in adapter that:

1. Captures compiler version, target, key codegen options, crate identity and
   both compiler-generated public/private interface signals.
2. Compares hashes only within the exact compiler/configuration compatibility
   domain; classifies missing hashes as `UNKNOWN`, never `UNCHANGED`.
3. Tests non-inline implementation edits, inline bodies, generic MIR,
   constants, macros, trait impls, `cfg`, spans/debug-info, and codegen changes.
4. Uses **Cargo/rustc** to make every reuse decision, followed by full correctness
   and differential build tests.
5. Benchmarks storage, peak RAM, total wall time and median incremental build
   duration, including overhead of generating public hashes.

CRust can contribute source-level observability and test case coverage upstream;
it must not invent its own substitute correctness contract from text diffs.
