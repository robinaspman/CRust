# CRust 19.0 — Verification and release notes

**Date:** 2026-12-02

## Checks executed in the authoring environment

| Test suite | Tests | Result |
|---|---:|---|
| `test_compiler_surgeon.py` | 18 | Passed |
| `test_crust_ada_gate.py` | 32 | Passed |
| `test_crust_rdr_lab.py` (new) | 29 | Passed |
| `test_crust_rdr_readiness.py` | 19 | Passed |
| `test_crust_rustc_trace.py` | 15 | Passed |
| `test_crust_surgery_bench.py` | 32 | Passed |
| `test_crust_surgery_pipeline.py` | 18 | Passed |
| `test_crust_mit_fetch.py` | 28 | Passed |
| **Total** | **191** | **Passed in separate test groups** |

- `tools/check_package.py`: **passed**, including 19.0-specific source and safety markers.
- `python3 -m py_compile tools/crust_rdr_lab.py`: **passed**.
- New RDR lab simulated Cargo integration: **passed**. Eight generated case fixtures validated.
- Release archive integrity and SHA-256 manifest: performed in final packaging pass.

## Not executed here

- **No actual Rust compiler or Cargo toolchain was installed.** The genuine Cargo experiment matrix and Rust unit tests have not run here.
- GitHub Actions has been configured but no remote CI result was obtained.
- No rustc source code was modified, no native experimental public API hash was captured, and no artifact reuse was permitted.
- No benchmarked compiler speedup, reduced RAM footprint, disk reduction or formally verified compatibility was established.

## Safety boundaries

- Existing source and caches are never cleaned, patched or overwritten.
- All test workspaces are fully generated within new output directories.
- `cargo --offline --locked`, without registries or Git dependencies.
- Toolchain identity hashed; compiler output is not included in the exported evidence.
- Artifact byte hashes, signature matching and source differences are explicitly **not** considered proof of safe recompilation reuse.
- Retained disk usage is measured; **peak disk and peak RAM are not measured**.
