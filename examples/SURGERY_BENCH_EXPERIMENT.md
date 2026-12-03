# CRust 14.0 — Your first compiler-surgery experiment

## Objective

Measure whether an optimization *actually* improves cold and warm Cargo builds, with retained disk consumption. The goal is to **reject bad ideas early** and find which of the 29 cross-language techniques deserves compiler-level engineering.

## Set up

1. Obtain a trusted Rust workspace containing `Cargo.toml` and `Cargo.lock`.
2. Make a separate copy; modify exactly one relevant behavior or compiler option in that copy, carefully documenting the difference.
3. Run on a machine with `cargo` and `rustc` installed. An isolated build target will be created for each sample; existing caches remain untouched.

```bash
python3 tools/crust_surgery_bench.py bench \
  --baseline ~/rust-experiments/rust-original \
  --candidate ~/rust-experiments/rust-surgical \
  --candidate-id GO-CACHE-EXPLAIN \
  --operation build \
  --output /tmp/crust-experiment-01 \
  --repeats 3
```

**Default:** offline, locked dependency graph. If required dependencies are not already cached, explicitly opt in to network access with `--allow-network` (this reduces isolation and reproducibility).

Review:

```bash
cat /tmp/crust-experiment-01/report.md
python3 tools/crust_surgery_bench.py compare \
  --evidence /tmp/crust-experiment-01/evidence.json --json
```

To compile tests without running them, set `--operation test`. To check types without generating a full binary, set `--operation check`. Always compare the **same operation** between baseline and candidate.

## Classifications

| Classification | Meaning |
|---|---|
| `CANDIDATE_FOR_REVIEW` | Measured improvement exceeds configured threshold; **not** proof of correctness or universal speedup |
| `REGRESSION_OR_TRADEOFF` | Slower build or greater disk/warm-build regression beyond threshold |
| `INCONCLUSIVE` | Measurements insufficient to establish a clear improvement |
| `INSUFFICIENT_EVIDENCE` | Fewer independent repeats than configured minimum |
| `IDENTICAL_SOURCES_CONTROL` | Same source, so apparent improvement is measurement noise |
| `CONFOUNDED_LOCKFILE` | Different lockfiles, so comparison is not controlled |
| `BUILD_FAILURE` | Compilation failure or incomplete evidence |

## Important interpretation

Do not infer that a cached artifact is safe to reuse merely because its file is byte-identical or the public Rust API looks unchanged. Inline code, generic specialization, trait implementations, constants, codegen settings and build scripts can affect downstream compilation. CRust keeps Rust's own decisions authoritative.

This lab **does not** measure peak disk or RAM consumption and does not change `rustc`. It also **does not sandbox Cargo's build scripts**; run trusted workspaces only.
