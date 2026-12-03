# CRust 10.0 — Compiler boundary evidence experiment

**Status:** Conservative input-contract prototype. No compiler modification, no relink decision, no artifact rewriting.

## Why this exists

Rust's upstream [Relink Don't Rebuild](https://goals.rust-lang.org/2026/relink-dont-rebuild.html) aims to make the compiler track whether a crate's public interface has changed. Cargo's current `.fingerprint` files are *build freshness records*, not a substitute for rustc's proposed interface digest. CRust 10.0 introduces a **separate, documented evidence format** that a future, independently reviewed rustc/RDR adapter could populate.

The included JSON files are **synthetic fixtures** for testing this format. They are **not genuine compiler-generated public-interface hashes**.

## Try the offline prototype

```bash
cargo test --all-targets
cargo run -- interface \
  --before tests/fixtures/interface/before.json \
  --after tests/fixtures/interface/after-same.json --json
cargo run -- interface \
  --before tests/fixtures/interface/before.json \
  --after tests/fixtures/interface/after-api-change.json --json
cargo run -- interface \
  --before tests/fixtures/interface/before.json \
  --after tests/fixtures/interface/after-toolchain-change.json --json
```

### Required fields

| Field | Description |
|---|---|
| `schema_version` / `kind` | CRust schema marker; must be `1` / `crust_experimental_interface_evidence` |
| `provider` | Self-declared source label, **not an attestation** |
| `subject` | Identifies the crate |
| `rustc_commit` | 40 hex characters, compiler revision |
| `target` | Full compilation target triple |
| `profile_digest` | `sha256:` digest of normalized profile inputs |
| `features_cfg_digest` | Digest of active features and cfg inputs |
| `dependency_context_digest` | Digest of relevant dependency context |
| `codegen_digest` | Digest of code-generation, linkage and optimization flags |
| `public_interface_digest` | **Experimental** rustc-generated interface digest, if an appropriate source exists |

CRust **does not currently have an adapter** that constructs or verifies these values. User-supplied values are untrusted. Equality is a research filter only. It never means it is safe to reuse downstream binaries.

## Comparison results

- `incomparable_context`: provider or relevant build context changed. No compatibility inference.
- `reported_interface_changed`: reported public-interface hashes differ. Normal rebuild behavior remains.
- `research_candidate_only`: all reported inputs match. Still **not** authorized for relinking or cache reuse; correctness must be established by upstream compiler integration and testing.

`reuse_authorized` and `evidence_authenticated` are **always false** in CRust 10.0.

## Rebuild logs

To collect Cargo's best-effort fingerprint log (syntax can vary by Cargo release):

```bash
CARGO_LOG=cargo::compiler::fingerprint=info cargo build 2> /tmp/cargo-fingerprint.log
cargo run -- rebuild-log --log /tmp/cargo-fingerprint.log --json
```

The analyzer counts and classifies likely dirty/fresh fingerprint log lines. It **does not export raw log messages or local file paths**, and does not infer a crate rebuild count from log-line counts. For actual artifact events, use CRust's existing `trace` command.

## Upstream integration plan

1. Reproduce the five controlled changes with pinned nightly, release/target/flags, and the upstream RDR branch.
2. Obtain public-interface hashes via an **actual, reviewed rustc implementation**, rather than source parsing or Cargo `.fingerprint` guesses.
3. Normalize and document the full environment; investigate inline functions, generics, constants, proc macros, traits, build scripts and LTO.
4. Extend the adapter to include authenticated provenance and round-trip tests.
5. Measure correctness, cache size, CPU, peak disk usage and elapsed time. Only let rustc/Cargo approve compiler-level skipping when upstream has safe logic.
