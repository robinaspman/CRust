# CRust 22.0 — Validation Report

**Release:** 22.0 — Distributed Artifact Intelligence  
**Date:** 2026-12-02

## Verified in authoring environment

- Carried forward CRust 21.0 project, source and previous research documents.
- `python3 tools/check_package.py` — PASS (inherited Rust source structure and CLI markers).
- New `test_crust_artifact_cache.py` — **26 PASS**, including SHA-256 deduplication, corruption rejection, immutable records, context mismatch refusal, CLI roundtrip, and a real localhost HTTP transfer.
- Inherited Python test suites, executed in separate groups: **244 PASS**, **1 SKIPPED** (optional real Rust reqwest helper not built).
- **Total: 270 Python tests passed, 1 conditional skip.**
- Some older combined-suite runs exceeded the command execution limit; the six fake-Cargo integration cases and twelve preflight cases passed when run as separate test classes.
- All external networking tests used the in-process loopback HTTP server; no real Internet download was made.
- Package structure, release file hashes and ZIP integrity checked after final packaging.

## Not verified

- No local `cargo` or `rustc` is available. The Rust sources and optional reqwest client have **not** been compiled or run here.
- Ada GNATprove proofs were not executed here.
- GitHub Actions CI configuration is included but **was not executed**.
- No production remote server or authenticated uploads; no real compiler-derived artifact compatibility proof.
- No speed, bandwidth, disk-usage, or compiler-memory improvement was benchmarked or demonstrated.

## What the tests do and do not establish

The tests establish consistency and rejection behavior of the **Python research cache**, not the safety of using objects as rustc/Cargo compiled artifacts. Caller-provided build-context records are not a complete or compiler-authenticated description of all compilation inputs. `put`, `get`, `verify` and `fetch` are not hooked into the active Cargo build directory. No compilation or dependency rebuild is skipped.

## Risk notes

A remote blob's SHA-256 provides integrity against its supplied digest, **not provenance or trust**. Compiled artifacts may be unsafe even when their bytes and caller-asserted cache keys match. The local store is intended for a trusted user in an isolated research environment, not for untrusted multi-tenant build services. Refer to the engineering plan for assumptions, limitations, and upstream integration work.
