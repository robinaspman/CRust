# CRust 9.0 — Fingerprint Evidence Experiment

This experiment adds internal Cargo cache record observations to CRust's controlled rebuild matrix.

## Run

```bash
cd CRust_9_0
cargo test --all-targets
cargo run -- matrix --output /tmp/crust9-fp-first --operation check --json
```

Try a NEW output path for each run. Each scenario creates its own workspace and target directory. The supplied fixture consists of `core -> adapter -> app` and an independent `isolated` crate.

## Files to examine

- `SCENARIO/fingerprint-evidence/report.md`: read-friendly internal fingerprint changes.
- `SCENARIO/fingerprint-evidence/report.json`: equivalent machine-readable data.
- `SCENARIO/artifact-evidence/report.md`: selected rustc artifact byte changes.
- `SCENARIO/fingerprint-evidence/before/`: bounded byte-exact copy of the pre-edit internal records, kept outside the cache.
- `report.md`: comparison table across scenarios.

## Important interpretation

An unchanged public function signature is not enough to conclude that downstream code can be reused: inline code, constants, generics, linkage, compiler flags and procedural macro output may matter. Internal `.fingerprint` values are not rustc's proposed public-interface hashes. Cargo decides rebuilds; CRust only observes. The 32 MiB snapshot limit can cause some records to be marked `unverified`.

Read the detailed engineering plan: `docs/CRust_9_0_ENGINEERING_PLAN.md`.
