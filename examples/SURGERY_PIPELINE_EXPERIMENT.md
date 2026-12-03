# CRust 16.0 — First end-to-end surgical trial

Start from the CRust 16 project root. With `cargo` installed and your sources
trusted, execute:

```bash
python3 tools/crust_surgery_pipeline.py run \
  --baseline examples/surgery-research/baseline \
  --candidate examples/surgery-research/candidate \
  --output /tmp/crust16-hello-001 \
  --repeats 3 --trusted-source

python3 tools/crust_surgery_pipeline.py verify \
  --output /tmp/crust16-hello-001 --json
```

`run` exits 2 for a legitimately rejected experiment. The fixture is NOT
supposed to pass a 5% improvement gate consistently: it serves to prove that
CRust can measure, preserve and critique an experiment without making claims
about optimizing rustc.

Review `report.md` and `verdict.json`. Build folders are deliberately preserved
under `benchmark/runs/` and `tests/`. Delete your **CRust-created output
folder** yourself when finished. Do not copy any of those artifacts into a
production Cargo cache.

Sources must have a Cargo.lock and no symlinks. `--trusted-source` is mandatory:
compilation can run build scripts or procedural macros, and Cargo tests can
execute arbitrary code. This is isolation for reproducibility, not security.
