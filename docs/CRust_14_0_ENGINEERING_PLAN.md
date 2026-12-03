# CRust 14.0 — Surgical Benchmark Intelligence

**State:** executable Python research tool with offline unit/integration tests; **not** a modified compiler. **No measured Rust performance gains are claimed.**

## Why this milestone exists

The 13.0 atlas enumerated 29 candidate techniques from C++, C#, Go, Bazel, Swift, Ada and others, mapped to 44 of 84 proposed Rust problem areas. That was a prioritization inventory, not empirical evidence. CRust 14.0 turns a candidate into a falsifiable A/B experiment, without making unsupported promises about safe recompilation skipping.

## Architecture

```text
            29 cross-language research proposals
                           |
            identify a candidate / Rust issue
                           |
               CRust Surgery Benchmark Lab
                           |
               +-----------+-----------+
               |                       |
        baseline source             candidate source
               |                       |
         source digest               source digest
               |                       |
     isolated copy + target    isolated copy + target
               |                       |
        cold + warm Cargo         cold + warm Cargo
               |                       |
         artifact events, wall time, retained disk
                           |
            median + guards + regression rules
                           |
                report.md + summary.json
```

The experiment alternates baseline/candidate execution order across three or more independent repetitions. A cold build means **a new Cargo target directory**, not a cold OS filesystem cache, a freshly downloaded dependency registry, or a full machine reboot. A warm build reuses only that run's target directory. Cargo controls all cache decisions.

## Supported workflow

1. Prepare two **trusted** copies of a Rust workspace, each with a `Cargo.toml` and `Cargo.lock`.
2. Make one hypothesized optimization in the candidate. Keep target, profile, dependency lockfile, compiler revision, host and environment consistent.
3. Run `python3 tools/crust_surgery_bench.py bench --baseline /a --candidate /b --output /unused/result --repeats 3 --candidate-id GO-CACHE-EXPLAIN`.
4. Review the structured `summary.json` and individual Cargo artifact `fresh` / rebuilt events in `evidence.json`.
5. Independently validate the application's behavior and performance. A successful `cargo build` or `cargo check` is **not** enough to establish equivalent behavior.
6. Re-run on an additional machine and repeat with clean test workspaces before proposing upstream changes.

`cargo test` is implemented as `cargo test --no-run`: tests are **compiled but not executed**. Running actual tests is a distinct correctness-verification step.

## Data schema, metrics and honest limitations

- Source identity: SHA-256 hash of path + content for all included source files. This is **not** an interface hash and is not a proof of compatibility.
- Cargo version and rustc version recorded as strings; rustc may be unavailable in the authoring environment.
- Build operation and parameters, repeat number, baseline/candidate ordering.
- Per build: wall-clock seconds, exit status, Cargo `compiler-artifact` fresh/rebuilt event count, boolean `build-finished` result, retained target logical bytes and (where provided by OS) allocated blocks.
- Output deliberately excludes full stdout/stderr; paths embedded in Cargo package IDs are masked by SHA-256. Output folder itself contains copied **source trees**, so handle it as potentially confidential.
- The experiment does not measure true peak RAM, total CPU cycles, cross-run OS cache state, energy, peak transient disk, per-crate compilation times, or remote cache hits.
- Build output can differ because of nondeterministic build scripts, environment, CPU contention, features, tools or system caches. Synthetic "gains" without source differences are labeled **IDENTICAL_SOURCES_CONTROL**.
- Different `Cargo.lock` files are blocked by default and, even if explicitly permitted, labeled **CONFOUNDED_LOCKFILE**.
- Missing versions, incomplete builds or insufficient repetitions must not become claims of optimization.
- `CANDIDATE_FOR_REVIEW` means only that configured numerical thresholds were crossed in this measurement; **it never authorizes reuse of prior crate binaries**.

## Correctness & safety boundaries

**Do not run on untrusted Rust projects.** Cargo may execute build scripts, procedural macros and other project-defined commands. Copying source to a new directory is about protecting the original project and making experiments reproducible; it is **not** a hardened sandbox.

No existing output directory is overwritten. The output folder must be outside source trees. Source symlinks are rejected rather than traversed. Git repositories, build targets and common generated directories are excluded when staging. Source sizes are capped. Cargo is always invoked with `--locked`, with `--offline` by default. No `cargo clean`, no `rustc` modification, no caches deleted, no artifact patching and no unsafe shortcut around the compiler.

## How this informs genuine compiler surgery

**Priority A (now):** measure stable baselines for representative projects and rank where bottlenecks actually occur. Use Rust's documented `compiler-artifact` event protocol.

**Priority B:** add true compilation-phase diagnostics via Cargo's existing HTML timing reports (`cargo build --timings`) and optionally nightly-only build analysis logs. Do not equate HTML timing reports with stable machine-readable JSON.

**Priority C:** collaborate with upstream Relink Don't Rebuild, using compiler-provided semantic dependency information before attempting any modular reuse. Plain public signatures and file hashes are not sufficient.

**Priority D:** track multiple goals (build wall time, retained disk, peak RAM, final binary size, runtime correctness) with workload-specific tradeoffs. Explicitly resist optimizing a benchmark at the expense of correctness.

## Sources

- [Cargo External Tools — stable machine-readable artifact events](https://doc.rust-lang.org/cargo/reference/external-tools.html)
- [Cargo build --timings — HTML reports, not a stable JSON timing API](https://doc.rust-lang.org/cargo/commands/cargo-build.html)
- [Cargo unstable features — build analysis is under development](https://doc.rust-lang.org/cargo/reference/unstable.html)
- [Rust Relink Don't Rebuild upstream work](https://goals.rust-lang.org/2026/relink-dont-rebuild.html)

## Release validation

- Python offline unit and integration test suites.
- Structural checks of preserved Rust modules and existing source data.
- ZIP member integrity and a per-file SHA-256 manifest.
- Compile and benchmark with a real Rust toolchain on GitHub Actions / developer workstation. These tests are not claimed to have run until execution logs exist.
