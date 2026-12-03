# 8.0 — Actual compiler artifact evidence

Unlike the earlier snapshot-only `scan`/`diff` tools, CRust 8.0 compares **contents**, not just lengths.

Run:

```bash
cargo run -- matrix --output /tmp/crust8-evidence-001 --operation check \
  --scenarios private-equivalent,inline-value,public-const --json
```

Inspect:

- `/tmp/crust8-evidence-001/report.md` — comparisons across scenarios
- `/tmp/crust8-evidence-001/private-equivalent/artifact-evidence/report.md` — detailed artifact changes
- `/tmp/crust8-evidence-001/private-equivalent/artifact-evidence/before/` — bounded baseline copies
- `/tmp/crust8-evidence-001/private-equivalent/cache/` — Cargo-owned target tree, retained

Read `docs/CRust_8_0_ENGINEERING_PLAN.md` for limitations. Even a byte-identical `.rmeta` is not a sound public-interface fingerprint. The scanner deliberately refuses to infer that a compilation could be skipped.
