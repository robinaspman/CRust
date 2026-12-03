# CRust 11.0 upstream alignment

CRust 11.0 adds rustdoc-produced public-surface evidence, NOT rustc's internal public_api_hash. Rust issue [#158844](https://github.com/rust-lang/rust/issues/158844) documents the experimental RDR feature and its unresolved Cargo integration, hash correctness, and diagnostic span concerns. No cache invalidation or relink decisions are overridden.

# CRust 4.0 upstream alignment — December 2026

The project intentionally builds on existing Cargo/rustc work, and must avoid inventing its own incompatible cache semantics.

1. [Cargo official build cache](https://doc.rust-lang.org/cargo/reference/build-cache.html): separate final artifacts from intermediate artifacts; default layout is implementation-specific.
2. [Cargo clean](https://doc.rust-lang.org/cargo/commands/cargo-clean.html): supported cache cleanup operation. CRust does not reinvent its locking guarantees.
3. [Cargo cross-workspace caching goal](https://github.com/rust-lang/goals/issues/626): coordinating cross-project artifact sharing.
4. [Cargo compression proposal](https://github.com/rust-lang/cargo/issues/16462): consider CPU/decompression cost and GC effectiveness before introducing artifact compression.
5. [No safe concurrent build cache discussion](https://github.com/rust-lang/cargo/issues/16804): caution about multiple worktrees and lock/corruption risk.
6. [rustc incremental compilation](https://rustc-dev-guide.rust-lang.org/queries/incremental-compilation.html): query dependency tracking and reusing results.

**CRust's advantage should be independent, repeatable evidence** about storage cost, elapsed time and compression experiments. It is not safe to hard-link, overwrite, remove or reuse arbitrary `.rmeta`, `.rlib`, `.o` or fingerprint files based only on equal byte content.

## CRust 5.0 additions

7. [Relink Don't Rebuild](https://goals.rust-lang.org/2026/relink-dont-rebuild.html): Rust's official work explores ways to avoid downstream recompilation when an upstream edit doesn't invalidate codegen-relevant interfaces. CRust's graph analysis does **not** substitute for these soundness guarantees.
8. [Cargo metadata machine-readable dependency graph](https://doc.rust-lang.org/cargo/commands/cargo-metadata.html): CRust consumes the documented v1 format and conservatively traverses its reverse edges.
9. [Cargo external-tools compiler-artifact events](https://doc.rust-lang.org/cargo/reference/external-tools.html): `fresh=true` indicates Cargo reused a compiled artifact; it does not prove that other affected packages could have been reused.

**Priority for an upstream contribution:** establish repeatable measurements, compare with the current Relink Don't Rebuild prototype and target-directory-size goals, and consult Cargo/rustc maintainers before changing cache invalidation or artifact lifetimes.


## CRust 6.0 measurement alignment (2026-12-01)

The new `trial` command relies on Cargo's **documented** JSON `compiler-artifact` protocol and the stable `cargo metadata --format-version 1` package graph. Cargo 1.100 warned consumers not to treat internal target/build directory layouts as a stable interface; CRust uses Cargo's documented `--target-dir` argument for builds and only scans its own explicitly created directory for aggregate size. This is an observational workflow, not an alternative invalidation engine. The Rust Relink Don't Rebuild and target-directory-size goals are the appropriate upstream coordination points.

## CRust 7.0 compatibility research (2026-12-01)

CRust 7.0 adds a controlled comparison of five source-change types. The experiment is deliberately conservative: cargo and rustc make the rebuild decisions, and the result does not certify reuse safety. The relevant official tracking work is [Rust Relink Don't Rebuild #158844](https://github.com/rust-lang/rust/issues/158844), along with [query-level incremental compilation](https://rustc-dev-guide.rust-lang.org/queries/incremental-compilation-in-detail.html). CRust should take compatibility information from compiler-supported metadata, not derive an externally enforced dependency skip rule from public textual signatures. See `CRust_7_0_ENGINEERING_PLAN.md`.

## CRust 8.0 update (December 2026)

CRust 8.0 adds byte-exact compiler artifact observations, but deliberately does **not** substitute these observations for the compiler team's proposed public-interface hashes. Rust's **Relink Don't Rebuild** work is the relevant official path for safe downstream reuse. CRust should coordinate on experimental formats and upstream build-analysis needs instead of shipping silent rebuild suppression. See <https://goals.rust-lang.org/2026/relink-dont-rebuild.html> and <https://github.com/rust-lang/rust/issues/158844>.

## CRust 9.0 — Cargo fingerprint evidence (2026-12-01)

Official Cargo documentation of internal fingerprint tracking: <https://doc.rust-lang.org/stable/nightly-rustc/cargo/compiler/fingerprint/index.html>. Cargo fingerprints track local build inputs and dependency fingerprints, and can mark dependents dirty. This is a private implementation detail, **not** a stable analysis API and **not** the rustc-generated public-interface hash envisioned by Relink Don't Rebuild. CRust 9.0 may read these files for diagnostic experiments but must never write to them or take over cache invalidation. The 2026 Rust goal for safe reuse remains <https://goals.rust-lang.org/2026/relink-dont-rebuild.html>.


## CRust 10.0 — Distinguishing compiler hashes from Cargo freshness (2026-12-01)

`cargo crust interface` intentionally uses a distinct hypothetical input schema from Cargo's `.fingerprint` records. The official RDR proposal <https://goals.rust-lang.org/2026/relink-dont-rebuild.html> calls for compiler-derived interface information; its implementation and soundness tests remain upstream's responsibility. The tracking issue is <https://github.com/rust-lang/rust/issues/158844>. As of this package, CRust has not implemented an adapter to the experimental rustc hash format. `cargo crust rebuild-log` follows Cargo's documented fingerprint diagnostic guidance <https://doc.rust-lang.org/stable/cargo/faq.html>, while treating log text as explicitly unstable.
