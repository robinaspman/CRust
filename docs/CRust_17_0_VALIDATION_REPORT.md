# CRust 17.0 — Validation record

Date: 2026-12-02. Local authoring environment: Linux, Python 3.13, **no Cargo or rustc**.

## Executed tests

| Scope | Tests | Result |
|---|---:|---|
| Compiler surgeon catalogue | 18 | Passed |
| Ada contract gate | 32 | Passed |
| CRust benchmark engine | 32 | Passed |
| CRust pipeline | 18 | Passed |
| CRust 17 rustc wrapper and integration | 15 | Passed |
| MIT source downloader | 28 | Passed |
| **Total** | **143** | **All passed in isolated groups** |

- The new wrapper was executed against a simulated rustc and a simulated Cargo.
- Its exit-code preservation, instrumentation fail-closed behavior, redaction,
  trace parsing, and A/B evidence integration were tested.
- The complete single-process unittest discovery run timed out in this
  authoring environment. The test modules were therefore independently run;
  this report **does not claim the combined runner succeeded**.
- `python3 tools/check_package.py` passed (source and documentation structure).
- See release manifest for file-by-file SHA-256 integrity verification.

## Not executed here

- `cargo check`, `cargo build`, `cargo test` (Rust toolchain unavailable).
- Ada GNATprove mathematical proofs (Ada tooling unavailable).
- Real Cargo CI workflow (included, not executed here).
- Any measured compile-time improvements from compiler source modifications.
- Any safe bypass of downstream recompilation.

## Safety note

The compiler wrapper runs the actual `rustc` command unchanged and is
**diagnostic only**. Existing Cargo projects, caches and source trees are not
modified by the A/B trial tool. The wrapper *does* add process and I/O
measurement overhead and should be disabled for definitive timing benchmarks.
