# CRust 13.0 validation (2026-12-01)

- **29** research entries in machine-readable atlas.
- **44** of 84 master problem IDs have one or more research candidate mappings; this is *mapping*, not resolution.
- **18/18** new Python surgeon tests executed and passed locally.
- **28/28** preserved MIT source fetcher tests executed and passed locally.
- `tools/check_package.py`: structural verification passed with 84 preserved Rust test declarations.
- Archive/package SHA-256 verification will run during packaging.
- `rustc`, Cargo tests, and compiler speed/storage benchmarks remain **not run** (Rust toolchain unavailable).
- Live GitHub downloads and third-party source license verification remain untested.
- No compiler optimization or avoidance of recompilation has been implemented in 13.0.

---

# CRust 12.0 — Validation record

**Date:** 2026-12-01

| Test category | Result | Notes |
|---|---|---|
| Python source syntax | PASS | `py_compile` |
| MIT downloader offline suite | PASS | 28 unit/integration tests, including simulated network and tamper cases |
| CRust structural checks | PASS | All files, 84 Rust test declarations, Cargo manifest and fixture TOML parse |
| Downloader commands | PASS | `--all --list` and offline test command |
| Root problem inventory | PASS | Exactly 84 categorized research entries |
| Source archive integrity / package checks | PASS | Distribution ZIP CRC and SHA-256 generated at packaging |
| Actual GitHub source downloads | NOT RUN | Runtime environment has no network access |
| `cargo build` and `cargo test` | NOT RUN | Cargo/rustc unavailable |
| Rust benchmarks and runtime results | NOT RUN | No evidence of compiler speed or storage reduction claimed |

CRust 12.0 adds reproducible third-party source acquisition and auditing only. CRust itself does not yet have a LICENSE at the project root and is **not** automatically licensed merely because its third-party samples use MIT.
