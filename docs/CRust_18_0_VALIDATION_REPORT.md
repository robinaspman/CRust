# CRust 18.0 Validation Report

Date: **2026-12-02**

## Offline executable tests

All tests were run using Python 3.13 without Cargo/rustc installed in the
package-authoring environment. The old wrapper needed its original executable
permission restored after ZIP extraction; the final package preserves it.

| Test suite | Tests | Result |
|---|---:|---|
| `test_compiler_surgeon.py` | 18 | PASS |
| `test_crust_ada_gate.py` | 32 | PASS |
| `test_crust_rustc_trace.py` | 15 | PASS |
| `test_crust_surgery_bench.py` | 32 | PASS |
| `test_crust_surgery_pipeline.py` | 18 | PASS |
| **New** `test_crust_rdr_readiness.py` | **19** | **PASS** |
| MIT source downloader regression suite | 28 | PASS |
| **Total** | **162** | **PASS in individual suites** |

`python3 tools/check_package.py` also passed its structural checks.

## What these checks do NOT prove

- No Rust source was compiled in this authoring environment.
- GitHub Actions was authored but has not run here.
- No upstream `public_api_hash` was generated or verified.
- No measured Rust compilation speed, RAM, or disk savings are claimed.
- No modification to Cargo, rustc, or LLVM was made.
- Nothing in this release can authorize unsafe compilation reuse.

## Security and reproducibility

- Input trace files are read-only and validated against v17's bounded schema.
- Existing output directories are rejected; original source is not modified.
- Compiler probes have subprocess timeouts, retain no raw compiler output, and
  never enable the experimental compiler option.
- SHA-256 evidence digests are produced for captured trace data and the release
  manifest covers package files (not the manifest itself).
- Upstream compatibility status may change in a future Rust release.
