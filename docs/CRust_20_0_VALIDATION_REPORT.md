# CRust 20.0 — Validation Report

**Date:** December 2, 2026  
**Scope:** Python-only offline regression suites and package structure.  
**Runtime:** Python 3.13.5; no cargo or rustc executable installed in authoring environment.

## Offline regression results

| Python test module | Tests | Result |
|---|---:|---|
| `test_crust_public_hash_bridge.py` | 36 | Passed |
| `test_compiler_surgeon.py` | 18 | Passed |
| `test_crust_ada_gate.py` | 32 | Passed |
| `test_crust_rdr_lab.py` | 29 | Passed |
| `test_crust_rdr_readiness.py` | 19 | Passed |
| `test_crust_rustc_trace.py` | 15 | Passed |
| `test_crust_surgery_bench.py` | 32 | Passed |
| `test_crust_surgery_pipeline.py` | 18 | Passed |
| `tools/mit_sources/tests/` | 28 | Passed |
| **Total** | **227** | **Passed in separate test processes** |

Tests for the public-hash bridge simulate the compiler's inspection output. They **do not** establish that the real unstable `-Zls=public_hash` interface is available or returns the simulated format.

### Additional checks

- `python3 tools/check_package.py` — passed; confirms 84 Rust test declarations are present, not executed.
- `python3 tools/verify_release.py` — run after final checksum manifest generation; package verified.
- ZIP integrity and file hashes — validated at release packaging.
- Earlier inherited execution mode issue on compiler wrapper — executable permission preserved in this release ZIP.

## Explicitly not verified

- `cargo build`, `cargo test` and the Rust CI workflow.
- Real nightly or custom rustc `public_api_hash` output compatibility.
- Ada/SPARK formal proofs or GNATprove.
- Reduced compiler time, CPU, peak RAM, total build storage, or artifact counts.
- Ability to skip recompilation or relink without rebuilding.
- Public GitHub upload or Rust community acceptance.

This is a research-instrumentation release. Actual Rust compiler integration remains a future milestone.
