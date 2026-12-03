# CRust 18.0 — Rebuild waste investigation

Run in the CRust 18.0 project root. Requirements: Python 3.10+ and a trusted
local Rust/Cargo installation. This example does **not** require unstable flags.

```bash
# 1. Optional: check if your compiler even advertises the experimental RDR flag
python3 tools/crust_rdr_readiness.py probe --json

# 2. Compare two TRUSTED source trees in an isolated A/B benchmark
python3 tools/crust_surgery_bench.py bench \
  --baseline examples/surgery-research/baseline \
  --candidate examples/surgery-research/candidate \
  --output /tmp/crust18-ab \
  --repeats 3 --trace-rustc

# 3. Separate compilation-trace comparison (read-only)
python3 tools/crust_rdr_readiness.py compare \
  --before /tmp/crust18-ab/runs/01-baseline/rustc-traces-cold \
  --after  /tmp/crust18-ab/runs/01-candidate/rustc-traces-cold \
  --output /tmp/crust18-rdr-evidence --json
```

`comparison.json` and `report.md` identify the observed compilation effort but
**cannot** prove that any work can safely be skipped. Compilation fingerprints
must come from the compiler, with matching codegen context, before such claims
can be made.

The `bench` command runs Cargo and may execute build scripts. Use only trusted
sources. Its build tree and report output must be new paths: it never takes over
an existing project cache. The probe alone does not compile source.

Official research: https://goals.rust-lang.org/2026/relink-dont-rebuild.html
