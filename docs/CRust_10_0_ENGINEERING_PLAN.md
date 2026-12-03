# CRust 10.0 — Compiler Boundary Evidence & Rebuild Diagnostics

**Release date:** 2026-12-01  
**Cargo package:** `cargo-crust` `1.0.0`  
**Status:** Source implementation and tests authored; Rust compilation and runtime validation remain pending.

## 1. The engineering problem

CRust 6–9 established a pipeline of controlled Cargo rebuild experiments, compiler artifact byte comparisons, and internal Cargo `.fingerprint` record comparisons. Those observations cannot show that a downstream crate is ABI-compatible with a modified dependency. A `.fingerprint` hash is a Cargo *freshness* check, not a rustc public-interface guarantee.

Rust's upstream **Relink Don't Rebuild** (RDR) research proposes compiler-generated public-interface hashes to avoid unnecessary downstream recompilation. CRust 10.0 makes this distinction explicit in a machine-readable experimental contract, so future work does not accidentally use the wrong hash.

Upstream sources:
- <https://goals.rust-lang.org/2026/relink-dont-rebuild.html>
- <https://github.com/rust-lang/rust/issues/158844>
- <https://doc.rust-lang.org/stable/nightly-rustc/cargo/compiler/fingerprint/index.html>
- <https://doc.rust-lang.org/stable/cargo/faq.html>

## 2. New actual source capabilities

### `cargo crust interface`

```
cargo crust interface --before tests/fixtures/interface/before.json \
  --after tests/fixtures/interface/after-same.json --json
```

Performs strict schema validation and a comparison across **seven** declared compatibility context fields: crate identity, rustc commit, target, profile, feature/cfg inputs, dependency context, and code generation. It separately compares the *reported* public-interface digest.

**Every outcome retains `reuse_authorized=false` and `evidence_authenticated=false`.** Even matching hashes are classified only as `research_candidate_only`. This intentionally prevents source-level fingerprint heuristics from masquerading as compiler verification.

The fixture hashes are synthetic and are **not obtained from rustc**. A provider label cannot be trusted or independently attested. CRust 10.0 does not validate whether the compiler's interface hash is complete or whether any actual backend supports reuse.

### `cargo crust rebuild-log`

```
CARGO_LOG=cargo::compiler::fingerprint=info cargo build 2> /tmp/cargo-fingerprint.log
cargo crust rebuild-log --log /tmp/cargo-fingerprint.log --json
```

Provides a strictly read-only diagnostic summary of best-effort Cargo fingerprint trace lines. The analyzer:

- limits inputs to 32 MiB,
- counts fingerprint-related text lines, possible dirty/stale indicators, and possible freshness indicators,
- groups probable reasons into coarse categories (dependency, build script, compiler, profile, source, environment, flags, and cfg),
- intentionally does **not** export raw paths, source text, or complete log lines,
- never claims that those counts equal crate build events.

Actual rebuild counts are still gathered from the existing documented JSON `compiler-artifact` protocol through `cargo crust trace`.

## 3. Safety model and known limitations

- **No cache mutation:** Never write into a user's target directory, `.fingerprint` records, `.rmeta` artifacts, or binaries.
- **No unsupported skip:** CRust 10.0 does not emit a compiler flag, linker option or Cargo invocation that prevents a rebuild.
- **Untrusted evidence:** Hashes supplied as JSON can be fabricated. SHA-256-formatted strings provide *format validation*, not integrity/authentication.
- **Incomplete contexts:** Feature unification, proc-macro expansion, linking, build scripts, target flags, crate metadata and compiler-internal invariants must be analyzed by upstream before reuse is safe.
- **Compiler/toolchain identity:** A changed rustc commit prevents a positive research classification. More context fields may be needed in practice.
- **Unstable log format:** Cargo's logging module paths and human-readable text can change; this tool is deliberately heuristic.
- **Resource control:** Existing bounded evidence capture from 8–9 remains unchanged. Interface JSON inputs are limited to 1 MiB; log inputs to 32 MiB.
- **AI-assisted changes:** Coordinate with the Rust project on the current upstream contribution policy before submitting generated patches.

## 4. Evolution roadmap — from evidence to real optimization

### Stage A — Validation on a real Rust machine
1. Run `cargo test --all-targets` on Linux, macOS and Windows.
2. Fix any compiler errors; pin/reproduce the toolchain.
3. Run the five-way `matrix` against at least three rustc versions.
4. Capture actual Cargo fingerprint logs and validate the diagnostics categories.

### Stage B — Official compiler interface digest adapter
1. Study the upstream RDR implementation and tracking issue.
2. Consume a **real compiler-derived**, reviewed public-interface hash from a pinned nightly toolchain.
3. Define an explicit trust/provenance story; do not assume that a labeled JSON hash is authentic.
4. Add change cases for LTO, generics/monomorphization, public consts, `#[inline]`, trait coherence and macros.

### Stage C — Compiler-authorized compilation reuse
1. Compare RDR's own reference output on private implementation changes.
2. Use rustc/Cargo's official mechanism to make rebuild/relink decisions, not a wrapper that silently overrides them.
3. Maintain byte-for-byte regression baselines where possible and execute runtime/ABI correctness tests.
4. Collect cold/warm/edit wall time, peak RSS, CPU time, peak disk occupancy and final target size.

### Stage D — Resource constraints
1. Connect the proven RDR reuse behavior to CRust's budget advisor and compression experiments.
2. Explore deduplicated and compressed artifacts in a **CRust-owned** separate cache, with measured read/write amplification.
3. Optimize for Pareto improvements: smaller storage **and** faster builds with bounded RAM.
4. Propose successful small, reviewed upstream patches rather than a perpetual divergence from Cargo/rustc.

## 5. Metrics required before making optimization claims

| Metric | Baseline | Expected after proposed change | Evidence status |
|---|---|---|---|
| Rebuilt dependent crates after private edit | To measure | Lower | Not yet measured |
| Cold build time | To measure | Not worse | Not yet measured |
| Warm edit rebuild time | To measure | Lower | Not yet measured |
| Peak build RAM | To measure | Flat or lower | Not yet measured |
| Peak disk size | To measure | Flat or lower | Not yet measured |
| Final disk footprint | To measure | Lower | Not yet measured |
| Runtime and codegen correctness | Full test suite | Identical behavior | Not yet demonstrated |

**CRust 10.0 is a stronger research instrument, not a compiler fork or a proven compilation accelerator.**
