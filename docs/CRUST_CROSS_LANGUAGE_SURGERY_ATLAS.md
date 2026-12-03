# CRust 13.0 — Cross-Language Compiler Surgery Atlas

> **CRust as a compiler surgeon:** diagnose the underlying waste, isolate one compiler/build-system mechanism, operate behind a correctness boundary, measure before/after results, and send useful patches upstream.
>
> **Status:** Research hypotheses, not a claim that Rust lacks every capability described or that CRust already implements the optimizations. This document distinguishes **already-present**, **partial**, **gap** and **research**. All numerical benefits are unknown until benchmarked.
>
> **As of:** 1 December 2026. **Sources:** official compiler and build-system documentation linked for each proposal.

## Surgical protocol — the non-negotiable steps

1. **Triage:** Identify a real regression or long-running problem with Cargo logs, `--timings`, rustc-perf and byte-accurate disk measurements.
2. **Imaging:** Record toolchain commit, flags, target, environment, crate graph, feature resolution, cold/warm/edit timings, peak RAM and peak/storage bytes.
3. **Isolate:** Experiment in a fresh test workspace. Compare against unchanged Cargo/rustc. Avoid touching developers' original `target` directories.
4. **Operate:** Propose the smallest applicable mechanism at the right boundary: CLI tool → build-script policy → Cargo → rustc → linker → language change.
5. **Compatibility gate:** Check inlining, generics, trait/coherence, const evaluation, codegen flags, toolchain version, link symbols, build scripts and unsafe/FFI assumptions. A matching API signature **does not** prove compiled-code compatibility.
6. **Proof/recovery:** Run existing Rust tests, differential binary/output checks, debug/release/check, multiple targets, reproducible benchmarks and a safe fallback. Fail closed if unable to prove reuse.
7. **Post-operative checks:** Report wall time, CPU time, peak RSS, peak disk, retained disk, cache hit rate, binary size and correct behavior. Regressions count as failures.
8. **Upstream:** Coordinate before a large fork. Prefer narrow improvements accepted by Rust/Cargo teams over long-lived divergent compilers.

## Crucial distinctions before borrowing an idea

- **C++ modules vs Rust crates:** Rust already has crate-level compiled metadata; the potential gain is in more precise and reusable *semantic boundaries*, not adding headers or a new C++-style module syntax.
- **C# incremental generators vs Rust proc macros:** Rust has proc macros and build scripts; the gap is a systematic, transparent cache-friendly incremental generator workflow—not code generation itself.
- **Go/Bazel global caches vs Cargo:** Rust already supports caches and `RUSTC_WRAPPER` integrations; the research gap is trustworthy reuse, better cross-workspace behavior and explaining cache misses.
- **Swift/OCaml/Haskell interfaces vs rustc:** These languages have explicit interface/dependency artifacts; Rust has `.rmeta` and incremental queries. The hard part is correctly identifying compiler-relevant changes.
- **Ada/SPARK contracts:** Formal proof ideas can improve confidence in transformations; they do not let an external tool infer binary compatibility from signatures alone.
- **C#/.NET/BEAM hot reload:** Managed runtimes can replace code under different semantics; arbitrary hot-swapping of native Rust is not a drop-in operation.
- **LLVM PGO, ThinLTO and split debug information:** Rust already offers these mechanisms. CRust's opportunity is analysis, safe tuning and automation, rather than claiming them as missing features.

## First six operations I would fund

| Order | Candidate | Why it matters | First practical deliverable |
|---:|---|---|---|
| 1 | Go-style cache-miss explanations | Immediate pain, feasible as an external tool | Annotated build-reason report using real Cargo observations |
| 2 | Swift-style causal build traces | Proves when time and bytes are wasted | Single cold/warm/edit timeline with uncertainty markers |
| 3 | Roslyn-style incremental generators | Avoids repeated build-script/generated-code work | Declared-input codegen graph on a disposable Rust fixture |
| 4 | C++/OCaml/Haskell interface boundaries | Directly supports the detached-crate vision | Robust, compiler-informed interface change matrix |
| 5 | Bazel/Go-style shared cache | Potentially significant gigabyte savings | Immutable local cache prototype with hostile-input tests |
| 6 | Ada-style resource budgets | Makes disk/RAM management less intrusive | Alerting-only budgets that never corrupt active Cargo builds |

**Prioritization:** These are engineering hypotheses chosen for leverage and testability, not verified market impact or guaranteed time/space reductions. The full catalog is machine-readable in `research/compiler_surgery_catalog.json`.

## All cross-language surgery candidates

### Ada / SPARK (2 mechanisms)


#### ADA-SPARK-CONTRACT-GATES — Formal preconditions, postconditions and modular verification

- **Status in Rust:** `gap`. **Priority:** `P1`. **Surgical layer:** `tool`. **Engineering complexity:** `high`.
- **Maps to Rust problems:** #50, #73, #74, #76 in `CRUST_RUST_PROBLEMS_MASTER.md`.
- **Proposed CRust intervention:** Define optional correctness gate for optimization patches: compile, validate, differential test and where feasible formal proof via existing Rust verification ecosystem.
- **Falsifiable experiment:** Validate optimization with compile-fail tests, Miri/Kani/Verus as appropriate, and differential outputs.
- **Safety/correctness constraint:** Contracts cannot prove full rustc optimization correctness automatically; avoid claims of blanket formal verification.
- **References:** [Source 1](https://docs.adacore.com/spark2014-docs/html/ug/en/introduction.html) · [Source 2](https://docs.adacore.com/spark2014-docs/html/ug/en/source/how_to_write_subprogram_contracts.html).


#### ADA-PREDICTABLE-RESOURCES — Explicit resource budgets and deterministic contracts

- **Status in Rust:** `partial`. **Priority:** `P0`. **Surgical layer:** `tool`. **Engineering complexity:** `medium`.
- **Maps to Rust problems:** #21, #24, #33, #36 in `CRUST_RUST_PROBLEMS_MASTER.md`.
- **Proposed CRust intervention:** Implement experimental storage / peak-RSS / wall-time budgets with warnings and opt-in cancellation; measure before taking action.
- **Falsifiable experiment:** Use project-size matrix, cargo jobs variations and resource probes to identify predictable envelopes.
- **Safety/correctness constraint:** An arbitrary project cannot be guaranteed to compile within fixed storage or RAM; distinguish hard limits from aspirational targets.
- **References:** [Source 1](https://docs.adacore.com/spark2014-docs/html/ug/en/introduction.html) · [Source 2](https://doc.rust-lang.org/cargo/reference/timings.html).


### Bazel (multi-language build system) (2 mechanisms)


#### BAZEL-CAS-BUILD-ACTIONS — Content-addressed action cache and immutable result store

- **Status in Rust:** `partial`. **Priority:** `P0`. **Surgical layer:** `Cargo`. **Engineering complexity:** `high`.
- **Maps to Rust problems:** #17, #18, #21, #22, #23, #25 in `CRUST_RUST_PROBLEMS_MASTER.md`.
- **Proposed CRust intervention:** Design an opt-in bounded CAS for verified Cargo artifacts and strict source/config identity, starting with passive dry-run reports.
- **Falsifiable experiment:** Measure multi-workspace cache hit rates, disk size, cold/warm builds; fault-inject cache corruption and test safe rejection.
- **Safety/correctness constraint:** Remote cache is a supply-chain boundary; never trust unsigned or unverified executable artifacts.
- **References:** [Source 1](https://bazel.build/versions/7.3.0/remote/caching) · [Source 2](https://doc.rust-lang.org/cargo/reference/build-cache.html).


#### BAZEL-HERMETIC-ACTIONS — Hermetic sandboxed compilation actions

- **Status in Rust:** `partial`. **Priority:** `P1`. **Surgical layer:** `Cargo`. **Engineering complexity:** `very-high`.
- **Maps to Rust problems:** #28, #32, #63, #64, #71 in `CRUST_RUST_PROBLEMS_MASTER.md`.
- **Proposed CRust intervention:** Prototype observational input manifests and optional sandboxed build scripts for experiments, flagging undeclared environmental dependencies.
- **Falsifiable experiment:** Execute trusted fixture with changed environment variable / filesystem and confirm invalidation results.
- **Safety/correctness constraint:** Build scripts can read arbitrary resources and make network calls; full hermeticity is difficult and can break projects.
- **References:** [Source 1](https://docs.bazel.build/versions/main/remote-execution-rules.html) · [Source 2](https://doc.rust-lang.org/cargo/reference/build-scripts.html).


### C# / .NET (1 mechanisms)


#### CSHARP-HOT-RELOAD — Edit-and-Continue / Hot Reload for running processes

- **Status in Rust:** `research`. **Priority:** `P2`. **Surgical layer:** `runtime`. **Engineering complexity:** `very-high`.
- **Maps to Rust problems:** #2, #8, #41, #58 in `CRUST_RUST_PROBLEMS_MASTER.md`.
- **Proposed CRust intervention:** Prototype opt-in dev-only replaceable dynamic component boundaries for designated Rust functions, preserving strong rebuild fallback.
- **Falsifiable experiment:** Change method body and validate running state, debugger symbols and failure handling across platforms.
- **Safety/correctness constraint:** .NET runtime supports metadata update machinery; Rust native binaries generally do not have equivalent guaranteed ABI. Not a simple compiler patch.
- **References:** [Source 1](https://learn.microsoft.com/en-us/visualstudio/debugger/supported-code-changes-csharp?view=visualstudio) · [Source 2](https://goals.rust-lang.org/2026/relink-dont-rebuild.html).


### C# / Roslyn (3 mechanisms)


#### CSHARP-INCREMENTAL-GENERATORS — Incremental source generators with cached dependency transforms

- **Status in Rust:** `partial`. **Priority:** `P0`. **Surgical layer:** `Cargo`. **Engineering complexity:** `medium`.
- **Maps to Rust problems:** #2, #7, #28, #31 in `CRUST_RUST_PROBLEMS_MASTER.md`.
- **Proposed CRust intervention:** Design a deterministic, opt-in code-generation task DAG with explicit input tracking and cacheable outputs; start as a Cargo-adjacent tool.
- **Falsifiable experiment:** Touch an unrelated source/config file and compare generator invocation counts, output digests and build time.
- **Safety/correctness constraint:** Rust proc macros and build.rs already exist; new mechanism must not bypass Cargo rerun-if or execute untrusted code automatically.
- **References:** [Source 1](https://github.com/dotnet/roslyn/blob/main/docs/features/incremental-generators.cookbook.md) · [Source 2](https://doc.rust-lang.org/cargo/reference/build-scripts.html).


#### CSHARP-INCREMENTAL-PARSING — Incremental syntax-tree reparsing

- **Status in Rust:** `already-present`. **Priority:** `P2`. **Surgical layer:** `rustc`. **Engineering complexity:** `high`.
- **Maps to Rust problems:** #1, #2, #57 in `CRUST_RUST_PROBLEMS_MASTER.md`.
- **Proposed CRust intervention:** Profile parser/query invalidation granularity; investigate where rustc and rust-analyzer differ, rather than porting Roslyn parser wholesale.
- **Falsifiable experiment:** Measure parse time and invalidated queries after localized edits across a large crate.
- **Safety/correctness constraint:** Rust already has query-based incremental compilation and rust-analyzer incremental syntax; do not describe parsing as absent.
- **References:** [Source 1](https://github.com/dotnet/roslyn/blob/main/docs/compilers/Design/Incremental%20Parser.md) · [Source 2](https://doc.rust-lang.org/rustc/queries/incremental-compilation-in-detail.html).


#### CSHARP-COMPILER-PLATFORM — Compiler-as-a-service APIs and structured diagnostics

- **Status in Rust:** `partial`. **Priority:** `P1`. **Surgical layer:** `tool`. **Engineering complexity:** `medium`.
- **Maps to Rust problems:** #31, #43, #61, #62 in `CRUST_RUST_PROBLEMS_MASTER.md`.
- **Proposed CRust intervention:** Provide stable CRust reports and actionable build diagnostics using supported rustc/Cargo interfaces, with experimental adapters isolated.
- **Falsifiable experiment:** Aggregate Cargo JSON messages and timing data; show root causes for rebuilds without leaking source paths.
- **Safety/correctness constraint:** Rust has rustc_driver and rust-analyzer integrations; stable public API coverage differs and should not be assumed.
- **References:** [Source 1](https://learn.microsoft.com/dotnet/csharp/roslyn-sdk/source-generators-overview) · [Source 2](https://doc.rust-lang.org/cargo/reference/timings.html).


### C++ / Clang (2 mechanisms)


#### CPP-MODULE-INTERFACES — Precompiled module interfaces and reduced BMI concepts

- **Status in Rust:** `partial`. **Priority:** `P0`. **Surgical layer:** `rustc`. **Engineering complexity:** `very-high`.
- **Maps to Rust problems:** #3, #14, #26 in `CRUST_RUST_PROBLEMS_MASTER.md`.
- **Proposed CRust intervention:** Explore small semantic interface artifacts whose identity is independent of irrelevant implementation details; integrate only with rustc-verified dependency information.
- **Falsifiable experiment:** Edit private code, public const, inline generic, trait implementation; compare dependent build work and actual outputs against unmodified rustc.
- **Safety/correctness constraint:** Crate boundaries and .rmeta already exist; public signatures alone are insufficient, especially with generics, inlining and const evaluation.
- **References:** [Source 1](https://clang.llvm.org/docs/StandardCPlusPlusModules.html) · [Source 2](https://goals.rust-lang.org/2026/relink-dont-rebuild.html).


#### CPP-PRECOMPILED-INPUTS — Precompiled headers and import-once scaling lessons

- **Status in Rust:** `partial`. **Priority:** `P2`. **Surgical layer:** `rustc`. **Engineering complexity:** `high`.
- **Maps to Rust problems:** #1, #14, #24 in `CRUST_RUST_PROBLEMS_MASTER.md`.
- **Proposed CRust intervention:** Investigate why Rust compiler metadata requires repeated loading; profile shared immutable metadata representations instead of copying PCH.
- **Falsifiable experiment:** Count repeated metadata reads/allocations during clean and warm builds; compare CPU and peak RSS.
- **Safety/correctness constraint:** Rust does not use C++ textual headers; literal PCH transplantation would be redundant.
- **References:** [Source 1](https://clang.llvm.org/docs/Modules.html) · [Source 2](https://doc.rust-lang.org/stable/nightly-rustc/cargo/compiler/fingerprint/index.html).


### C++ / LLVM (2 mechanisms)


#### CPP-THINLTO-CACHE — ThinLTO incremental backend cache reuse

- **Status in Rust:** `partial`. **Priority:** `P1`. **Surgical layer:** `linker`. **Engineering complexity:** `high`.
- **Maps to Rust problems:** #8, #18, #37, #38 in `CRUST_RUST_PROBLEMS_MASTER.md`.
- **Proposed CRust intervention:** Measure ThinLTO cross-configuration reuse and stale cache invalidation; propose better orchestration only where existing LLVM support falls short.
- **Falsifiable experiment:** Build debug/release and different feature combinations; record link duration, cache hit rate and final binary equivalence.
- **Safety/correctness constraint:** Rust already supports ThinLTO and PGO; this is integration research, not a missing optimization pass.
- **References:** [Source 1](https://clang.llvm.org/docs/ThinLTO.html) · [Source 2](https://doc.rust-lang.org/rustc/codegen-options/index.html).


#### CPP-PGO-AUTOPILOT — Profile-guided optimization with automated workload selection

- **Status in Rust:** `already-present`. **Priority:** `P2`. **Surgical layer:** `tool`. **Engineering complexity:** `low`.
- **Maps to Rust problems:** #9, #31, #38 in `CRUST_RUST_PROBLEMS_MASTER.md`.
- **Proposed CRust intervention:** Automate Rust PGO collection, workload coverage reporting and before/after benchmarks without changing language semantics.
- **Falsifiable experiment:** Run representative test workload with and without Rust PGO and record steady-state performance and compilation overhead.
- **Safety/correctness constraint:** Rust already has PGO; gains are workload-dependent and compiler build-time may rise.
- **References:** [Source 1](https://doc.rust-lang.org/rustc/profile-guided-optimization.html).


### C++ / Visual Studio (1 mechanisms)


#### CPP-INCREMENTAL-LINK — Incremental native linking during edit-build-debug loops

- **Status in Rust:** `partial`. **Priority:** `P1`. **Surgical layer:** `linker`. **Engineering complexity:** `high`.
- **Maps to Rust problems:** #2, #8, #41 in `CRUST_RUST_PROBLEMS_MASTER.md`.
- **Proposed CRust intervention:** Benchmark linker substitutions, incremental link capabilities and stable object partitioning for dev builds, never claim universal reuse.
- **Falsifiable experiment:** Measure tiny-body edit versus full link, repeat on Linux/Windows/macOS with correct symbols and debug info.
- **Safety/correctness constraint:** Native Rust ABI is not stable; inlining and LTO can invalidate object reuse.
- **References:** [Source 1](https://learn.microsoft.com/en-us/visualstudio/debugger/supported-code-changes-cpp?view=visualstudio) · [Source 2](https://doc.rust-lang.org/rustc/codegen-options/index.html).


### Erlang / BEAM (1 mechanisms)


#### ERLANG-HOT-CODE-UPGRADE — Hot code upgrades with explicit state migration

- **Status in Rust:** `research`. **Priority:** `P3`. **Surgical layer:** `runtime`. **Engineering complexity:** `very-high`.
- **Maps to Rust problems:** #8, #41, #51 in `CRUST_RUST_PROBLEMS_MASTER.md`.
- **Proposed CRust intervention:** Consider plugin-host protocols with explicit versioning and restart/fallback instead of native live code swapping as a core requirement.
- **Falsifiable experiment:** Inject incompatible state change and validate safe rollback and recovery.
- **Safety/correctness constraint:** BEAM process/code loading model is fundamentally different from native Rust binaries.
- **References:** [Source 1](https://www.erlang.org/docs/26/design_principles/release_handling.html).


### Go toolchain (3 mechanisms)


#### GO-CACHE-EXPLAIN — Content-hash cache-key explanation (gocachehash)

- **Status in Rust:** `gap`. **Priority:** `P0`. **Surgical layer:** `tool`. **Engineering complexity:** `low`.
- **Maps to Rust problems:** #3, #25, #28, #31 in `CRUST_RUST_PROBLEMS_MASTER.md`.
- **Proposed CRust intervention:** Build a privacy-aware cache-miss explainer that relates changed inputs, Cargo fingerprints, features and toolchain differences.
- **Falsifiable experiment:** Perform five controlled changes and report observed Cargo rebuild reasons versus raw Go-style hash introspection.
- **Safety/correctness constraint:** Cargo fingerprints are internal and not stable; no compatibility or reuse authority is inferred.
- **References:** [Source 1](https://pkg.go.dev/cmd/go) · [Source 2](https://doc.rust-lang.org/stable/nightly-rustc/cargo/compiler/fingerprint/index.html).


#### GO-SHARED-BUILD-CACHE — Content-addressed shared build cache

- **Status in Rust:** `partial`. **Priority:** `P0`. **Surgical layer:** `Cargo`. **Engineering complexity:** `high`.
- **Maps to Rust problems:** #17, #18, #22, #25 in `CRUST_RUST_PROBLEMS_MASTER.md`.
- **Proposed CRust intervention:** Benchmark immutable local cache keyed by all relevant build inputs; investigate compatible cross-workspace artifact reuse.
- **Falsifiable experiment:** Use identical pinned crates in two workspaces; evaluate correctness, cache-hit rate, disk footprint and rebuild time.
- **Safety/correctness constraint:** Rust already has sccache/RUSTC_WRAPPER; compiler version, flags, env, target, proc macros and build-script inputs must be keyed.
- **References:** [Source 1](https://pkg.go.dev/cmd/go) · [Source 2](https://doc.rust-lang.org/cargo/reference/build-cache.html).


#### GO-BUILD-SIMPLICITY — Small, predictable compile-unit pipeline

- **Status in Rust:** `research`. **Priority:** `P2`. **Surgical layer:** `rustc`. **Engineering complexity:** `high`.
- **Maps to Rust problems:** #1, #9, #10, #33 in `CRUST_RUST_PROBLEMS_MASTER.md`.
- **Proposed CRust intervention:** Profile where Rust language semantics, LLVM and generic monomorphization dominate cost; propose targeted work avoidance rather than imitating Go semantics.
- **Falsifiable experiment:** Create rustc-perf baseline and compare check vs dev vs release stages; monitor code correctness and output.
- **Safety/correctness constraint:** Go and Rust have different generics/ownership/codegen guarantees; raw compile-speed comparisons are not equivalent.
- **References:** [Source 1](https://go.dev/doc/faq) · [Source 2](https://doc.rust-lang.org/rustc/codegen-options/index.html).


### Gradle / JVM (2 mechanisms)


#### GRADLE-CACHEABLE-TASKS — Declared inputs/outputs and cacheable build tasks

- **Status in Rust:** `partial`. **Priority:** `P1`. **Surgical layer:** `Cargo`. **Engineering complexity:** `medium`.
- **Maps to Rust problems:** #7, #28, #31, #32 in `CRUST_RUST_PROBLEMS_MASTER.md`.
- **Proposed CRust intervention:** Create an optional build-script diagnostics layer that suggests `rerun-if-changed`/`rerun-if-env-changed` and measures outputs.
- **Falsifiable experiment:** Mutate declared vs undeclared input; compare Cargo build-script execution and artifacts.
- **Safety/correctness constraint:** Rust already has build script invalidation statements; this is tooling and enforcement research.
- **References:** [Source 1](https://docs.gradle.org/current/userguide/build_cache_concepts.html) · [Source 2](https://doc.rust-lang.org/cargo/reference/build-scripts.html).


#### GRADLE-LOCAL-REMOTE-CACHE — Local and remote caches with separate write policies

- **Status in Rust:** `partial`. **Priority:** `P1`. **Surgical layer:** `Cargo`. **Engineering complexity:** `high`.
- **Maps to Rust problems:** #17, #22, #25, #63 in `CRUST_RUST_PROBLEMS_MASTER.md`.
- **Proposed CRust intervention:** Benchmark tiered cache where developer builds read trusted verified immutable artifacts and CI acts as a controlled writer.
- **Falsifiable experiment:** Compare workstation/CI workload sets with cache ACLs and content integrity checks.
- **Safety/correctness constraint:** Cache poisoning is a code execution risk; authenticated writes and complete keying are required.
- **References:** [Source 1](https://docs.gradle.org/current/userguide/build_cache.html) · [Source 2](https://docs.gradle.org/current/userguide/securing_build_tool.html).


### Haskell / GHC (1 mechanisms)


#### HASKELL-HI-RECOMPILATION — Interface-file recompilation checking

- **Status in Rust:** `partial`. **Priority:** `P1`. **Surgical layer:** `rustc`. **Engineering complexity:** `high`.
- **Maps to Rust problems:** #2, #3, #26 in `CRUST_RUST_PROBLEMS_MASTER.md`.
- **Proposed CRust intervention:** Build a decision tree of when GHC-style interface hashing might reduce Rust reverse-dependency builds under rustc guarantees.
- **Falsifiable experiment:** Compare compile dependency closure after function-body, inline, const and trait edits.
- **Safety/correctness constraint:** Rust inline/generic/codegen details influence compiled dependents, unlike simple separate compilation guarantees.
- **References:** [Source 1](https://ghc.gitlab.haskell.org/ghc/doc/users_guide/separate_compilation.html) · [Source 2](https://goals.rust-lang.org/2026/relink-dont-rebuild.html).


### Java / JVM (2 mechanisms)


#### JAVA-JVM-HOTSWAP — Replace method implementations in a live VM

- **Status in Rust:** `research`. **Priority:** `P3`. **Surgical layer:** `runtime`. **Engineering complexity:** `very-high`.
- **Maps to Rust problems:** #2, #8, #41, #58 in `CRUST_RUST_PROBLEMS_MASTER.md`.
- **Proposed CRust intervention:** Explore a restricted dev-only component update mechanism with explicit stable FFI boundaries; never patch arbitrary Rust code in place.
- **Falsifiable experiment:** Change an isolated function in a running local sample and ensure state/ABI safety on supported targets.
- **Safety/correctness constraint:** Rust native code lacks JVM classloader and managed-object updating semantics.
- **References:** [Source 1](https://docs.oracle.com/en/java/javase/24/docs/specs/jvmti.html) · [Source 2](https://learn.microsoft.com/en-us/visualstudio/debugger/hot-reload).


#### JAVA-FLIGHT-RECORDER-MODEL — Low-overhead event tracing for diagnosis

- **Status in Rust:** `partial`. **Priority:** `P1`. **Surgical layer:** `tool`. **Engineering complexity:** `medium`.
- **Maps to Rust problems:** #31, #33, #57, #60, #62 in `CRUST_RUST_PROBLEMS_MASTER.md`.
- **Proposed CRust intervention:** Unify existing rustc-perf, Cargo timing and system-resource metrics in a single trace session.
- **Falsifiable experiment:** Measure observer effect using control benchmarks with and without probes.
- **Safety/correctness constraint:** Tracing itself consumes CPU/storage; protect privacy by stripping paths and secrets.
- **References:** [Source 1](https://docs.oracle.com/en/java/javase/24/jfapi/) · [Source 2](https://doc.rust-lang.org/cargo/reference/timings.html).


### LLVM (1 mechanisms)


#### LLVM-DISTRIBUTED-LTO — Distributed ThinLTO backend execution

- **Status in Rust:** `partial`. **Priority:** `P2`. **Surgical layer:** `linker`. **Engineering complexity:** `very-high`.
- **Maps to Rust problems:** #8, #9, #10, #22 in `CRUST_RUST_PROBLEMS_MASTER.md`.
- **Proposed CRust intervention:** Research distribution of verified, isolated codegen units on large CI workers after proving local costs justify complexity.
- **Falsifiable experiment:** Compare distributed versus local builds across machine sizes, including network traffic and total resource cost.
- **Safety/correctness constraint:** Rust already uses LLVM and LTO; distributed support is infrastructure-specific and not a universal improvement.
- **References:** [Source 1](https://www.llvm.org/docs/DTLTO.html) · [Source 2](https://doc.rust-lang.org/rustc/codegen-options/index.html).


### LLVM / DWARF (1 mechanisms)


#### LLVM-SPLIT-DEBUG-INFO — Separated and deduplicated debug symbol storage

- **Status in Rust:** `already-present`. **Priority:** `P1`. **Surgical layer:** `tool`. **Engineering complexity:** `low`.
- **Maps to Rust problems:** #13, #16, #19, #59 in `CRUST_RUST_PROBLEMS_MASTER.md`.
- **Proposed CRust intervention:** Profile target directory debug artifact retention and advise existing split-debuginfo options across supported platforms.
- **Falsifiable experiment:** Compare debug/release with split debug info, debugger usability, artifact size and link time.
- **Safety/correctness constraint:** Rust has split-debuginfo support; benefits are platform-specific and debug symbols may remain necessary.
- **References:** [Source 1](https://doc.rust-lang.org/rustc/codegen-options/index.html).


### Nix (1 mechanisms)


#### NIX-IMMUTABLE-STORE — Immutable derivation/build results for reproducibility

- **Status in Rust:** `partial`. **Priority:** `P1`. **Surgical layer:** `CI`. **Engineering complexity:** `high`.
- **Maps to Rust problems:** #17, #22, #23, #25, #63 in `CRUST_RUST_PROBLEMS_MASTER.md`.
- **Proposed CRust intervention:** Prototype provenance and immutable artifact index; require exact source, toolchain, environment and target digest before trusting outputs.
- **Falsifiable experiment:** Duplicate two workspaces with identical inputs; compare reuse and corruption rejection.
- **Safety/correctness constraint:** Bit-for-bit reproducibility cannot be assumed for all Rust builds with native dependencies or unstable inputs.
- **References:** [Source 1](https://releases.nixos.org/nix/nix-2.35.3/manual/store/derivation/index.html) · [Source 2](https://doc.rust-lang.org/cargo/reference/build-cache.html).


### OCaml (2 mechanisms)


#### OCAML-COMPILED-INTERFACES — Separate .cmi module interface outputs

- **Status in Rust:** `partial`. **Priority:** `P0`. **Surgical layer:** `rustc`. **Engineering complexity:** `high`.
- **Maps to Rust problems:** #3, #14, #26 in `CRUST_RUST_PROBLEMS_MASTER.md`.
- **Proposed CRust intervention:** Prototype a research-only semantic boundary report comparing compiler-relevant interface changes rather than relying solely on source timestamps.
- **Falsifiable experiment:** Diff private-body versus exported-constant versus generic/trait edit; compare current Rust metadata and downstream builds.
- **Safety/correctness constraint:** Rust already exports rmeta; replacing it with CMI would lose Rust-specific information, so borrow design not format.
- **References:** [Source 1](https://ocaml.org/docs/compiler-backend) · [Source 2](https://goals.rust-lang.org/2026/relink-dont-rebuild.html).


#### OCAML-DEPENDENCY-INTERFACES — Verified dependency interface identity for separate compilation

- **Status in Rust:** `partial`. **Priority:** `P1`. **Surgical layer:** `rustc`. **Engineering complexity:** `high`.
- **Maps to Rust problems:** #3, #14, #25 in `CRUST_RUST_PROBLEMS_MASTER.md`.
- **Proposed CRust intervention:** Check consistency of compiler version, dependency metadata and cross-crate identities before proposing any reuse.
- **Falsifiable experiment:** Create stale metadata and cross-version conditions; ensure tool refuses incompatible dependencies.
- **Safety/correctness constraint:** Consistency requires more than unchanged public symbol names.
- **References:** [Source 1](https://ocaml.org/docs/compiler-frontend) · [Source 2](https://doc.rust-lang.org/stable/nightly-rustc/cargo/compiler/fingerprint/index.html).


### Swift (1 mechanisms)


#### SWIFT-RESILIENT-ABI — Resilient library evolution across binary versions

- **Status in Rust:** `research`. **Priority:** `P3`. **Surgical layer:** `language`. **Engineering complexity:** `very-high`.
- **Maps to Rust problems:** #41, #70, #75 in `CRUST_RUST_PROBLEMS_MASTER.md`.
- **Proposed CRust intervention:** Explore explicit versioned C ABI boundaries for plugin ecosystems as an opt-in tool; do not promise a general stable Rust ABI.
- **Falsifiable experiment:** Build versioned C ABI sample across Rust toolchains and evaluate symbol/layout/FFI safety.
- **Safety/correctness constraint:** Changes to Rust ABI or crate semantics require broad language governance; outside core CRust compression mission.
- **References:** [Source 1](https://www.swift.org/blog/library-evolution/) · [Source 2](https://doc.rust-lang.org/reference/items/external-blocks.html).


### Swift / SwiftPM (1 mechanisms)


#### SWIFT-BUILD-TRACES — Event-based build trace explaining why tasks rebuilt

- **Status in Rust:** `partial`. **Priority:** `P0`. **Surgical layer:** `tool`. **Engineering complexity:** `low`.
- **Maps to Rust problems:** #2, #3, #31, #60 in `CRUST_RUST_PROBLEMS_MASTER.md`.
- **Proposed CRust intervention:** Integrate actual Cargo timing files, JSON compiler events and available fingerprint diagnostics into one causal report.
- **Falsifiable experiment:** Run cold/warm/edit trials; confirm all reported crate rebuilds correspond to recorded Cargo events.
- **Safety/correctness constraint:** Diagnostic logs are heuristic and internal formats unstable; reports should mark uncertainty explicitly.
- **References:** [Source 1](https://docs.swift.org/main/documentation/packagemanagerdocs/understandingbuildperformance/) · [Source 2](https://doc.rust-lang.org/cargo/reference/timings.html).

## What CRust must NOT claim

- No fixed universal 10/16/32/64/128 GiB cap is possible for arbitrary projects without refusal, eviction, spilling work or sacrificing build speed.
- No exact guaranteed percentage improvements are provided. A cost reduction for one crate/configuration may be a regression for another.
- No hypothetical unchanged public API, rustdoc signature, `.rmeta` byte equality or Cargo `.fingerprint` equality is sufficient proof to bypass rustc.
- No promise of equivalent C#, C++, Java, Go, and Rust runtime features merely because their compiler ideas share a name.
- No license grant is implied by reading architecture documentation. The bundled MIT fetcher is an optional *separate* source-research tool, and each actual dependency requires license review.
- CRust does not solve all 84 problem areas. Organizational issues (#77–#84), language governance, ABI stability and ecosystem breadth have separate owners.

## Testing/acceptance protocol

For each candidate, store **baseline** and **experimental** results (same rustc version, CPU, cores, flags, target, filesystem): cold/warm/private-body edit/public-signature edit/release/test; peak-RSS, peak disk and retained disk; raw Cargo JSON events; trace and binary hashes. Where binaries differ, compare behavior, tests and relevant output contracts. Repeat enough times to estimate run-to-run variance. An optimization is accepted only if correctness tests pass and measured improvements outweigh regressions on representative Rust repositories.

## Path to actual compiler modifications

**Phase A: external observatory** (works today; Python prototype included) → **Phase B: Cargo adapter / `RUSTC_WRAPPER`** (only where inputs can be reliably tracked) → **Phase C: experimental rustc fork/nightly** (compiler-derived semantic validity) → **Phase D: upstream Rust/Cargo proposal** (maintenance, portability, stabilization and correctness review).

Read `docs/CRust_13_0_ENGINEERING_PLAN.md`, `docs/CRUST_SURGEON_SAFETY_CHARTER.md` and `docs/CRUST_RUST_PROBLEMS_MASTER.md` alongside this atlas.
