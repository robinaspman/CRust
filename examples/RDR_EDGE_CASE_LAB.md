# CRust 19.0: Isolated Relink Don't Rebuild Experiment

The official Rust project is exploring compiler-generated public API hashes. CRust's lab measures how today's Cargo rebuilds a small generated workspace following controlled changes, without invoking an unstable feature.

```bash
python3 tools/crust_rdr_lab.py list
python3 tools/crust_rdr_lab.py suite --output /tmp/crust19-rdr --operation check
```

In the resulting `report.md`, compare compiler artifact events for cold, warm, and post-edit builds. The measurements show *what happened*, not whether any rebuild could be safely skipped. For a single codegen experiment use `--operation build`.

Each case is generated inside the new output directory. You can inspect the complete source under `<output>/<case>/workspace` and the target artifacts under `<output>/<case>/target`.

Evidence files intentionally avoid printing compiler output, source paths or private project names. Artifacts remain available locally to reproduce the experiment. No cache-cleaning, forced reuse or source-code download occurs.

See [the full CRust 19 plan](../docs/CRust_19_0_ENGINEERING_PLAN.md).
