# CRust 15.0 — Validation Record

**Validation performed on December 2, 2026 in the authoring environment.**

- Python offline compiler-surgeon and Ada gate tests: **82 passed**.
- MIT-source-downloader regression tests: **28 passed**.
- CRust package structural checker: **passed**.
- Synthetic Ada gate fixture: **READY_FOR_REVIEW**, explicitly *not* real compilation evidence.
- Python source compiled with `py_compile`: **passed**.
- Release file hash verification and ZIP integrity: performed during packaging.

**Unverified:** Rust compilation and Rust tests (cargo/rustc unavailable),
Ada/SPARK proof (GNATprove unavailable), any actual compilation-speed, disk,
or RAM improvements, or externally supplied attestation authenticity.

**Security scope:** The `check` command reads JSON; `test-attest` runs Cargo
on isolated copies of developer-designated trusted Rust projects and can still
execute build scripts and proc macros. It is not a security sandbox.

**Licensing scope:** This CRust project does not yet include a top-level LICENSE
file. Third-party dependencies and their legal terms require independent review.
