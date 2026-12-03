# CRust 15.0 — Ada/SPARK-Inspired Contract Surgery

> **Status:** implemented evidence gate in Python; optional Ada/SPARK reference source;
> **not** a rustc fork, formally verified Rust compiler, disk-space enforcer,
> storage compressor, or recompilation optimizer.

## Why Ada?

Ada's design-by-contract and the SPARK subset emphasize obligations that are
explicit enough to check or *prove* under a defined model. A compiler optimization
that seems faster is not necessarily safe; it must meet a set of preconditions,
postconditions, and invariants. CRust 15.0 makes these obligations visible in the
optimization research workflow.

**Important distinction:** the Python gate checks **recorded measurements and test
outcomes**; it does not mathematically prove the Rust source or prove semantic
equivalence. The independent small Ada model in `ada/` is proof-oriented *only for
its own arithmetic* if successfully analyzed by GNATprove.

## Implemented components

### 1. CRust Ada Contract Gate (`tools/crust_ada_gate.py`)

- **Preconditions:** valid benchmark evidence, changed source, identical
  Cargo.lock, enough paired A/B repetitions, recorded compiler versions.
- **Invariants:** cold/warm builds completed successfully and reported zero
  compiler errors; source-bound test attestations for baseline and candidate.
- **Postconditions:** minimum median cold-build speed gain, maximum median warm
  build regression, maximum relative retained-disk regression, and an absolute
  candidate median retained-disk ceiling.
- **Fail closed:** missing attestations return `INCOMPLETE`, failed contracts
  return `REJECTED`, and only fully checked measurements become
  `READY_FOR_REVIEW` (not `APPROVED` or `PROVEN`).
- **Reporting:** human-readable Markdown and JSON; never authorizes
  compilation skipping, cache copying, or modifying compiler outputs.

Run against CRust 14+ evidence:

```bash
python3 tools/crust_ada_gate.py check \
  --evidence /tmp/crust14-comparison-001/evidence.json \
  --attestation /tmp/crust15-tests-001/attestation.json \
  --policy policies/ada-contracts-default.json \
  --output /tmp/crust15-contract-report-001 --json
```

### 2. Source-bound Cargo test attestation (optional execution)

```bash
python3 tools/crust_ada_gate.py test-attest \
  --baseline /path/to/stock-project \
  --candidate /path/to/changed-project \
  --output /tmp/crust15-tests-001 \
  --trusted-source
```

This copies both trusted projects into **new isolated directories**, runs
`cargo test --locked --offline`, records source-content digests, exit codes,
and Cargo/rustc versions. It does **not** preserve raw stdout/stderr. Test
execution can run arbitrary build scripts or macros; this is **not a sandbox**.
Both source trees must contain Cargo.lock. Source fingerprints deliberately
exclude `.git`, target directories, and other ignored build/cache folders.
A passing test attestation is not a cryptographic signature, nor does it prove
that the optimized code is behaviorally identical to the baseline.

### 3. SPARK storage arithmetic reference (optional)

`ada/src/surgery_budget.ads` and `.adb` specify:

- A precondition: there must be room for an additional artifact.
- A postcondition: the new used-byte total is correct and at most its limit.
- A subtraction-based `Fits` calculation that does not overflow when testing
  whether the requested allocation is admissible.

The Ada toolchain (`gnatprove`) is **not bundled**. To attempt proof:

```bash
cd ada
gnatprove -P crust_spark_reference.gpr --level=1
```

Only an actual successful GNATprove result would support a claim about this
Ada reference code under the proof tool's assumptions. Any use of that logic in
Rust must be independently validated in its own implementation.

### 4. Default contract policy

`policies/ada-contracts-default.json`:

| Contract | Default |
|---|---|
| Repetitions per variant | Minimum 3 |
| Cold-build speed improvement | Minimum 5% |
| Warm-build slowdown | Maximum 5% |
| Retained disk increase | Maximum 0% |
| Candidate median retained disk | Maximum 64 GiB |
| Rust tests | Required, both variants |
| Test/benchmark toolchain | Must match |

**Storage nuance:** retained *logical bytes* are measured after a build, not
peak space during a build, actual allocated space on the filesystem, RAM usage,
or the capacity available on a USB drive. A 128 **GB** USB is not the same as
128 **GiB**; the policy's ceiling is a research criterion, not a way to enforce
an OS-level hard cap. No arbitrarily large project can be guaranteed to fit.

## Which Rust problems does this address?

The CRust 13.0 atlas includes `ADA-SPARK-CONTRACT-GATES` and
`ADA-PREDICTABLE-RESOURCES`. 15.0 operationalizes a **narrow subset**:

| Existing CRust issue | Concrete contribution | Not solved |
|---|---|---|
| 21 — missing storage budgets | Explicit acceptance ceiling for measured runs | Not a hard runtime quota |
| 24 — building Rust can use much disk | Repeatable evidence policy | No artifact reduction |
| 33 — high compiler RAM | Future gate target | RAM not measured |
| 36 — memory-heavy parallelism | Future repeatable jobs experiment | No runtime scheduling changes |
| 73–76 — formal specification / verification | Small SPARK reference and evidence contracts | Does not formally verify rustc |

## Next actual compiler surgery

1. Gather reproducible `cargo build` A/B measurements with the 14.0 benchmark.
2. Generate `test-attest` for both source revisions, using the same Rust toolchain.
3. Run this 15.0 gate and reject incomplete/failed experiments.
4. Extend measurements to **peak disk**, **peak RSS**, **CPU time** and I/O bytes;
   add budget enforcement only with an opt-in, cancellable monitored build runner.
5. Investigate `Relink Don't Rebuild` against true compiler-generated public API
   hashes, never substituting rustdoc JSON or filesystem hashes for that proof.
6. Validate candidate rustc patches with Rust's `compiletest`, MIR-opt tests,
   differential compilation, reproducible CI, platform matrix and review.
7. Contribute well-supported improvements upstream subject to Rust's contributor
   policies. No shortcut justifies unsafe artifact reuse.

## Relevant open-source documentation

- Ada SPARK introduction and GNATprove:
  https://learn.adacore.com/courses/intro-to-spark/chapters/02_Flow_Analysis.html
- Ada contracts and checking:
  https://learn.adacore.com/courses/Guidelines_for_Safe_and_Secure_Ada_SPARK/chapters/guidelines/robust_programming_practice/rpp09_use_precondition_and_postcondition_contracts.html
- Ada Alire GNAT/gprbuild toolchains: https://alire.ada.dev/docs/toolchains
- Rust compiletest (compiler validation): https://rustc-dev-guide.rust-lang.org/tests/compiletest.html
- Rust Relink Don't Rebuild: https://goals.rust-lang.org/2026/relink-dont-rebuild.html

## Implementation verification in the release environment

- Python syntax, **offline automated Python tests**, and structural checks run.
- No installed rustc/cargo or GNATprove, so **Rust tests and SPARK proofs do not run**.
- No measured Rust performance improvements claimed; example evidence is synthetic.
- No root CRust LICENSE has yet been selected; select one before open-source release.
