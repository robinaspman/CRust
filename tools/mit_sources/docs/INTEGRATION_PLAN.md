# CRust integration plan — MIT source research

## Goal

Compare existing CRust 11.0 storage and build-analysis performance against maintained MIT-eligible tools. Prefer upstream releases and Cargo dependencies; do not make a bespoke fork unless a benchmark demonstrates a meaningful engineering benefit.

## Recommended priority order

| Priority | Candidate | Test | Success metric | Integration route |
|---:|---|---|---|---|
| 1 | `PSeitz/lz4_flex` | Artifact compression roundtrip | Byte-exact output, bytes saved, CPU time, memory | Optional Cargo feature for compression research |
| 1 | `rayon-rs/rayon` | Hash and classify independent files | Wall time vs 1/2/4/8 threads, peak RSS | Optional parallel-scan feature |
| 1 | `BurntSushi/walkdir` | Scan 100K+ tiny files | Scan time, symlink safety, error accuracy | Replace only if scan remains correct |
| 1 | `sharkdp/hyperfine` | Repeated clean and warm builds | Median runtime, variance | External executable / CI tool, **not library** |
| 1 | `rust-lang/rustc-perf` | Compiler representative benchmarks | Time, memory, artifact size | Benchmark harness inspiration, **not library** |
| 2 | `serde-rs/serde` | Typed report serialization | Compatibility with existing JSON reports | Optional dependency alongside `serde_json` |
| 2 | `clap-rs/clap` | Structured CLI parsing | Behavior parity on all subcommands | Rewrite CLI with tests before switching |
| 2 | `tokio-rs/tracing` | Instrument build and scan phases | Diagnostic completeness + overhead | Opt-in or stable tracing subscriber |
| 2 | `criterion-rs/criterion.rs` | Compress/decompress microbenchmark | Statistical confidence and regression detection | Dev-dependency |
| 2 | `EmbarkStudios/cargo-deny` | Audit licensing and advisories | No unreviewed new licenses | CI tool |
| 3 | `EmbarkStudios/cargo-about` | Generate notices | Complete notices for release packages | Release/build pipeline |
| 3 | `Kobzol/cargo-wizard` | Compare Cargo profile options | Tradeoff curves, no correctness regressions | Reference tool, not bundled |
| 3 | `rust-lang/cargo` | Cache/fingerprint architecture | Reproducible, upstream-aligning research | Read-only reference |
| 3 | `tokio-rs/tokio` | Scale representative workload | Storage/runtime/compile growth | External benchmark target |

## Why not immediately vendor everything?

- Source ZIPs contain tests, CI files, documentation, sample assets, and sometimes third-party subcomponents. Those consume storage (the precise problem CRust seeks to solve).
- A Cargo dependency gives you published versions, lockfile resolution and standard auditing. A source snapshot gives you a research archive, **not** a review of every transitive dependency.
- `Cargo.toml` licensing and `LICENSE-MIT` files are useful but need per-file and dependency checking before copying code.
- Existing CRust 11.0 declares Rust 1.75 support, which may conflict with current versions of some candidates.
- Running arbitrary GitHub code, build scripts or macros carries security risks. Use disposable environments for trials.

## Before making an upstream integration PR

1. Check the upstream project's release/license, security advisories, maintenance and minimum Rust version.
2. Reproduce the baseline: cold / warm / small-change build time, storage bytes, RAM peak.
3. Benchmark the candidate on several workloads (small, medium, large).
4. Keep correctness tests, inspect failures, and preserve the original CRust behavior.
5. Report **both** wins and regressions. Real gains must exceed measurement noise.
6. Record upstream copyright notices and full dependency license reports.
7. Prefer small upstream contributions over maintaining a large permanent fork of third-party code.

## Suggested goals (hypotheses; NOT demonstrated results)

- ≥20% faster storage scanning on a representative 100K-file benchmark.
- ≥30% reduction in retained artifact bytes for compression-eligible samples **only if** decompression does not dominate build latency.
- Zero silent deletion of Cargo artifacts.
- Zero unsafe guesses about recompilation reuse.
- Reproducible peak storage and memory reports.

## Rust team / compiler caveat

Nothing in this MIT research download automatically alters `rustc`, the LLVM backend, public API hashes, the Cargo fingerprint protocol, or *Relink Don't Rebuild*. Compiler-level optimization must be implemented and correctness-tested separately, ideally upstream.

## Version 2.0 integration policy

Keep `sources.lock.json` from each benchmark run, including the CRust revision, rustc version, build profile, CPU/RAM environment and inputs. Use `--frozen --verify-extracted` when reproducing test data from a previously extracted checkout. Do not equate root MIT evidence with permission for every repository asset or dependency. Only integrate code after provenance, license scope, MSRV and benchmark wins are reviewed.
