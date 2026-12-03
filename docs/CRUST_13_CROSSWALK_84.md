# CRust 13.0 — Cross-Language Surgery → 84-Problem Crosswalk

**Coverage:** 44/84 areas have at least one cross-language research candidate. **Coverage is not resolution.** A mapped idea is only a hypothesis.

This map intentionally leaves some Rust-specific or organizational problems without cross-language transplant candidates.

| # | Rust problem | Related research transplant(s) |
|---:|---|---|
| 1 | Slow clean compilation | `CPP-PRECOMPILED-INPUTS`, `CSHARP-INCREMENTAL-PARSING`, `GO-BUILD-SIMPLICITY` |
| 2 | Slow incremental compilation | `CPP-INCREMENTAL-LINK`, `CSHARP-INCREMENTAL-GENERATORS`, `CSHARP-INCREMENTAL-PARSING`, `CSHARP-HOT-RELOAD`, `SWIFT-BUILD-TRACES`, `HASKELL-HI-RECOMPILATION`, `JAVA-JVM-HOTSWAP` |
| 3 | Unnecessary downstream crate recompilation | `CPP-MODULE-INTERFACES`, `GO-CACHE-EXPLAIN`, `SWIFT-BUILD-TRACES`, `OCAML-COMPILED-INTERFACES`, `OCAML-DEPENDENCY-INTERFACES`, `HASKELL-HI-RECOMPILATION` |
| 4 | Incomplete parallelization within individual crates | — no appropriate transplant proposed |
| 5 | Computationally expensive trait resolution | — no appropriate transplant proposed |
| 6 | Expensive generic monomorphization | — no appropriate transplant proposed |
| 7 | Expensive procedural macro execution | `CSHARP-INCREMENTAL-GENERATORS`, `GRADLE-CACHEABLE-TASKS` |
| 8 | Slow linking and limited incremental linking | `CPP-INCREMENTAL-LINK`, `CPP-THINLTO-CACHE`, `CSHARP-HOT-RELOAD`, `JAVA-JVM-HOTSWAP`, `ERLANG-HOT-CODE-UPGRADE`, `LLVM-DISTRIBUTED-LTO` |
| 9 | Heavyweight LLVM processing in development builds | `CPP-PGO-AUTOPILOT`, `GO-BUILD-SIMPLICITY`, `LLVM-DISTRIBUTED-LTO` |
| 10 | Limited coordination of parallel compilation | `GO-BUILD-SIMPLICITY`, `LLVM-DISTRIBUTED-LTO` |
| 11 | Compilation of unused dependency functionality | — no appropriate transplant proposed |
| 12 | Diminishing returns from compiler micro-optimizations | — no appropriate transplant proposed |
| 13 | Large target directories | `LLVM-SPLIT-DEBUG-INFO` |
| 14 | Duplicated compiler metadata | `CPP-MODULE-INTERFACES`, `CPP-PRECOMPILED-INPUTS`, `OCAML-COMPILED-INTERFACES`, `OCAML-DEPENDENCY-INTERFACES` |
| 15 | Large incremental compilation artifacts | — no appropriate transplant proposed |
| 16 | Large debugging information files | `LLVM-SPLIT-DEBUG-INFO` |
| 17 | Duplicate artifacts across projects | `GO-SHARED-BUILD-CACHE`, `BAZEL-CAS-BUILD-ACTIONS`, `GRADLE-LOCAL-REMOTE-CACHE`, `NIX-IMMUTABLE-STORE` |
| 18 | Duplicate artifacts across build configurations | `CPP-THINLTO-CACHE`, `GO-SHARED-BUILD-CACHE`, `BAZEL-CAS-BUILD-ACTIONS` |
| 19 | Accumulation of obsolete artifacts | `LLVM-SPLIT-DEBUG-INFO` |
| 20 | Incomplete automated artifact garbage collection | — no appropriate transplant proposed |
| 21 | Lack of build-storage budget enforcement | `BAZEL-CAS-BUILD-ACTIONS`, `ADA-PREDICTABLE-RESOURCES` |
| 22 | Storage-heavy continuous integration caches | `GO-SHARED-BUILD-CACHE`, `BAZEL-CAS-BUILD-ACTIONS`, `GRADLE-LOCAL-REMOTE-CACHE`, `NIX-IMMUTABLE-STORE`, `LLVM-DISTRIBUTED-LTO` |
| 23 | Disk consumption across Git branches/worktrees | `BAZEL-CAS-BUILD-ACTIONS`, `NIX-IMMUTABLE-STORE` |
| 24 | Storage requirements when building rustc itself | `CPP-PRECOMPILED-INPUTS`, `ADA-PREDICTABLE-RESOURCES` |
| 25 | Incomplete cross-workspace compilation caching | `GO-CACHE-EXPLAIN`, `GO-SHARED-BUILD-CACHE`, `BAZEL-CAS-BUILD-ACTIONS`, `GRADLE-LOCAL-REMOTE-CACHE`, `OCAML-DEPENDENCY-INTERFACES`, `NIX-IMMUTABLE-STORE` |
| 26 | Limited artifact sharing between build modes | `CPP-MODULE-INTERFACES`, `OCAML-COMPILED-INTERFACES`, `HASKELL-HI-RECOMPILATION` |
| 27 | Cargo and IDE lock contention | — no appropriate transplant proposed |
| 28 | Unnecessary build-script execution in some situations | `CSHARP-INCREMENTAL-GENERATORS`, `GO-CACHE-EXPLAIN`, `BAZEL-HERMETIC-ACTIONS`, `GRADLE-CACHEABLE-TASKS` |
| 29 | Complicated dependency feature resolution | — no appropriate transplant proposed |
| 30 | Duplicate dependency versions | — no appropriate transplant proposed |
| 31 | Insufficient build bottleneck diagnostics | `CPP-PGO-AUTOPILOT`, `CSHARP-INCREMENTAL-GENERATORS`, `CSHARP-COMPILER-PLATFORM`, `GO-CACHE-EXPLAIN`, `GRADLE-CACHEABLE-TASKS`, `SWIFT-BUILD-TRACES`, `JAVA-FLIGHT-RECORDER-MODEL` |
| 32 | System-library and native dependency build complexity | `BAZEL-HERMETIC-ACTIONS`, `GRADLE-CACHEABLE-TASKS` |
| 33 | High peak compiler RAM usage | `GO-BUILD-SIMPLICITY`, `ADA-PREDICTABLE-RESOURCES`, `JAVA-FLIGHT-RECORDER-MODEL` |
| 34 | Overlarge compiler-internal data structures | — no appropriate transplant proposed |
| 35 | Unnecessary internal copies and allocations | — no appropriate transplant proposed |
| 36 | Memory-heavy parallel compilation | `ADA-PREDICTABLE-RESOURCES` |
| 37 | Duplicated monomorphized machine code | `CPP-THINLTO-CACHE` |
| 38 | Large binaries for some workloads | `CPP-THINLTO-CACHE`, `CPP-PGO-AUTOPILOT` |
| 39 | Memory bloat of async futures | — no appropriate transplant proposed |
| 40 | Inefficient async state-machine generation | — no appropriate transplant proposed |
| 41 | Difficulties with dynamic linking guarantees | `CPP-INCREMENTAL-LINK`, `CSHARP-HOT-RELOAD`, `SWIFT-RESILIENT-ABI`, `JAVA-JVM-HOTSWAP`, `ERLANG-HOT-CODE-UPGRADE` |
| 42 | Limited automatic code outlining | — no appropriate transplant proposed |
| 43 | Steep learning curve | `CSHARP-COMPILER-PLATFORM` |
| 44 | Complex ownership and borrowing rules | — no appropriate transplant proposed |
| 45 | Complicated lifetime relationships | — no appropriate transplant proposed |
| 46 | Increasing language complexity | — no appropriate transplant proposed |
| 47 | Unstable or incomplete trait specialization | — no appropriate transplant proposed |
| 48 | Limitations of const generics for some use cases | — no appropriate transplant proposed |
| 49 | Difficulty expressing self-referential data structures | — no appropriate transplant proposed |
| 50 | Known type-system soundness issues | `ADA-SPARK-CONTRACT-GATES` |
| 51 | Complex async programming model | `ERLANG-HOT-CODE-UPGRADE` |
| 52 | Fragmentation among async runtimes | — no appropriate transplant proposed |
| 53 | Gaps between async and synchronous APIs | — no appropriate transplant proposed |
| 54 | Dynamic dispatch limitations for async traits | — no appropriate transplant proposed |
| 55 | Unresolved async destruction semantics | — no appropriate transplant proposed |
| 56 | Complex cancellation and pinning semantics | — no appropriate transplant proposed |
| 57 | High rust-analyzer resource use in large projects | `CSHARP-INCREMENTAL-PARSING`, `JAVA-FLIGHT-RECORDER-MODEL` |
| 58 | Uneven debugger support across platforms | `CSHARP-HOT-RELOAD`, `JAVA-JVM-HOTSWAP` |
| 59 | Difficulty debugging optimized code | `LLVM-SPLIT-DEBUG-INFO` |
| 60 | Incomplete visibility into build bottlenecks | `SWIFT-BUILD-TRACES`, `JAVA-FLIGHT-RECORDER-MODEL` |
| 61 | Occasionally complex compiler diagnostics | `CSHARP-COMPILER-PLATFORM` |
| 62 | Fragmented performance profiling tooling | `CSHARP-COMPILER-PLATFORM`, `JAVA-FLIGHT-RECORDER-MODEL` |
| 63 | Dependency supply-chain attacks | `BAZEL-HERMETIC-ACTIONS`, `GRADLE-LOCAL-REMOTE-CACHE`, `NIX-IMMUTABLE-STORE` |
| 64 | Build scripts and proc macros executing untrusted code | `BAZEL-HERMETIC-ACTIONS` |
| 65 | Abandoned dependencies | — no appropriate transplant proposed |
| 66 | Security bugs in unsafe Rust code | — no appropriate transplant proposed |
| 67 | Incomplete integrated SBOM workflows | — no appropriate transplant proposed |
| 68 | Fragmented native GUI ecosystem | — no appropriate transplant proposed |
| 69 | Complex C++ interoperability | — no appropriate transplant proposed |
| 70 | No stable general-purpose Rust ABI | `SWIFT-RESILIENT-ABI` |
| 71 | Cross-compilation difficulties on some targets | `BAZEL-HERMETIC-ACTIONS` |
| 72 | Uneven libraries across application domains | — no appropriate transplant proposed |
| 73 | Incomplete end-to-end formal specification | `ADA-SPARK-CONTRACT-GATES` |
| 74 | Unresolved unsafe-code semantics | `ADA-SPARK-CONTRACT-GATES` |
| 75 | Difficulty building compatible alternative compilers | `SWIFT-RESILIENT-ABI` |
| 76 | Incomplete high-assurance/certification tooling | `ADA-SPARK-CONTRACT-GATES` |
| 77 | Insufficient funding for some infrastructure goals | — no appropriate transplant proposed |
| 78 | Shortage of qualified compiler maintainers | — no appropriate transplant proposed |
| 79 | Limited review capacity | — no appropriate transplant proposed |
| 80 | Lengthy consensus and stabilization processes | — no appropriate transplant proposed |
| 81 | Historical leadership and moderation disputes | — no appropriate transplant proposed |
| 82 | Maintainer burnout risk | — no appropriate transplant proposed |
| 83 | Uneven engineering priorities | — no appropriate transplant proposed |
| 84 | Reliance on volunteer and corporate-backed contributors | — no appropriate transplant proposed |

## How to use this map

A mapped idea is **not evidence** that another language already solved the Rust problem. Use `python3 tools/compiler_surgeon.py issue 3` or `... list --priority P0` to choose a research experiment. For each experiment, record an explicit baseline, measured result, correctness check and upstream owner.
