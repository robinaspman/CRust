# CRust 11.0 — Real Compiler-Generated Public Surface Evidence

**Status:** Implemented research source; build/tests not executed in this authoring environment. No compiler speedup is claimed.

## Why this milestone

CRust 10.0 compares *user-supplied, unauthenticated* interface manifests. CRust 11.0 adds evidence produced by **nightly rustdoc on a real, disposable Rust workspace**. The resulting reports are useful for investigating whether a modified implementation changed its documented public API. They cannot establish binary compatibility.

## Two new commands

**Compare existing rustdoc JSON exports:**

```bash
cargo run -- rustdoc-diff --before before.json --after after.json --json
```

**Produce two real nightly rustdoc exports from an isolated demonstration project:**

```bash
rustup toolchain install nightly
cargo test --all-targets
cargo run -- api-probe --output /tmp/crust-api-const-01 --scenario public-const --json
cargo run -- api-probe --output /tmp/crust-api-body-01 --scenario private-equivalent --json
```

`api-probe` creates a **new output directory** with a controlled four-crate workspace, asks Cargo to generate JSON for the core crate, edits only the disposable copy, generates JSON again, and writes:

- `before-rustdoc.json` and `after-rustdoc.json` — actual nightly-rustdoc output.
- `report.json` and `report.md` — results and explicit warnings.
- `workspace/` and `cargo-build/` — disposable source and cache owned by the probe.

The command refuses an existing output directory. It only uses the bundled demonstration workspace. It invokes Cargo with `--offline`, which prevents dependency downloads during experiments. **Cargo build scripts can execute code in general**, but the bundled fixture contains none; user-supplied projects are not run by this command.

## What the public-surface analyzer compares

1. `format_version`, compilation `target`, and crate name must match.
2. Only Rustdoc entries with `crate_id=0` are treated as local crate items.
3. Public paths, item kinds, and available normalized `inner` item descriptors are compared.
4. Editorial fields such as spans, rendered docs, and links are ignored; attributes are retained because attributes can affect compatibility.
5. Missing item details are **unknown**, never evidence of safe reuse.
6. Outputs are sorted deterministically and truncated to the first 80 changed paths per category for console reports.
7. Input files are capped at 128 MiB. No build artifacts are removed or modified.

Rustdoc IDs are opaque and can change between runs. This heuristic may have false positives and false negatives. The extracted paths do **not** capture all compiler-visible facts, including codegen behavior of inline definitions, trait-resolution subtleties, private metadata, symbol names, cross-crate monomorphization, and ABI considerations.

## Upstream dependencies and constraints

- [Official `cargo rustdoc` JSON format](https://doc.rust-lang.org/nightly/cargo/commands/cargo-rustdoc.html): requires nightly and `-Z unstable-options`.
- [Rustdoc JSON data model](https://doc.rust-lang.org/nightly/nightly-rustc/rustdoc_json_types/struct.Crate.html): `index`, `paths`, target and format version are compiler-produced.
- [Rust issue #158844 — Relink Don't Rebuild](https://github.com/rust-lang/rust/issues/158844): `public_api_hash` remains unstable; the tracking issue identifies unresolved Cargo integration, metadata reachability, symbol stability, diagnostic spans and correct hashing.

### Strict boundary

**CRust is NOT yet compiling faster, NOT changing Cargo fingerprint decisions, NOT reusing generated binaries, and NOT exposing rustc's internal `public_api_hash`.** Rustdoc's documentation view is only a research signal.

## Tests and verification

- 10 new focused unit tests in `src/rustdoc_api.rs`.
- 2 new CLI integration tests in `tests/cli_smoke.rs`.
- Fixture tests covering unchanged exports, signature differences, path additions, private-data rejection, schema mismatch, unknown fields, numeric Rustdoc IDs, and refusal to overwrite.
- GitHub Actions stable cross-platform CI plus a nightly Linux job exercising the actual `api-probe` against a real compiler. **CI workflows are provided, not executed here.**

## CRust 12.0 research (not implemented)

1. Investigate using the actual compiler's unstable public API hash (where available), with precise compiler-version gating and no cache manipulation.
2. Add per-crate dependency-edge evidence from a controlled workspace.
3. Measure the correlation between rustdoc surface changes, rustc public hashes, Cargo fingerprints, and actual recompilation in the matrix.
4. Seek upstream feedback before adding any option that skips compiler work.
5. Measure wall time and peak RAM/storage and include regression budgets.

**Success criterion:** demonstrate, on controlled reproducible builds, which changes produce distinct compiler evidence and why, before making any claim that a downstream build can be safely skipped.
