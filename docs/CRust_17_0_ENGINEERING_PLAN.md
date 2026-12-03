# CRust 17.0 — Compiler Invocation Surgery

Status: **implemented research instrumentation, not a rustc patch**. 2026-12-02.

## Why this milestone exists

CRust 16.0's A/B experiments count Cargo `compiler-artifact` events and compare
cold/warm build time, but the build driver does not tell us how much time each
individual `rustc` invocation took. CRust 17.0 adds actual invocation-level
observability without modifying rustc, its inputs, its outputs, or Cargo's cache
invalidation decisions. This is the first operational step toward prioritizing
surgical compiler improvements based on where compilation time is really spent.

## Architecture

```text
User-selected trusted Rust project
       |
       v
CRust 16 surgical pipeline / A-B benchmark --trace-rustc
       |
       | isolated copied source + new target dir (each repetition)
       v
Cargo --locked --offline --message-format=json
       |
       | RUSTC_WRAPPER=<absolute path to CRust 17 Python executable>
       v
CRust rustc wrapper ----> rustc (original arguments, environment inherited)
       |                         |
       |                         +--> original exit status + stdout/stderr
       v
private per-invocation JSON events
       |
       v
summarize() --> per-phase rustc evidence in existing A/B evidence.json
       |
       v
Ada contract gate (unchanged) --> READY_FOR_REVIEW or REJECTED
```

This wrapper does **not** make safe-to-reuse interface decisions. The official
Rust work on the underlying problem is **Relink Don't Rebuild**:
https://goals.rust-lang.org/2026/relink-dont-rebuild.html

Cargo's documented RUSTC_WRAPPER calling convention:
https://doc.rust-lang.org/cargo/reference/environment-variables.html

## Data fields collected (schema v1)

- Short SHA-256 crate-name identifier (no raw crate or project names)
- Sanitized crate type, or omitted when unknown
- Probe-vs-compile distinction
- Compiler process elapsed milliseconds (wall-clock)
- Exit code and success boolean
- Minimal stable schema metadata

No compiler command line, source code, environment variables, file paths,
stdout, or stderr are persisted in the new trace records. Existing Cargo
benchmark evidence includes its own legacy stable fields. Crate IDs are
pseudonyms, **not anonymization guarantees** against guessed crate names.

Data collection supports concurrent compilations with one output file per
invocation. A single `rustc` call can be much slower than another, and calls
may overlap. The **sum of compiler invocation wall times is not the wall time
of the whole Cargo build** and must not be interpreted as such.

## Usage

```bash
# Linux / macOS; Rust toolchain required and trusted source only.
python3 tools/crust_surgery_pipeline.py run \
  --baseline examples/surgery-research/baseline \
  --candidate examples/surgery-research/candidate \
  --output /tmp/crust17-trial-001 \
  --repeats 3 --trace-rustc --trusted-source

# The exit status can be 2 when the optimization does not meet the
# experimental threshold, which is an expected research result.
python3 tools/crust_surgery_pipeline.py verify \
  --output /tmp/crust17-trial-001 --json

# Inspect one cold run's recorded actual rustc invocations:
python3 tools/crust_rustc_trace.py summarize \
  --dir /tmp/crust17-trial-001/benchmark/runs/01-baseline/rustc-traces-cold \
  --json
```

Or instrument only the A/B benchmark:

```bash
python3 tools/crust_surgery_bench.py bench \
  --baseline examples/surgery-research/baseline \
  --candidate examples/surgery-research/candidate \
  --output /tmp/crust17-ab-001 --repeats 3 --trace-rustc
```

The `--trace-rustc` flag is opt-in. A pre-existing `RUSTC_WRAPPER` is not
silently displaced; instead CRust refuses that instrumentation request.
**Linux and macOS are supported for this wrapper; Windows can still use Cargo
JSON events, but not the CRust 17 wrapper flag.**

## How to interpret the experiment

Use the report to answer:

1. Which crate IDs consume the most aggregated compiler wall time?
2. How many compiler calls occur in a fresh build versus an unchanged rebuild?
3. Are changed Rust projects rebuilt because Cargo invokes rustc more times?
4. Did the candidate merely shift work between crates or genuinely reduce
   compilation work without unacceptable storage regressions?
5. How much time comes from Cargo overhead, build scripts and linking (the
   difference between total elapsed build time and observed rustc work)?

The difference from compiler timings alone is **not** a precise subtraction,
particularly when compiler invocations overlap or linkers run inside rustc.

## Correctness and security invariants

- Cargo is the sole authority on crate freshness and compiler selection.
- `rustc` receives the original executable path and arguments unchanged.
- Compiler stdout/stderr and the failure exit code are preserved.
- Evidence collection failure is fail-closed in the wrapper.
- A successful Cargo run that claims compiled artifacts but has no corresponding
  recorded compiler calls is rejected as incomplete instrumentation.
- Every trace run uses a new private trace directory and a private Cargo
  target directory; no existing target directory is cleaned, compressed or edited.
- The surgical pipeline continues to require `--trusted-source`. Build scripts,
  procedural macros and Cargo tests can execute code on the host.
- Per-file evidence digests in the pipeline remain **unsigned integrity
  checks**, not tamper-proof authenticity or formal compiler verification.
- A passing gate means **ready for human review**, never "safe to skip rustc".

## Performance accounting

The wrapper adds a Python interpreter startup, process supervision and small
file write on **each** compiler invocation. Therefore a traced build is not a
clean representation of uninstrumented compile speed. Run paired benchmarks
with tracing disabled for final timing decisions. Use tracing to identify
bottlenecks and explain experimental observations, not to promise a speedup.

## Next steps / upstream research

**17.x:** Separate explicit linker durations from rustc durations via
platform-specific profiling without leaking local paths. Add shared cache
analysis for multiple worktrees, proper toolchain identity, and user-selectable
P99 compilation-time envelopes.

**18.0:** Explore an explicit, versioned **compiler-generated public interface
hash** from upstream rustc (when exposed through an appropriate compiler API),
with feature/cfg, inlining, consts, macros, proc macros, and codegen dependencies
accounted for. Compare downstream recompile decisions with and without the
experimental upstream RDR mechanism. Never implement an independent
signature-based shortcut that might silently miscompile Rust code.

## Toolchain verification

The package's Python tests simulate Cargo/rustc and exercise the real wrapper
entrypoint. A separate Linux GitHub Actions workflow is included to perform a
real-Cargo experiment. **If no Rust toolchain is installed in the authoring
environment, that workflow has not run and no actual compiler benchmark is
claimed.**
