# CRust 17.0 experiment: where does compilation time go?

Run on a trusted Linux/macOS system with Rust and Python 3.10+:

```bash
python3 tools/crust_surgery_pipeline.py run \
  --baseline examples/surgery-research/baseline \
  --candidate examples/surgery-research/candidate \
  --output /tmp/crust17-example-001 \
  --repeats 3 --trace-rustc --trusted-source
```

The pipeline may exit with status 2 when its Ada experimental acceptance
conditions are not met; that **does not** mean the tracing failed. Verify:

```bash
python3 tools/crust_surgery_pipeline.py verify --output /tmp/crust17-example-001 --json
python3 tools/crust_rustc_trace.py summarize \
  --dir /tmp/crust17-example-001/benchmark/runs/01-baseline/rustc-traces-cold --json
```

Read `benchmark/evidence.json`, particularly each sample's
`cold.rustc_trace` and `warm.rustc_trace`. `crate_compilations` counts actual
rustc wrapper calls with a `--crate-name` argument. `summed_compiler_wall_ms`
is a **sum**, not the wall time of the build because compiler calls can overlap.

The wrapper instrumentation adds overhead and is intended for diagnosis. For
non-instrumented build timing, repeat the experiment without `--trace-rustc`.
Output directories must be new each time. The experiment is never a proof of
cache compatibility, a license to skip compilation, or an active cache cleaner.
