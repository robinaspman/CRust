# CRust 23.0 — build identities from Cargo and rustc (2026-12-02)

**New:** `tools/crust_artifact_identity.py` derives the 22.0 store's v1 context from the real project instead of a
hand-written file (plan phase A4): `rustc -vV`, the target, the crate's own files, Cargo.lock plus every path package
it reaches, and the RUSTFLAGS family, `.cargo/config` files and `[profile]` tables. `compare` names what differs
between two builds (its own source, which path packages, the lockfile, which flag inputs). On the engine
(151 path packages) it takes about 2.5 s; `api-p crust identity` saves one per change and every engine build
receipt carries it. Still no reuse authorisation: build scripts' environment, native libraries and the linker are
not covered, and the evidence lists that. See [23.0 plan](docs/CRust_23_0_ENGINEERING_PLAN.md).

```bash
python3 tools/crust_artifact_identity.py derive --manifest-path ENGINE/Cargo.toml -p macrocrawler-testing \
  --out ctx.json --evidence-out ev.json      # ctx.json is accepted by crust_artifact_cache.py --context
python3 tools/crust_artifact_identity.py compare ev-before.json ev.json
```

---

# CRust 22.1 — the 22.0 research kit merged with the 12.x Engine Link (2026-12-02)

Both lines in one tree: the engine commands (`engine-map`, `predict --timings`, `why`, `bloat --against`, `shape --add|--cut`, `peers`, `ecosystem`, `target-usage`, …) and the 13.0–22.0 research tools in `tools/` (Python, offline tests). Nothing from either side was dropped; see the [changelog](docs/CHANGELOG.md).

---

# CRust 12.0 — Engine Link (MacroCrawler engine)

```bash
cargo test --all-targets
cargo run -- engine-map --manifest /path/to/engine/Cargo.toml --package macrocrawler-testing
cargo run -- predict --manifest /path/to/engine/Cargo.toml --sections front-door,crawl,level2 --changed crates/x/src/lib.rs
cargo run -- why --log engine-testing-….log --manifest /path/to/engine/Cargo.toml
```

From APIPlanner: `api-p crust status | engine | predict [--sections a,b] | why [LOG|latest] | ecosystem`.
`cargo run -- ecosystem --topic caching --mit-only` searches the 116 Rust repositories CRust learned from
([index](docs/RUST_REPOS_INDEX.md), [lessons](docs/ECOSYSTEM_LESSONS.md)). **License: MIT** ([LICENSE](LICENSE)). See the
[12.0 Engine Link plan](docs/CRust_12_0_ENGINEERING_PLAN.md) and the [changelog](docs/CHANGELOG.md).
Read-only like every CRust command: Cargo/rustc decide every rebuild.

---

# CRust 22.0 — Distributed Artifact Intelligence 🦀🔬

**New:** opt-in, immutable SHA-256 content-addressed artifact research store (`tools/crust_artifact_cache.py`).
Verified local `put` / `get` / `verify` operations plus pinned-hash `fetch` from an approved HTTP(S) endpoint, using the CRust 21.0 Network transport. Existing CRust 21.0 compiler, networking, Ada, MIT research and RDR modules are preserved. No new Rust dependencies are added.

```bash
# Python-only test suite; no Rust toolchain required
python3 -m unittest discover -s tools/tests -p test_crust_artifact_cache.py -v

# Isolated sample: caller-provided synthetic context, research only
python3 tools/crust_artifact_cache.py put --store /tmp/crust22-store \
  --context examples/artifact-cache-context.sample.json --file Cargo.toml
python3 tools/crust_artifact_cache.py verify --store /tmp/crust22-store
```

**Critical limit:** matching context records and SHA-256 hashes **do not authorize compiled code reuse**. The contexts are provided by the caller, not authenticated by rustc. CRust still does not patch Cargo, skip recompilation or guarantee storage/time savings. See [22.0 engineering plan](docs/CRust_22_0_DISTRIBUTED_ARTIFACT_PLAN.md) and [experiment walkthrough](examples/REMOTE_ARTIFACT_CACHE_EXPERIMENT.md).

---

# CRust 21.0 — Network Surgery 🦀🔬

**New optional networking layer** for CRust's future artifact-transfer and
remote-cache experiments, with a Python verified-download control and a
standalone Rust `reqwest`+`rustls` helper. The core Cargo project remains
unchanged: **no new networking dependencies in `Cargo.toml`**, no patch to
Cargo/rustc, and no compiler speedup claim.

```bash
# Offline loopback tests (does not need Rust):
python3 -m unittest discover -s tools/tests -p test_crust_network.py -v

# Build the isolated Rust HTTP helper (requires Cargo):
cargo build --manifest-path experiments/crust-net-reqwest/Cargo.toml --release
```

See [CRust 21.0 network engineering plan](docs/CRust_21_0_NETWORK_ENGINEERING_PLAN.md),
[experiment guide](examples/NETWORK_SURGERY_EXPERIMENT.md), and
[research candidates](research/network_adapters.json). Existing CRust 20.0
compiler-hash research and the 84-problem catalogue are preserved.

---

# CRust 20.0 — Experimental Public Hash Bridge 🦀🔬

**Latest upgrade:** CRust now has a guarded adapter for *compiler-reported*
experimental public API hashes (if supported by a trusted custom rustc), plus
strict compiler/build-context comparisons and offline evidence integrity checks.
It does **not** make Cargo skip any rebuild and does not claim measured speedups.

```bash
# Check your installed compiler (safe, handles missing rustc):
python3 tools/crust_public_hash_bridge.py probe

# Test this capability without Rust installed:
python3 -m unittest discover -s tools/tests -p test_crust_public_hash_bridge.py -v
```

See the [CRust 20 engineering plan](docs/CRust_20_0_ENGINEERING_PLAN.md)
and [public-hash experiment guide](examples/PUBLIC_HASH_BRIDGE_EXPERIMENT.md).
The 19.0 RDR lab, rustc wrapper, Ada/SPARK research, source downloader,
and 84-problem register remain in this package.

---

# CRust 19.0 — The Compiler Surgeon: RDR Edge-Case Lab 🦀🔬

**Latest upgrade:** an independent, executable regression laboratory for the official
Rust *Relink Don't Rebuild* effort. CRust 19 now generates eight deterministic
three-crate Rust workspaces and measures Cargo's cold build, warm build, and
post-edit rebuild under fresh, separate target directories.

```bash
# Works without Rust (displays the cases)
python3 tools/crust_rdr_lab.py list

# Requires local Cargo/rustc; runs eight isolated build experiments
python3 tools/crust_rdr_lab.py suite \
  --output /tmp/crust19-rdr-matrix --operation check

# Investigate one case, including code generation
python3 tools/crust_rdr_lab.py run --case inline_body \
  --output /tmp/crust19-inline --operation build

# Offline Python tests
python3 -m unittest discover -s tools/tests -p test_crust_rdr_lab.py -v
```

Each case reports Cargo's real compiler-artifact events, wall-clock time,
retained disk use, source hashes and compiler-artifact byte changes.
**No public-API hash is inferred and CRust does not skip compilation.**
This is a research harness, not a released rustc patch or measured speedup.
See [CRust 19 engineering plan](docs/CRust_19_0_ENGINEERING_PLAN.md) and
[lab walkthrough](examples/RDR_EDGE_CASE_LAB.md).

---

# CRust 18.0 — RDR Readiness and Compiler Trace Surgeon 🦀🔬

**New milestone:** inspect whether an installed rustc advertises the upstream
experimental `public-api-hash` option and compare real rustc invocation traces
from two independent builds. The results locate compilation hotspots and
quantify observed recompilation, but **do not authorize skipping any work**.

```bash
# Safe compiler capability probe; no source compilation
python3 tools/crust_rdr_readiness.py probe --rustc rustc --json

# Read-only comparison of CRust 17+ rustc trace folders
python3 tools/crust_rdr_readiness.py compare \
  --before /tmp/crust18-ab/runs/01-baseline/rustc-traces-cold \
  --after /tmp/crust18-ab/runs/01-candidate/rustc-traces-cold \
  --output /tmp/crust18-rdr-report --json

# Offline unit tests (no Cargo required)
python3 -m unittest discover -s tools/tests -p test_crust_rdr_readiness.py -v
```

These tools **do not** call the experimental `-Z public-api-hash` compiler
option. The upstream implementation is still being reviewed; rustc and Cargo
must eventually agree on safe reuse. See
[CRust 18.0 engineering plan](docs/CRust_18_0_ENGINEERING_PLAN.md) and
[experimental walkthrough](examples/RDR_READINESS_EXPERIMENT.md).

---

# CRust 17.0 — Compiler Invocation Surgery 🦀🔬

**New in 17.0:** A real, opt-in `RUSTC_WRAPPER` that records which crate
compilations happened and how long each rustc invocation took. The original
compiler is executed with its arguments unchanged. No recompile is skipped,
no compiler artifacts are rewritten, and **no compiler speedup is claimed**.

```bash
# Offline Python tests, no Rust required:
python3 -m unittest discover -s tools/tests -v
python3 -m unittest discover -s tools/mit_sources/tests -v

# Real Cargo experiment (Linux/macOS; trusted Rust sources only):
python3 tools/crust_surgery_pipeline.py run \
  --baseline examples/surgery-research/baseline \
  --candidate examples/surgery-research/candidate \
  --output /tmp/crust17-trial-001 --repeats 3 \
  --trace-rustc --trusted-source

# Audit evidence, independently of whether the candidate met policy:
python3 tools/crust_surgery_pipeline.py verify --output /tmp/crust17-trial-001 --json

# Inspect individual compiler timing summary:
python3 tools/crust_rustc_trace.py summarize \
  --dir /tmp/crust17-trial-001/benchmark/runs/01-baseline/rustc-traces-cold --json
```

**Important:** The wrapper adds measurement overhead and its observations
are not public API hashes. A passing Ada contract gate is not proof of safe
recompilation reuse. The rustc wrapper is currently Linux/macOS-only;
existing Cargo JSON tools remain available on Windows. The original Rust
source and pre-existing Cargo target directories are not modified.

- [CRust 17.0 engineering plan](docs/CRust_17_0_ENGINEERING_PLAN.md)
- [Practical tracing experiment](examples/RUSTC_TRACE_EXPERIMENT.md)
- [CRust 16.0 engineering plan](docs/CRust_16_0_ENGINEERING_PLAN.md)

---

# CRust 16.0 — Surgical Trial Pipeline 🦀🔬

**What is new:** a one-command, fail-closed A/B Cargo benchmark → source-bound
Cargo tests → Ada-inspired contract gate → SHA-256 evidence-chain report.
The pipeline does not modify `rustc`, skip builds, prove two programs equivalent,
or optimize the Rust compiler. Real Cargo/rustc execution was **not available**
in the package-authoring environment.

```bash
# Real compiler and source execution: use only with TRUSTED Rust projects.
python3 tools/crust_surgery_pipeline.py run \
  --baseline /path/to/original --candidate /path/to/modified \
  --output /tmp/crust16-001 --repeats 3 --trusted-source

# Checks all stored digests and recomputes the Ada contract verdict offline.
python3 tools/crust_surgery_pipeline.py verify --output /tmp/crust16-001 --json

# Offline automated tests (no Cargo needed; the integration test uses fake Cargo).
python3 -m unittest discover -s tools/tests -v
```

`run` returns 0 only for **READY_FOR_REVIEW**, and 2 for rejected or incomplete
trials. This is NOT approval to reuse binary artifacts. The default 64 GiB
limit is a retained-disk *acceptance policy*, **not an enforced hard quota**.

See `docs/CRust_16_0_ENGINEERING_PLAN.md` and
`examples/SURGERY_PIPELINE_EXPERIMENT.md` for design, safety and CI.

---

# CRust 15.0 — Ada/SPARK-Inspired Compiler Surgery 🦀🔬

**New milestone:** make compiler-optimization claims pass explicit, Ada-inspired
**preconditions, invariants, and postconditions** before considering a Rust
change for review. The new **Ada Contract Gate** checks the A/B benchmark
evidence from CRust 14, source-matched Cargo test attestations, speed and disk
budgets. The optional Ada/SPARK example models safe storage-budget arithmetic.
All prior CRust code, 29 cross-language research proposals and the 84-problem
master register are retained.

## Run the evidence gate (Python 3.10+)

```bash
# Synthetic example: validates the tool, NOT Rust compiler performance
python3 tools/crust_ada_gate.py check \
  --evidence examples/ada-gate-synthetic-evidence.json \
  --attestation examples/ada-gate-synthetic-attestation.json \
  --policy policies/ada-contracts-default.json --json

# Actual research, after CRust 14 has produced evidence.json:
python3 tools/crust_ada_gate.py test-attest \
  --baseline /path/to/trusted/original \
  --candidate /path/to/trusted/modified \
  --output /tmp/crust15-tests-001 --trusted-source
python3 tools/crust_ada_gate.py check \
  --evidence /tmp/crust14-comparison-001/evidence.json \
  --attestation /tmp/crust15-tests-001/attestation.json \
  --output /tmp/crust15-gate-001
```

The default experiment acceptance ceiling is **64 GiB of retained logical
artifacts**, at least **5% median cold-build improvement**, no disk regression,
and source-bound passing Cargo tests. A passing gate means only
`READY_FOR_REVIEW`—**not** formal verification of Rust, safe recompilation
skipping, or a hard disk-usage limit. Peak disk and RAM remain unmeasured.
Cargo tests can execute build scripts: run `test-attest` only on trusted source.

Optional reference model: `ada/src/surgery_budget.ads` + `.adb` (GNATprove is
not bundled; no Ada proof has been executed). Start with
[CRust 15 engineering plan](docs/CRust_15_0_ADA_SPARK_ENGINEERING_PLAN.md),
[experiment guide](examples/ADA_CONTRACT_GATE_EXPERIMENT.md) and
[SPARK reference notes](ada/README.md).

**Offline tests:** `python3 -m unittest discover -s tools/tests -v` and
`python3 -m unittest discover -s tools/mit_sources/tests -v`.

---

# CRust 14.0 — Surgical Benchmark Intelligence 🦀🔬

**New milestone:** the compiler-surgeon research catalogue can now be connected to an executable **baseline vs candidate Cargo benchmark**. This is a genuine research tool, not a rustc patch: it runs controlled builds in *new private target directories*, compares measured wall time, fresh/rebuilt Cargo artifact events and retained disk size, and generates machine-readable and Markdown evidence. All earlier CRust tooling is retained.

## Quick start (Python 3.10+ and a local Rust toolchain)

```bash
# Browse existing cross-language research proposals
python3 tools/compiler_surgeon.py list --priority P0

# Baseline and candidate must be two trusted Rust source trees,
# both including Cargo.toml and Cargo.lock.
python3 tools/crust_surgery_bench.py bench \
  --baseline /path/to/stock-rust-project \
  --candidate /path/to/modified-rust-project \
  --output /tmp/crust14-comparison-001 \
  --candidate-id GO-CACHE-EXPLAIN \
  --operation build \
  --repeats 3

# Review the evidence without running Cargo again
python3 tools/crust_surgery_bench.py compare \
  --evidence /tmp/crust14-comparison-001/evidence.json --json
```

The `bench` command is **offline by default** (`--allow-network` explicitly enables Cargo network access); `--locked` is always passed. It runs only `cargo check`, `cargo build`, or `cargo test --no-run` in isolated source copies, and alternates A/B run order. It **does not** edit the supplied projects, clean their caches, alter Cargo or rustc, or authorize compiler reuse. Still, Cargo build scripts and procedural macros may execute code; use **trusted** projects only. This is **not a security sandbox**. Each source tree must have a lockfile; differing lockfiles must be acknowledged and are reported as confounded.

Generated outputs: `evidence.json`, `summary.json`, `report.md`, and separately staged source/target trees under `runs/`. Only **hashed** package IDs and aggregate compiler events are recorded (not raw build stdout/stderr). For disk usage, the tool measures **retained** space after each build, not peak transient storage. It does **not** measure RAM. A speed improvement verdict is only a **candidate for review**, never proof of semantic correctness.

**Offline tests:** `python3 -m unittest discover -s tools/tests -v` and `python3 -m unittest discover -s tools/mit_sources/tests -v`.

Read [CRust 14.0 engineering blueprint](docs/CRust_14_0_ENGINEERING_PLAN.md), [benchmark experiment guide](examples/SURGERY_BENCH_EXPERIMENT.md), and the [29-technique cross-language atlas](docs/CRUST_CROSS_LANGUAGE_SURGERY_ATLAS.md). Rust compilation/tests are not yet executed in this authoring environment; only Python and package checks can be run here.

---

# CRust 13.0 — Compiler Surgeon / Cross-Language Research Atlas 🦀

**New:** 29 technically grounded ideas borrowed from C++, C#/Roslyn, Go, Bazel, Gradle, Swift, OCaml, GHC/Haskell, Ada/SPARK, Java, Nix, Erlang and LLVM. Every proposal has an explicit Rust-status classification, targeted Rust problem IDs, an experiment, safety boundary and upstream references. The 84-item existing problem register is preserved. These are **research hypotheses**, not already-working compiler optimizations.

## Start here

```bash
# Validate the complete research catalog and every cross-reference
python3 tools/compiler_surgeon.py audit

# Highest-priority compiler surgery ideas
python3 tools/compiler_surgeon.py list --priority P0

# Explore ideas related to unnecessary downstream recompilation
python3 tools/compiler_surgeon.py issue 3

# Detailed example and guarded experiment-plan output
python3 tools/compiler_surgeon.py show CPP-MODULE-INTERFACES
python3 tools/compiler_surgeon.py plan GO-CACHE-EXPLAIN --output /tmp/crust-cache-explain-plan.md

# Offline unit tests
python3 -m unittest discover -s tools/tests -v
```

**Documents:** [Cross-language surgery atlas](docs/CRUST_CROSS_LANGUAGE_SURGERY_ATLAS.md) · [84-problem crosswalk](docs/CRUST_13_CROSSWALK_84.md) · [Engineering plan](docs/CRust_13_0_ENGINEERING_PLAN.md) · [Safety charter](docs/CRUST_SURGEON_SAFETY_CHARTER.md) · [Master problem register](docs/CRUST_RUST_PROBLEMS_MASTER.md).

**Safety & accuracy:** Rust already has numerous techniques listed as inspiration (incremental compilation, proc macros, `.rmeta`, PGO, ThinLTO, split debug info, external cache wrappers). CRust does not yet accelerate compilation or safely bypass rustc. The new tool is a **read-only research catalog** unless explicitly asked to write a new Markdown plan file. Rust tests still require a Rust-equipped environment. Choose a root project LICENSE before publication.

---

# CRust 12.0 — Reproducible MIT Source Research

**Latest release:** an integrated, revision-pinned MIT Source Fetcher 2.0, plus the consolidated [84-item Rust problem research register](docs/CRUST_RUST_PROBLEMS_MASTER.md). The CRust 11.0 compiler-evidence functionality is retained unchanged.

This is a research toolkit—not a modified Rust compiler and **not** a tool that safely skips Cargo recompilation. No performance gain has been demonstrated.

## Source-fetcher quick start (Python 3.10+)

```bash
# List all 19 curated candidates without network access
python3 tools/mit_sources/crust_mit_fetch.py --all --list

# Download selected candidates into an independent research directory
python3 tools/mit_sources/crust_mit_fetch.py --group core --output ~/CRust-Research/MIT-Sources

# Reproduce the pinned source set without contacting GitHub
python3 tools/mit_sources/crust_mit_fetch.py --output ~/CRust-Research/MIT-Sources --frozen

# Verify locked bytes and license evidence offline
python3 tools/mit_sources/crust_mit_fetch.py --output ~/CRust-Research/MIT-Sources --verify

# Run CRust's new offline Python tests
python3 -m unittest discover -s tools/mit_sources/tests -v
```

See the [12.0 engineering plan](docs/CRust_12_0_SOURCE_RESEARCH_PLAN.md), [MIT Source Fetcher README](tools/mit_sources/README.md), and [license release checklist](docs/CRust_12_0_SOURCE_RESEARCH_PLAN.md#safety-boundaries).

**Validation:** Offline Python tests have been executed; live GitHub fetching, Rust compilation and Rust performance benchmarks have not been executed in this authoring environment. **CRust currently has no root LICENSE file.** Select one before publishing as an open-source repository.

---

# CRust 11.0 — Nightly Rustdoc Public-Surface Laboratory

CRust now supports **real nightly-rustdoc JSON evidence** in a disposable Rust workspace. This is a research capability, **not** a compiler accelerator or an API/ABI compatibility proof.

```bash
cargo test --all-targets
cargo run -- rustdoc-diff --before tests/fixtures/rustdoc/before.json --after tests/fixtures/rustdoc/after-signature-change.json --json
rustup toolchain install nightly
cargo run -- api-probe --output /tmp/crust11-body-01 --scenario private-equivalent --json
cargo run -- api-probe --output /tmp/crust11-const-01 --scenario public-const --json
```

The `api-probe` command refuses existing output directories and edits only its own four-crate example. It generates actual `rustdoc --output-format json` outputs, an experimental path/signature diff, and JSON/Markdown reports. It does **not** make Cargo rebuild decisions. See [the 11.0 engineering plan](docs/CRust_11_0_ENGINEERING_PLAN.md) and [the experiment guide](examples/RUSTDOC_PROBE_EXPERIMENT.md).

**Status:** Source implementation and tests are included, but Rust compilation has not yet been executed in this authoring environment.

---

# CRust 11.0 — Compression Rust / Compiler Boundary Evidence

> **Mission:** Less computation. Less storage. Faster Rust — while preserving correct builds.

**New in 10.0:** CRust introduces (1) a strictly conservative comparison of *experimental* compiler-interface evidence manifests, and (2) a Cargo rebuild diagnostic-log analyzer. Both are read-only and preserve the principle that **Cargo/rustc always decide what to rebuild**.

**Important:** The bundled interface hashes are synthetic testing fixtures, not actual `rustc` public-interface hashes; matching values **never** authorize skipping compilation. The rebuild-log parser is heuristic because Cargo's diagnostic log text is not a stable machine-readable API.

**Verification status:** Code and test declarations are written and structural checks run. This environment has no Rust toolchain, so compilation, unit tests and benchmarks remain **unverified**.

## New in 10.0 — Compiler boundary and diagnostics

```bash
cd CRust_10_0
cargo test --all-targets

# Compare experimental evidence (synthetic included fixtures):
cargo run -- interface \
  --before tests/fixtures/interface/before.json \
  --after tests/fixtures/interface/after-same.json --json

# Examine an interface change or toolchain-context change:
cargo run -- interface \
  --before tests/fixtures/interface/before.json \
  --after tests/fixtures/interface/after-api-change.json --json

# Produce a Cargo log from a trusted project:
CARGO_LOG=cargo::compiler::fingerprint=info cargo build 2> /tmp/crust-cargo.log
cargo run -- rebuild-log --log /tmp/crust-cargo.log --json
```

`interface` reports `incomparable_context`, `reported_interface_changed`, or `research_candidate_only`, but **always** returns `reuse_authorized: false`. Inputs are unauthenticated caller-supplied JSON. `rebuild-log` exports only aggregated categories and counts, never private file paths from logs. The established `trace` command remains the authoritative source of actual Cargo JSON artifact freshness events.

See the [10.0 Engineering Plan](docs/CRust_10_0_ENGINEERING_PLAN.md) and [Interface Experiment Guide](examples/INTERFACE_EVIDENCE_EXPERIMENT.md).

---

# CRust 9.0 — Previous milestone: Cargo Fingerprint Intelligence

> **Mission:** Less computation. Less storage. Faster Rust — while preserving correct builds.

**New in 9.0:** CRust investigates **Cargo's internal `.fingerprint` files** alongside the compiler artifacts introduced in 8.0. After an isolated, controlled code edit, it reports which fingerprint records were byte-identical, modified, added, or removed, and—when the changed record is JSON—which **top-level internal field names** changed. It does *not* expose those field values, override Cargo's cache decisions, compute public API hashes, or change any production artifacts.

**Status:** Source implementation and tests written. This environment has no Rust toolchain: **no Rust compilation, test execution, or measured speedups are claimed**.

## NEW in 9.0 — Fingerprint intelligence

Cargo records build freshness in private `.fingerprint` directories. Changes here may explain *which* internal inputs changed, but are **not a stable public format or semantic compatibility certificate**.

```bash
cd CRust_10_0
cargo test --all-targets

# Read-only inspection of an existing target directory:
cargo run -- fingerprints --path /path/to/your/project/target --json

# Isolated four-crate experiment (NEW output path):
cargo run -- trial --output /tmp/crust9-trial-001 --operation check --json

# All five change categories, separately isolated:
cargo run -- matrix --output /tmp/crust9-matrix-001 --operation check --json
```

For each `trial` or `matrix` scenario, inspect:

- `fingerprint-evidence/report.json` and `report.md`: internal Cargo cache changes and JSON field-name deltas.
- `artifact-evidence/report.json` and `report.md`: byte-exact compiler artifact comparisons carried forward from 8.0.
- `report.json` and `report.md` (matrix root): cold/warm/edit timings and the per-scenario comparison.

Fingerprint baseline capture is limited to **32 MiB per scenario**; records outside that limit are reported as `unverified` rather than silently assumed identical. Snapshot files are kept **outside** the Cargo build cache. Symlinks are skipped, existing output destinations are refused, and Cargo controls all recompilation decisions.

**CRITICAL:** A changed or unchanged `.fingerprint` record is **not** a rustc public-interface fingerprint and does **not** establish ABI, generic monomorphization, inline-body, constant or trait coherence compatibility. See [9.0 Engineering Plan](docs/CRust_9_0_ENGINEERING_PLAN.md), [Fingerprint Experiment](examples/FINGERPRINT_EVIDENCE_EXPERIMENT.md), and the upstream [Relink Don't Rebuild](https://goals.rust-lang.org/2026/relink-dont-rebuild.html) work.

---

## Preserved from 8.0 — Byte-exact compiler artifact evidence

## NEW in 8.0 — Compiler artifact evidence

```bash
cd CRust_10_0
cargo test --all-targets
cargo run -- matrix --output /tmp/crust8-matrix-001 --operation check --json
cargo run -- trial --output /tmp/crust8-trial-001 --operation check --json
```

The evidence tool copies selected `.rmeta`, `.rlib`, `.o`, `.obj`, `.bc`, native library and `.wasm` files into a CRust-owned snapshot with a maximum of **128 MiB per scenario**. Files beyond the copy budget are explicitly **unverified**. Source code is edited only inside CRust's disposable four-crate fixture. The comparison never modifies Cargo's cache.

Inspect `<output>/<scenario>/artifact-evidence/report.md` or `<output>/<scenario>/artifact-evidence/report.json`. For `trial`, the reports are directly inside `<output>/artifact-evidence/`. See [8.0 Engineering Plan](docs/CRust_8_0_ENGINEERING_PLAN.md) and [Artifact Evidence Experiment](examples/ARTIFACT_EVIDENCE_EXPERIMENT.md).

**Warning:** Matching artifact bytes do not mean a downstream binary is safe to reuse; metadata may contain implementation details irrelevant to the public API, and output formats vary. Recompilation remains under Cargo/rustc control. Official Rust research is already pursuing compiler-derived interface hashes in [Relink Don't Rebuild](https://goals.rust-lang.org/2026/relink-dont-rebuild.html).

## Preserved from 7.0 — Run the compatibility matrix

```bash
cd CRust_10_0
cargo test --all-targets

# NEW, unused output directory; five independently cached scenarios:
cargo run -- matrix --output /tmp/crust7-matrix-001 --operation check

# Compare a non-inline body edit with an inline-eligible body edit:
cargo run -- matrix --output /tmp/crust7-matrix-002 --operation build \
  --scenarios private-value,inline-value --json
```

When installed using `cargo install --path .`, you can run `cargo crust matrix ...`.

**Five controlled cases:**

| Scenario | What changes | Reason for inclusion |
|---|---|---|
| `private-equivalent` | Function body changes; public signature and result stay the same | Tests whether Cargo still rebuilds downstream crates |
| `private-value` | Body changes result while retaining its signature | Separates signature from semantics |
| `inline-value` | Body changes on an inline-eligible function | Tests a key cross-crate code-generation hazard |
| `public-const` | Public constant consumed by another crate changes | Tests compile-time dependency propagation |
| `public-addition` | A new unused public function is added | Tests public metadata sensitivity |

Each case runs **cold build → warm build → changed-source build** in a separately created four-crate fixture. CRust saves `report.json` and `report.md` inside the new output directory and records toolchain versions, rebuild counts, elapsed wall time and final cache size. It does not modify any existing project, remove caches or bypass Cargo's invalidation decisions. These measurements do **not** prove binary compatibility or safe downstream compilation skipping.

Read [CRust 7.0 Engineering Plan](docs/CRust_7_0_ENGINEERING_PLAN.md) and [Experiment Guide](examples/COMPATIBILITY_EXPERIMENT.md).

---

## Preserved from 6.0 — Single controlled rebuild trial



```bash
cd CRust_10_0
cargo test --all-targets

# Choose a brand-new directory whose parent exists; the trial never overwrites it.
cargo run -- trial --output /tmp/crust-trial-001 --operation check

# Machine-readable results for analysis:
cargo run -- trial --output /tmp/crust-trial-002 --operation build --json
```

If you install CRust with `cargo install --path .`, you can use `cargo crust trial ...` instead.

**What happens:**

1. CRust creates `NEW_DIR/workspace` using the bundled `core -> adapter -> app` workspace plus an independent `isolated` crate; none of your actual source is copied or modified.
2. CRust builds with Cargo `--locked --offline` into `NEW_DIR/cache` and records compiler-artifact events, elapsed time and final cache size.
3. CRust runs the *unchanged* workspace again to measure a warm build.
4. CRust edits `core/src/lib.rs` **inside its own newly created copy only**, changing `40 + 2` into `6 * 7`. Public signature and returned value remain the same, but that is not proof of compiler-level ABI compatibility.
5. CRust rebuilds via the same CRust-owned Cargo cache and compares actual rebuilt packages against the conservative transitive reverse dependency graph.
6. CRust retains its experiment files so you can inspect them. It never cleans anyone's target directory or guesses what to relink.

**Interpreting the results:** cold, warm and edited compilation times measure different build conditions and can be affected by CPU scheduling, filesystem caches and Cargo/rustc versions. Cargo `fresh` flags identify reported reuse; they do not prove downstream recompilation could safely have been omitted. The final cache sizes are **not peak disk usage**. The trial adds an intentional ~2.1 s delay before editing to distinguish file timestamps on coarse filesystems; that delay is excluded from reported Cargo timings.

## What the kit includes

| Tool | Purpose | Mutates existing source or build artifacts? |
|---|---|---|
| **`matrix` (enhanced in 9.0)** | **Comparative 5-scenario rebuild sensitivity experiment, exports JSON and Markdown** | **No; creates and edits its own disposable fixture only** |
| **`trial` (enhanced in 9.0)** | **Automated cold -> warm -> implementation-edit rebuild experiment with byte evidence** | **No; edits its disposable bundled fixture only** |
| **`fingerprints` (NEW in 9.0)** | Read-only inventory of internal Cargo fingerprint cache records | No |
| `scan` | Discover where build storage goes | No |
| `diff` | Compare build-directory snapshots | No |
| `plan` | Analyze a target-size budget | No |
| `experiment` | Test verified zstd roundtrips on copied files | No |
| `benchmark` | Measure clean-directory vs repeat build storage/time | Creates new output only |
| `impact` | Estimate transitive reverse dependencies of one crate | No (saved JSON mode) |
| `trace` | Measure rebuilt vs fresh Cargo artifacts | Uses an isolated owned output; guarded reuse |

---

## Prerequisites and installation

- Stable Rust and Cargo: <https://rustup.rs/>; Rust 1.75+ is the stated minimum Rust version for the CRust package (dependency MSRVs may change).
- The first `cargo install` or `cargo build` may need to download the `serde_json` crate and its dependencies. **Introduced in 5.0**: rigorously parsing Cargo's JSON metadata/telemetry replaces ad hoc parsing; 4.0 was dependency-free.
- Optional `zstd` executable for compression experiments.

```bash
cd CRust_10_0
cargo test --all-targets
cargo install --path .
# Cargo discovers the executable cargo-crust as a Cargo subcommand:
cargo crust --help
```

## Existing: Analyze the changed-block dependency graph

For workspace crates **core -> adapter -> app** plus an unrelated crate **isolated**, changing `core` potentially affects adapter and app. It does not necessarily mean they must be rebuilt; Cargo and rustc make the real decision based on metadata and compiler inputs.

```bash
# Easiest fully offline demo using supplied saved Cargo metadata:
cargo crust impact --metadata tests/fixtures/metadata.json --package crust_demo_core
cargo crust impact --metadata tests/fixtures/metadata.json --package crust_demo_core --json

# On your actual Rust workspace (requires current Cargo.lock and available local dependencies):
cargo crust impact --manifest /path/to/your/Cargo.toml --package your_library --top 100

# Or explicitly save a metadata file for later replay:
cargo metadata --manifest-path /path/to/your/Cargo.toml --format-version 1 --offline --locked > /tmp/crust-workspace-metadata.json
cargo crust impact --metadata /tmp/crust-workspace-metadata.json --package your_library
```

`impact` reads Cargo's `resolve.nodes[].deps[]` and traverses **reverse** dependency edges. It reports direct dependents, the wider transitive closure, path distance and unaffected packages. A package name shared by different versions is rejected as ambiguous; supply the **full Cargo package ID** instead.

**Limitations:** The graph is conservatively calculated using resolved package dependencies. It is an **upper-bound research indicator**, not evidence that all those crates actually rebuild or that skipping them would be correct. It includes build/dev/target-specific dependencies present in Cargo's resolve graph; features, cfg flags, consts, macros, inlining, build scripts and generic instantiations need more detailed analysis. Metadata is never enough to prove a compiled artifact can be safely reused.

When run directly, `impact` invokes `cargo metadata --format-version 1 --locked --offline` to avoid dependency downloads and Cargo.lock updates. It may fail if the project does not have a lockfile/current offline cache. Use `--metadata FILE` for guaranteed no-Cargo offline operation.

## Existing: Measure actual compilation reuse

`trace` launches Cargo with `--message-format=json` and records compiler-artifact events where `fresh=true` (Cargo reports artifact reuse) or `fresh=false` (Cargo reports a compile). It records build-script events, diagnostics, elapsed time and target-directory size. It also supports reopening **only its own marked directory** to observe real recompilation after manual source edits.

```bash
# The output directory MUST NOT EXIST and must be your own disposable path.
cargo crust trace \
  --manifest examples/rebuild-workspace/Cargo.toml \
  --output /tmp/crust-trace-demo-001 \
  --runs 2 --operation check --offline

# JSON trace, with actual artifact package IDs:
cargo crust trace \
  --manifest /path/to/your/Cargo.toml \
  --output /tmp/crust-trace-production-project-001 \
  --runs 2 --operation build --json > /tmp/crust-trace.json
```

After modifying a source file manually, **re-measure the same isolated cache** with the same manifest:

```bash
cargo crust trace --manifest examples/rebuild-workspace/Cargo.toml \
  --output /tmp/crust-trace-demo-001 --reuse --runs 1 --operation check --offline
```

`--reuse` requires CRust's ownership marker matching the original manifest and refuses a different project's cache. A temporary lock marker prevents two CRust traces from using the same trace cache concurrently. If CRust is force-killed, you may need to remove a stale `.crust-v5-trace-running` marker manually **only after confirming no CRust trace is active**. The first run always requires a new directory.

Supported operations: `build`, `check` and `test-no-run`. Runs 1–5, default 2. Cargo receives `--locked` to avoid lockfile modifications. The first invocation starts with a new target directory. Later runs reuse **that same CRust-owned target directory**, showing warm-cache effects or source-change effects. `trace` does not mutate any Rust source. It **does execute the user's Cargo project**, including procedural macros and build scripts; only run it against code you trust. It does not prevent other build scripts from writing to their customary paths.

A trace is an observation of Cargo's reported build decisions, **not** a proof of safe caching and **not** a complete explanation of recompilation causes. `trace` does not auto-edit source or attribute every rebuild to an exact cause. The isolated target directory is intentionally retained until **you** decide to remove it.

## Existing tools, still supported

```bash
cargo crust scan --path /path/to/project/target --budget-gib 10
cargo crust scan --path /path/to/project/target --duplicates --compare-read-mib 512

cargo crust scan --path ./target --snapshot /tmp/crust-before.crustsnap
cargo build
cargo crust scan --path ./target --snapshot /tmp/crust-after.crustsnap
cargo crust diff --before /tmp/crust-before.crustsnap --after /tmp/crust-after.crustsnap

cargo crust plan --path ./target --budget-gib 32
cargo crust experiment --file ./target/debug/deps/libexample.rlib --levels 1,3,7
cargo crust benchmark --manifest ./Cargo.toml --output /tmp/crust-bench-unique --runs 3
```

For technical details and safeguards, see `docs/CRust_4_0_ENGINEERING_PLAN.md`, `docs/SAFE_ENGINEERING.md` and `docs/CRust_5_0_ENGINEERING_PLAN.md`. Some tools report JSON schema v4 for backward compatibility; new 5.0 tools report v5.

## Experimental workflow for the original "detached stack" concept

1. Run `impact` to map *potential* downstream crates for a particular crate change.
2. Run `trace` on a new isolated build directory to establish actual cold/warm build behavior.
3. Independently modify a **copy** of a test workspace, not a customer's working tree.
4. Re-run `cargo crust trace --reuse --runs 1` on that copy using its original CRust-owned target directory, and inspect Cargo's rebuilt/fresh events (see `examples/REBUILD_EXPERIMENT.md`).
5. Compare a private implementation-only change with a public API change and a feature/compile-flags change.
6. Only after measurement: explore `Relink Don't Rebuild`, cross-workspace artifact caching and correct compatibility fingerprints in coordination with upstream.

**The major research question is not simply “can we cache crate B?” but “under which exact compiler/configuration/dependency conditions is the previously compiled B sound to reuse?”**

## Testing and readiness

- 41+ Rust test functions are included (source-module and CLI tests), **not executed in the authoring environment** because `cargo` and `rustc` are unavailable there.
- An existing CI workflow runs the test suite on Linux, Windows and macOS when published to GitHub. Results are not available in this package.
- The package verifier (`python3 tools/check_package.py`) only checks structural integrity and configuration. It does **not** validate Rust syntax or test results.
- **No verified compilation-speed improvements or gigabyte reductions are claimed for 8.0.**

### Open-source distribution

The project is designed for eventual open-source release, but a specific license has **not** been chosen. Add a license explicitly before inviting public redistribution or contributions, and check Rust/Cargo upstream AI-assisted contribution policies before upstream PRs.

Official references: [Cargo metadata](https://doc.rust-lang.org/cargo/commands/cargo-metadata.html), [Cargo external-tools JSON protocol](https://doc.rust-lang.org/cargo/reference/external-tools.html), [Relink Don't Rebuild](https://goals.rust-lang.org/2026/relink-dont-rebuild.html), [Target Directory Size Reduction](https://goals.rust-lang.org/2026/target-dir-size.html).
