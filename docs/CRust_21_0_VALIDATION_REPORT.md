# CRust 21.0 — Validation report

**Release:** 21.0 (Network Surgery research prototype)

## Checks completed in the authoring environment

- Source tree copied forward from the CRust 20.0 upgrade kit.
- `python3 tools/check_package.py` — PASS (inherited Rust source and project structure).
- `python3 -m unittest discover -s tools/mit_sources/tests -q` — **28 PASS**.
- Inherited `tools/tests/test_*.py` modules executed individually:
  - compiler_surgeon: 18 PASS
  - Ada gate: 32 PASS
  - public hash bridge: 36 PASS
  - RDR edge-case lab: 29 PASS
  - RDR readiness: 19 PASS
  - rustc tracing wrapper: 15 PASS
  - surgery benchmarking: 32 PASS
  - surgery pipeline: 18 PASS
- New `test_crust_network.py`: **17 PASS, 1 SKIPPED** (the skipped test requires a built real `reqwest` helper).
- **Total: 244 passing Python tests and one conditional skip**, across independently executed groups.
- Network checks performed real local HTTP transfers only; no external source code was downloaded.
- Release file digests and ZIP integrity verified after creation.

## Explicitly not verified

- Compilation or tests of the new Rust `reqwest` helper (no local Cargo or rustc).
- Rust compilation and the inherited Rust test cases.
- Execution of GitHub Actions / remote CI workflows.
- Live GitHub, cURL, urlx, rsurl or remote sccache integration.
- Production network throughput or any measured speed/space improvement.
- Security properties of arbitrary third-party network adapters.

## Release safety constraints

- Default transport makes no outgoing requests except to an explicitly approved host.
- For tests only, loopback HTTP can be enabled explicitly.
- Exact expected SHA-256, streaming max bytes, no redirects and no overwrite.
- Existing Cargo caches, rustc flags and compiler outputs are not changed.
- The network experiment does not authorize or implement remote binary reuse.
- Source release does not include transitive `Cargo.lock` for the experimental
  helper; run Cargo to generate and review one before reproducible comparisons.

**Status:** Python research layer verified, Rust network helper awaiting toolchain CI validation.
