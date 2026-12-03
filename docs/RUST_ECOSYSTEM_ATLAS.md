# CRust — Rust toolchain and optimization ecosystem

**Compression Rust | Open-source research atlas | 30 November 2026**

## 0. Scope and how to use this atlas

The central question: how can Rust compile correctly, with fewer CPU cycles, lower peak RAM, fewer disk writes, and substantially smaller peak and retained build directories? This atlas prioritizes everything involved in building Rust itself, then tools that build, optimize, analyze, test and distribute Rust projects. Tokio and similar libraries are included as benchmark workloads, not mandatory compiler components.

Labels: **Core** = official toolchain or Rust source-tree component; **External** = independent open-source tool usable with Rust; **Research** = experimental, specialized, or historical work; **Workload** = application/library benchmark. These are roles, not a guarantee of current maintenance or support. Links are upstream repositories, source locations, or package landing pages; entries beyond the primary sources have not all been individually revalidated. No claim of complete coverage of all community crates or all transitive dependencies is made. Section 12 explains how to derive an exact inventory for a particular Rust revision.

## 1. Architecture: what builds what

```mermaid
flowchart TD
    U[Rustup / toolchain selection] --> C[Cargo / dependency graph / scheduler]
    C --> R[rustc]
    C --> BS[Build scripts and proc macros]
    R --> F[Parser / expansion / HIR / type checks]
    F --> M[Borrow checking / MIR / queries]
    M --> G[Monomorphization / codegen]
    G --> L[LLVM default]
    G --> CL[Cranelift optional]
    G --> GCC[GCC optional]
    L --> T[TPDE experimental LLVM path]
    L --> LK[Linker]
    CL --> LK
    GCC --> LK
    T --> LK
    LK --> O[Executable / library]
    C --> A[Build artifacts / fingerprints / cache]
    R --> A
    BS --> A
    P[Profilers / benchmark suite] -. measure .-> C
    P -. measure .-> R
    B[Bootstrap x / stage0 compiler] --> C
    B --> S[Build rustc / std / tools / distribution]
```

This is a conceptual map, not an exact execution graph. Rust's own bootstrap orchestrates staged compiler, standard library and tool builds. Ordinary application builds use Cargo with an already installed toolchain. LLVM and external native tools depend on the selected host, target and configuration. Some optional tools are shipped through rustup but are not needed to compile every Rust project.

## 2. Core toolchain, self-hosting and compiler stages

| Component | Source | Function / CRust interest |
|---|---|---|
| rustc | [rust-lang/rust](https://github.com/rust-lang/rust) | Main compiler; query work, IR, metadata, incremental compilation, codegen. |
| Cargo | [rust-lang/cargo](https://github.com/rust-lang/cargo) | Resolver, build units, scheduler, fingerprints, artifact lifecycle; first CRust target. |
| rustup | [rust-lang/rustup](https://github.com/rust-lang/rustup) | Toolchain installer, target and component management; toolchain disk footprint. |
| Bootstrap / x | [src/bootstrap](https://github.com/rust-lang/rust/tree/main/src/bootstrap) | Stage0 downloads, stage1/stage2 builds, tool builds, distribution; avoid redundant rebuilds. |
| core / alloc / std | [library](https://github.com/rust-lang/rust/tree/main/library) | Fundamental library, allocation types, OS abstractions; build and distribution size. |
| proc_macro / test | [library](https://github.com/rust-lang/rust/tree/main/library) | Macro interface and test harness; compile-time code execution and test artifacts. |
| compiler-builtins | [compiler-builtins](https://github.com/rust-lang/compiler-builtins) | Low-level compiler intrinsics. |
| backtrace-rs | [backtrace-rs](https://github.com/rust-lang/backtrace-rs) | Stack tracing support; Rust repository submodule. |
| rustdoc | [src/librustdoc](https://github.com/rust-lang/rust/tree/main/src/librustdoc) | Documentation, doctests, JSON output; large generated output. |
| Clippy | [rust-clippy](https://github.com/rust-lang/rust-clippy) | Lints, correctness and application performance suggestions. |
| rustfmt | [rustfmt](https://github.com/rust-lang/rustfmt) | Formatting, not compilation optimization. |
| rust-analyzer | [rust-analyzer](https://github.com/rust-lang/rust-analyzer) | IDE semantic analysis and Cargo integration; duplicated check work and memory. |
| Miri | [miri](https://github.com/rust-lang/miri) | MIR interpreter; detects many classes of undefined behavior in executed paths. |
| Polonius | [polonius](https://github.com/rust-lang/polonius) | Borrow-checking research; distinguish historical standalone implementation from current rustc integration. |
| Chalk | [chalk](https://github.com/rust-lang/chalk) | Trait solving research; not a mandatory current rustc dependency. |
| rustc-perf | [rustc-perf](https://github.com/rust-lang/rustc-perf) | Compiler benchmark infrastructure; baseline and regression detection. |
| measureme | [measureme](https://github.com/rust-lang/measureme) | rustc self-profile recording and analysis tools. |
| rustc-dev-guide | [guide](https://rustc-dev-guide.rust-lang.org/) | Compiler architecture and contributor instructions. |
| Rust reference | [reference](https://github.com/rust-lang/reference) | Language semantics and documentation. |

### 2.1 Compiler source investigation map

These are source areas within rust-lang/rust, not separate applications. Crate names and boundaries can change; use the pinned tree as authority.

| Area | Representative source identifiers | Questions for CRust |
|---|---|---|
| Input and parsing | rustc_span, rustc_lexer, rustc_parse, rustc_ast | Allocation volume, repeated parsing, source interning. |
| Macro expansion and lowering | rustc_expand, rustc_resolve, rustc_ast_lowering, rustc_hir | Repeated expansion, node size, macro output duplication. |
| Type and trait analysis | rustc_hir_typeck, rustc_trait_selection, rustc_infer, rustc_next_trait_solver | Query repetition, normalization, solver cache design. |
| Compiler context | rustc_middle, rustc_data_structures, rustc_arena, rustc_query_system | Data layout, interning, allocation, cache hits, memory lifetime. |
| MIR | rustc_mir_build, rustc_mir_transform, rustc_borrowck, rustc_mir_dataflow | Intermediate graph size, analysis and transformation passes. |
| Constants | rustc_const_eval | Repeated evaluation and memory representations. |
| Incremental | rustc_incremental, rustc_query_system | Dependency graphs, serialization, cache size, invalidation. |
| Metadata | rustc_metadata, rustc_serialize | Encoding, shared strings, duplicate metadata, read/write cost. |
| Generics | rustc_monomorphize | Unnecessary instantiations and generic code duplication. |
| Backend | rustc_codegen_ssa, rustc_codegen_llvm, rustc_llvm | Codegen partitions, IR volume, optimization passes and linker handoff. |
| Entrypoint and session | rustc_driver, rustc_interface, rustc_session | Per-invocation overhead and configuration. |
| Diagnostics | rustc_errors | Diagnostic allocation and rendering overhead. |

Source index: <https://github.com/rust-lang/rust/tree/main/compiler>. Architecture guide: <https://rustc-dev-guide.rust-lang.org/compiler-src.html>.

## 3. Rust's own repository: build, test and release utilities

The official workspace manifest and submodule listing are useful evidence of what Rust's source tree actually includes. Not all entries are invoked in every build. The following named helpers are mapped from the main-branch manifest surfaced during research; source paths share the prefix `https://github.com/rust-lang/rust/tree/main/src/tools/` unless otherwise noted.

| Tool / group | Function |
|---|---|
| build-manifest | Release distribution manifests. |
| bump-stage0 | Update bootstrap compiler inputs. |
| cargotest | Exercise Cargo against selected projects. |
| clippy / clippy_dev | Lints and developer tooling. |
| collect-license-metadata / generate-copyright | Distribution compliance metadata. |
| compiletest | Compiler regression, UI, codegen and run-make test infrastructure. |
| coverage-dump | Coverage metadata inspection. |
| features-status-dump | Feature status reporting. |
| generate-windows-sys | Windows bindings generation support. |
| html-checker / linkchecker | Documentation validation. |
| jsondocck / jsondoclint | Rustdoc JSON tests and linting. |
| lint-docs | Lint documentation generation. |
| lld-wrapper | Invoke linker tools under appropriate names. |
| llvm-bitcode-linker | LLVM bitcode linking support. |
| miri / cargo-miri | Interpreter and Cargo adapter. |
| miropt-test-tools | MIR optimization test support. |
| opt-dist | Optimize distributable compiler/toolchain binaries with PGO and BOLT where supported. |
| remote-test-client / remote-test-server | Run tests on remote target environments. |
| replace-version-placeholder | Documentation/release version substitution. |
| run-make-support | Helpers for compiler integration tests. |
| rust-installer | Build/install distribution components. |
| rustdoc / rustdoc-gui-test / rustdoc-themes | Documentation and UI/theme tests. |
| rustfmt | Formatting. |
| test-float-parse | Floating-point parsing tests. |
| tidy | Source tree hygiene and repository policy checks. |
| tier-check | Platform support checks. |
| unicode-table-generator | Generate Unicode tables. |
| unstable-book-gen | Generate unstable-feature documentation. |
| wasm-component-ld | WebAssembly component linker adapter. |
| x | Convenience entry point for bootstrap. |
| src/build_helper / src/shim_utils | Build and shim helpers outside src/tools. |
| src/rustdoc-json-types | Rustdoc JSON schema types. |
| src/rustc-std-workspace/* | Standard library workspace adapters. |
| src/ci/citool | CI build orchestration support. |

### 3.1 Git submodule inventory in the retrieved main snapshot

| Path | Repository |
|---|---|
| src/tools/cargo | [rust-lang/cargo](https://github.com/rust-lang/cargo) |
| src/llvm-project | [rust-lang/llvm-project](https://github.com/rust-lang/llvm-project) |
| library/backtrace | [rust-lang/backtrace-rs](https://github.com/rust-lang/backtrace-rs) |
| src/tools/rustc-perf | [rust-lang/rustc-perf](https://github.com/rust-lang/rustc-perf) |
| src/tools/enzyme | [rust-lang/enzyme](https://github.com/rust-lang/enzyme) |
| src/gcc | [rust-lang/gcc](https://github.com/rust-lang/gcc) |
| src/tpde | [rust-lang/tpde](https://github.com/rust-lang/tpde) |
| src/doc/nomicon | [rust-lang/nomicon](https://github.com/rust-lang/nomicon) |
| src/doc/reference | [rust-lang/reference](https://github.com/rust-lang/reference) |
| src/doc/book | [rust-lang/book](https://github.com/rust-lang/book) |
| src/doc/rust-by-example | [rust-lang/rust-by-example](https://github.com/rust-lang/rust-by-example) |
| src/doc/edition-guide | [rust-lang/edition-guide](https://github.com/rust-lang/edition-guide) |
| src/doc/embedded-book | [rust-embedded/book](https://github.com/rust-embedded/book) |

Some other tools use subtrees rather than submodules. See the [external repository synchronization guide](https://rustc-dev-guide.rust-lang.org/external-repos.html). The manifest excludes bootstrap and optional codegen backend workspaces, so it is not a complete list by itself.

## 4. Code generation, linking and native build infrastructure

| Project | Upstream | Role |
|---|---|---|
| LLVM | [llvm-project](https://github.com/llvm/llvm-project) | Core backend upstream: IR optimizer and machine code generation. |
| Rust LLVM fork | [rust-lang/llvm-project](https://github.com/rust-lang/llvm-project) | Rust's pinned LLVM integration. |
| Cranelift | [Wasmtime / cranelift](https://github.com/bytecodealliance/wasmtime/tree/main/cranelift) | Fast code generation; useful for debug-build experiments. |
| rustc_codegen_cranelift | [integration](https://github.com/rust-lang/rustc_codegen_cranelift) | Optional Rust backend using Cranelift. |
| rustc_codegen_gcc | [integration](https://github.com/rust-lang/rustc_codegen_gcc) | Optional GCC-based backend retaining rustc frontend. |
| GCC | [GCC](https://gcc.gnu.org/) | Native compiler suite, libgccjit for optional backend. |
| TPDE | [Rust fork](https://github.com/rust-lang/tpde) | Experimental fast LLVM-related codegen path; important CRust candidate, not universal replacement. |
| Enzyme | [EnzymeAD](https://github.com/EnzymeAD/Enzyme) | LLVM-based automatic differentiation; optional specialized integration. |
| LLD | [LLVM lld](https://lld.llvm.org/) | Fast linker; target-dependent default or optional selection. |
| mold | [rui314/mold](https://github.com/rui314/mold) | Fast ELF linker; Linux build-time experiments. |
| wild | [davidlattimore/wild](https://github.com/davidlattimore/wild) | Rust-written linker; investigate incremental/fast linking. |
| GNU binutils | [binutils](https://www.gnu.org/software/binutils/) | GNU ld, assembler, objcopy, strip, nm, readelf. |
| Clang | [LLVM Clang](https://clang.llvm.org/) | Native C/C++ builds and bindgen integration. |
| BOLT | [LLVM BOLT](https://github.com/llvm/llvm-project/tree/main/bolt) | Post-link layout optimization; used in optimized rustc distributions. |
| LLDB | [LLVM LLDB](https://lldb.llvm.org/) | Native debugging. |
| GDB | [GDB](https://www.gnu.org/software/gdb/) | Native debugging. |
| LLVM tools | [LLVM command guide](https://llvm.org/docs/CommandGuide/) | llvm-profdata, llvm-cov, llvm-size, llvm-objdump, llvm-ar, llvm-strip, llvm-readobj, opt, llc, llvm-bcanalyzer. |
| CMake | [CMake](https://github.com/Kitware/CMake) | Native build configuration; LLVM source builds. |
| Ninja | [Ninja](https://github.com/ninja-build/ninja) | Native build executor. |
| GNU Make | [Make](https://www.gnu.org/software/make/) | Native and integration build automation. |
| Python | [CPython](https://github.com/python/cpython) | Bootstrap scripting and supporting utilities. |
| Git | [Git](https://git-scm.com/) | Source revisions and submodule checkout. |
| pkg-config / pkgconf | [pkgconf](https://github.com/pkgconf/pkgconf) | Discover native dependency compile/link flags. |
| musl / glibc | [musl](https://musl.libc.org/) / [glibc](https://www.gnu.org/software/libc/) | Target C libraries, not generic Rust optimizer tools. |

### 4.1 Alternative Rust implementations and compiler research

| Project | Source | Distinction |
|---|---|---|
| GCC Rust (gccrs) | [Rust-GCC/gccrs](https://github.com/Rust-GCC/gccrs) | Alternative frontend/compiler, work in progress; not the GCC rustc backend. |
| mrustc | [thepowersgang/mrustc](https://github.com/thepowersgang/mrustc) | Alternative bootstrap compiler; assumes valid Rust and does not replace full borrow checking. |
| Ferrocene | [ferrocene/ferrocene](https://github.com/ferrocene/ferrocene) | Rust toolchain derivative for qualification/safety-critical use, not primarily speed. |
| Moira | [tpt-solutions/tpt-moira](https://github.com/tpt-solutions/tpt-moira) | Earlier candidate; experimental compiler claims require independent validation. |
| Eurydice | [AeneasVerif/eurydice](https://github.com/AeneasVerif/eurydice) | Translates supported Rust to C using compiler-extracted representation. |
| Rust-GPU | [Rust-GPU](https://github.com/Rust-GPU/rust-gpu) | Specialized SPIR-V codegen for GPU shaders. |
| rust-cuda | [Rust-GPU/rust-cuda](https://github.com/Rust-GPU/rust-cuda) | Specialized GPU compilation ecosystem; verify current repository organization. |
| Wasmtime | [bytecodealliance/wasmtime](https://github.com/bytecodealliance/wasmtime) | WebAssembly engine and Cranelift host; not a general rustc replacement. |
| Wasmer | [wasmerio/wasmer](https://github.com/wasmerio/wasmer) | WebAssembly runtime, separate from Rust compilation. |
| Inkwell | [TheDan64/inkwell](https://github.com/TheDan64/inkwell) | Rust bindings to LLVM for independent compiler development. |
| llvm-sys | [package](https://crates.io/crates/llvm-sys) | Low-level LLVM bindings. |
| Melior | [raviqqe/melior](https://github.com/raviqqe/melior) | Rust bindings to MLIR; useful for research, not required by rustc. |
| egg | [egraphs-good/egg](https://github.com/egraphs-good/egg) | Equality saturation optimizer framework. |
| egglog | [egraphs-good/egglog](https://github.com/egraphs-good/egglog) | Equality saturation and relational reasoning. |
| Souper | [google/souper](https://github.com/google/souper) | LLVM IR superoptimizer research; historical status should be checked. |
| Alive2 | [AliveToolkit/alive2](https://github.com/AliveToolkit/alive2) | LLVM IR transformation validation, useful when modifying LLVM optimizations. |

## 5. Cargo build speed, disk management and dependency optimization

These external tools are not mandatory Rust compiler components. Use crate links where the repository may move. Some are historical or overlap; assess versions, licenses, maintenance, safety and toolchain requirements before adoption.

| Tool | Source | Main use |
|---|---|---|
| sccache | [mozilla/sccache](https://github.com/mozilla/sccache) | Compiler result cache; can reduce repeated work while using extra cache disk space. |
| cachepot | [package](https://crates.io/crates/cachepot) | Related caching/distribution project; review maintenance before use. |
| ccache | [ccache](https://github.com/ccache/ccache) | Native C/C++ compilation caching, not a general Rust cache. |
| cargo-cache | [package](https://crates.io/crates/cargo-cache) | Inspect and clean Cargo home caches. |
| cargo-sweep | [package](https://crates.io/crates/cargo-sweep) | Clean unused build outputs. |
| cargo-clean-all | [package](https://crates.io/crates/cargo-clean-all) | Find and clean multiple projects' targets; destructive, review first. |
| cargo-global-cache | [Cargo global cache tracking](https://doc.rust-lang.org/cargo/reference/config.html#cache) | Built-in global cache tracking/cleanup; distinct from target-dir cache. |
| cargo-machete | [package](https://crates.io/crates/cargo-machete) | Fast heuristic unused-dependency detection. |
| cargo-udeps | [package](https://crates.io/crates/cargo-udeps) | Detect unused dependencies, commonly needs nightly. |
| cargo-shear | [package](https://crates.io/crates/cargo-shear) | Detect unused dependencies using source analysis. |
| cargo-hakari | [package](https://crates.io/crates/cargo-hakari) | Unify feature sets to reduce duplicate compilation in some workspaces. |
| guppy | [package](https://crates.io/crates/guppy) | Cargo dependency graph analysis library. |
| cargo-depgraph | [package](https://crates.io/crates/cargo-depgraph) | Render dependency graphs. |
| cargo-deps | [package](https://crates.io/crates/cargo-deps) | Dependency graph visualization. |
| cargo-modules | [package](https://crates.io/crates/cargo-modules) | Module structure and dependency visualization. |
| cargo-all-features | [package](https://crates.io/crates/cargo-all-features) | Exercise feature combinations. |
| cargo-hack | [package](https://crates.io/crates/cargo-hack) | Feature matrix and MSRV testing. |
| cargo-llvm-lines | [package](https://crates.io/crates/cargo-llvm-lines) | Identify IR expansion and generic instantiation hotspots. |
| cargo-bloat | [package](https://crates.io/crates/cargo-bloat) | Analyze final binary code-size contributors. |
| cargo-size | [cargo-binutils](https://github.com/rust-embedded/cargo-binutils) | Section size inspection through LLVM tools. |
| cargo-binutils | [repository](https://github.com/rust-embedded/cargo-binutils) | objdump, size, nm and other LLVM utilities through Cargo. |
| cargo-show-asm | [package](https://crates.io/crates/cargo-show-asm) | Inspect generated assembly and IR. |
| cargo-asm | [package](https://crates.io/crates/cargo-asm) | Assembly/IR inspection; older alternative. |
| cargo-pgo | [package](https://crates.io/crates/cargo-pgo) | Profile-guided and post-link optimization workflows. |
| cargo-chef | [package](https://crates.io/crates/cargo-chef) | Layer-friendly Docker dependency compilation. |
| cargo-binstall | [cargo-bins/cargo-binstall](https://github.com/cargo-bins/cargo-binstall) | Install compatible prebuilt binaries instead of compiling. |
| cargo-quickinstall | [cargo-bins/cargo-quickinstall](https://github.com/cargo-bins/cargo-quickinstall) | Prebuilt binary distribution infrastructure; verify status. |
| cargo-install-update | [package](https://crates.io/crates/cargo-update) | Update cargo-installed tools. |
| cargo-edit | [package](https://crates.io/crates/cargo-edit) | Dependency management; some commands now built into Cargo. |
| cargo-outdated | [package](https://crates.io/crates/cargo-outdated) | Dependency version analysis. |
| cargo-expand | [package](https://crates.io/crates/cargo-expand) | Inspect macro-expanded source. |
| cargo-bisect-rustc | [package](https://crates.io/crates/cargo-bisect-rustc) | Locate compiler regressions by toolchain revision. |
| cargo-make | [package](https://crates.io/crates/cargo-make) | Task orchestration. |
| just | [casey/just](https://github.com/casey/just) | Task runner; reproducible benchmark entrypoints. |
| cargo-watch | [package](https://crates.io/crates/cargo-watch) | Historical rebuild watcher; review maintenance. |
| bacon | [package](https://crates.io/crates/bacon) | Background build/check feedback. |
| cargo-nextest | [nextest-rs/nextest](https://github.com/nextest-rs/nextest) | Parallel test execution, not a rustc optimizer. |
| cargo-metadata | [package](https://crates.io/crates/cargo_metadata) | Programmatic dependency/target inventory. |
| cargo-platform | [package](https://crates.io/crates/cargo-platform) | Cargo target platform expressions. |
| cargo-config2 | [package](https://crates.io/crates/cargo-config2) | Read Cargo configuration programmatically. |
| cargo-lock | [package](https://crates.io/crates/cargo-lock) | Parse Cargo.lock for inventory and audit. |
| cargo-util / cargo-util-schemas | [Cargo source](https://github.com/rust-lang/cargo) | Cargo shared utilities/schema; internal build tooling. |

### 5.1 Built-in Cargo/rustc controls (not standalone projects)

| Control | Trade-off / measurement |
|---|---|
| `cargo build --timings` | Crate build timeline; does not provide complete disk accounting. |
| `cargo check` | Skip ordinary final code generation; can produce a separate cache footprint. |
| `cargo tree -d`, `cargo tree -e features` | Find multiple versions / enabled features; duplicate versions are sometimes necessary. |
| `cargo metadata --locked --format-version 1` | Machine-readable graph; use for manifest census. |
| `CARGO_TARGET_DIR`, `build.build-dir` | Redirect outputs/intermediates; moving files does not eliminate their bytes. |
| `cargo clean` | Reclaims outputs but destroys reusable work; not an optimization by itself. |
| `incremental = false` | Reduces incremental cache usage; can slow rebuilds. |
| `debug = 0` / `"line-tables-only"` | Smaller debug info; may reduce debugger capability. |
| `strip` / split debuginfo | Reduce distributed binary or move debug data; measure total size separately. |
| `codegen-units`, build jobs | Parallelism and optimization trade-offs, peak RAM and disk pressure. |
| `opt-level`, LTO, PGO | Runtime, compilation time and output-size trade-offs. |
| `-Z self-profile` | Nightly compiler query profiling; use compatible measureme utilities. |
| `-Z embed-metadata` | Experimental metadata duplication work documented in 2025; check pinned version before use. |
| `-Z codegen-backend` | Experimental backend selection; compatibility varies. |
| `--remap-path-prefix` | Reproducibility aid; insufficient alone to guarantee identical output. |

## 6. Profiling, compiler performance and artifact measurement

| Project | Source | Measurement target |
|---|---|---|
| rustc-perf | [repository](https://github.com/rust-lang/rustc-perf) | Official compiler benchmarks, clean and incremental scenarios. |
| measureme / summarize / crox / flamegraph | [repository](https://github.com/rust-lang/measureme) | Query-level compiler work and profile visualization. |
| hyperfine | [sharkdp/hyperfine](https://github.com/sharkdp/hyperfine) | Repeated wall-clock command benchmarks. |
| GNU time | [time](https://www.gnu.org/software/time/) | Wall/CPU time and maximum resident memory; not a process-tree aggregate. |
| Linux perf | [perf wiki](https://perf.wiki.kernel.org/) | CPU cycles, instructions, cache behavior and profiles. |
| Valgrind | [Valgrind](https://valgrind.org/) | Cachegrind, Callgrind, Massif, memory instrumentation. |
| samply | [mstange/samply](https://github.com/mstange/samply) | Sampling profiler; compiler or application hotspots. |
| cargo-flamegraph | [flamegraph-rs/flamegraph](https://github.com/flamegraph-rs/flamegraph) | Flame graphs for native code. |
| inferno | [jonhoo/inferno](https://github.com/jonhoo/inferno) | Rust flamegraph generation tools. |
| heaptrack | [KDE/heaptrack](https://github.com/KDE/heaptrack) | Native heap allocation profiles. |
| DHAT / dhat-rs | [dhat-rs](https://github.com/nnethercote/dhat-rs) | Rust heap allocation profiling. |
| bytehound | [koute/bytehound](https://github.com/koute/bytehound) | Native memory profiler. |
| pprof-rs | [package](https://crates.io/crates/pprof) | In-process CPU profiling. |
| criterion.rs | [package](https://crates.io/crates/criterion) | Statistical application microbenchmarks. |
| divan | [package](https://crates.io/crates/divan) | Rust microbenchmark framework. |
| iai-callgrind | [package](https://crates.io/crates/iai-callgrind) | Instruction-level benchmarking. |
| Bloaty | [google/bloaty](https://github.com/google/bloaty) | Binary section/symbol size analysis. |
| twiggy | [rustwasm/twiggy](https://github.com/rustwasm/twiggy) | WebAssembly code-size profiling; verify maintenance. |
| cargo-call-stack | [package](https://crates.io/crates/cargo-call-stack) | Static call stack analysis for supported targets. |
| dust | [bootandy/dust](https://github.com/bootandy/dust) | Visualize allocated directory usage. |
| dua | [Byron/dua-cli](https://github.com/Byron/dua-cli) | Disk usage analysis. |
| ncdu | [ncdu](https://dev.yorhel.nl/ncdu) | Interactive disk accounting. |
| gdu | [dundee/gdu](https://github.com/dundee/gdu) | Fast directory disk usage. |
| fclones | [pkolaczk/fclones](https://github.com/pkolaczk/fclones) | Duplicate file detection; use report-only on build data. |
| rdfind | [pauldreik/rdfind](https://github.com/pauldreik/rdfind) | Duplicate files; avoid mutation of active Cargo files. |
| strace | [strace](https://strace.io/) | File operations and system call traces. |
| bpftrace | [bpftrace](https://github.com/bpftrace/bpftrace) | Linux system observability, I/O tracing. |
| sysstat / iostat | [sysstat](https://github.com/sysstat/sysstat) | Device I/O and throughput. |
| fio | [axboe/fio](https://github.com/axboe/fio) | Controlled storage benchmarks; use disposable files only. |

## 7. Static analysis, verification, linting and correctness

These tools can help identify application-code inefficiencies or validate compiler changes. They are not interchangeable: a linter, symbolic executor, model checker and formal verifier provide different assurances. Several are research prototypes with limited Rust support or pinned nightly versions.

| Tool | Source | Role |
|---|---|---|
| Clippy | [rust-lang/rust-clippy](https://github.com/rust-lang/rust-clippy) | Linting for correctness, performance and style. |
| Dylint | [trailofbits/dylint](https://github.com/trailofbits/dylint) | Load custom Rust compiler lints. |
| RAPx | [safer-rust/RAPx](https://github.com/safer-rust/RAPx) | MIR-based safety and performance analysis, including unnecessary clones and collection/iterator patterns. |
| MIRAI | [facebookexperimental/MIRAI](https://github.com/facebookexperimental/MIRAI) | Abstract interpretation of MIR; historical, check maintenance. |
| Rudra | [sslab-gatech/Rudra](https://github.com/sslab-gatech/Rudra) | Research static analysis for memory safety issues in unsafe Rust. |
| Kani | [model-checking/kani](https://github.com/model-checking/kani) | Bounded model checking of Rust code. |
| Miri | [rust-lang/miri](https://github.com/rust-lang/miri) | Dynamic MIR interpretation and UB detection. |
| Verus | [verus-lang/verus](https://github.com/verus-lang/verus) | Deductive verification via specifications and proofs. |
| Prusti | [viperproject/prusti-dev](https://github.com/viperproject/prusti-dev) | Research deductive verifier; historical maintenance caveat. |
| Creusot | [creusot-rs/creusot](https://github.com/creusot-rs/creusot) | Deductive verification via Why3 ecosystem. |
| Flux | [flux-rs/flux](https://github.com/flux-rs/flux) | Refinement types for Rust. |
| Aeneas | [AeneasVerif/aeneas](https://github.com/AeneasVerif/aeneas) | Translate supported Rust into proof-oriented representations. |
| Charon | [AeneasVerif/charon](https://github.com/AeneasVerif/charon) | Extract/transform rustc MIR for external analyses. |
| Eurydice | [AeneasVerif/eurydice](https://github.com/AeneasVerif/eurydice) | Rust-to-C translation for supported subset. |
| Soteria | [Soteria docs/source links](https://soteria-tools.com/docs) | Symbolic execution for Rust and C. |
| Argus | [cognitive-engineering-lab/argus](https://github.com/cognitive-engineering-lab/argus) | Trait error analysis and visualization. |
| Electrolysis | [Kha/electrolysis](https://github.com/Kha/electrolysis) | Historical Rust formal verification research. |
| cargo-geiger | [package](https://crates.io/crates/cargo-geiger) | Count unsafe usage; not proof of safety or unsafety. |
| Semgrep | [semgrep/semgrep](https://github.com/semgrep/semgrep) | Source patterns and security rules; Rust support/rules vary. |
| tree-sitter-rust | [tree-sitter/tree-sitter-rust](https://github.com/tree-sitter/tree-sitter-rust) | Rust parsing for editor and source analysis tools. |
| syn / quote / proc-macro2 | [syn](https://github.com/dtolnay/syn), [quote](https://github.com/dtolnay/quote), [proc-macro2](https://github.com/dtolnay/proc-macro2) | Macro and syntax processing libraries; prominent compile-time workloads. |
| Z3 | [Z3Prover/z3](https://github.com/Z3Prover/z3) | SMT solver used by some independent verification tools. |
| CBMC | [diffblue/cbmc](https://github.com/diffblue/cbmc) | Model-checking engine underlying Kani workflows. |
| Why3 | [Why3](https://www.why3.org/) | Verification platform used by Creusot. |

## 8. Test, fuzz, coverage, reproducibility and release tools

| Tool | Source | Role |
|---|---|---|
| cargo-nextest | [nextest](https://github.com/nextest-rs/nextest) | Parallel tests, isolation and scheduling. |
| proptest | [package](https://crates.io/crates/proptest) | Property-based tests. |
| quickcheck | [package](https://crates.io/crates/quickcheck) | Randomized property checks. |
| loom | [tokio-rs/loom](https://github.com/tokio-rs/loom) | Explore concurrency schedules; valuable for cache locking. |
| shuttle | [package](https://crates.io/crates/shuttle) | Randomized concurrency schedule testing. |
| trybuild | [package](https://crates.io/crates/trybuild) | Compile-fail tests, useful for macros. |
| insta | [package](https://crates.io/crates/insta) | Snapshot tests. |
| cargo-fuzz | [rust-fuzz/cargo-fuzz](https://github.com/rust-fuzz/cargo-fuzz) | libFuzzer integration. |
| libFuzzer | [LLVM libFuzzer](https://llvm.org/docs/LibFuzzer.html) | Coverage-guided fuzzing. |
| AFL++ / afl.rs | [AFL++](https://github.com/AFLplusplus/AFLplusplus), [afl.rs](https://github.com/rust-fuzz/afl.rs) | Fuzzing engine and Rust integration. |
| honggfuzz-rs | [package](https://crates.io/crates/honggfuzz) | Rust fuzzing interface. |
| arbitrary | [package](https://crates.io/crates/arbitrary) | Structured fuzz input generation. |
| cargo-llvm-cov | [package](https://crates.io/crates/cargo-llvm-cov) | LLVM coverage integration. |
| cargo-tarpaulin | [package](https://crates.io/crates/cargo-tarpaulin) | Rust test coverage. |
| grcov | [mozilla/grcov](https://github.com/mozilla/grcov) | Coverage report generation. |
| cargo-mutants | [package](https://crates.io/crates/cargo-mutants) | Mutation testing. |
| cargo-semver-checks | [obi1kenobi/cargo-semver-checks](https://github.com/obi1kenobi/cargo-semver-checks) | API compatibility analysis. |
| cargo-public-api | [package](https://crates.io/crates/cargo-public-api) | Compare public Rust APIs. |
| cargo-msrv | [package](https://crates.io/crates/cargo-msrv) | Determine/check minimum supported Rust version. |
| cargo-deny | [EmbarkStudios/cargo-deny](https://github.com/EmbarkStudios/cargo-deny) | Dependency policy, licenses, sources and advisories. |
| cargo-audit | [RustSec](https://github.com/rustsec/rustsec) | Known dependency vulnerability scanning. |
| cargo-vet | [mozilla/cargo-vet](https://github.com/mozilla/cargo-vet) | Dependency audit evidence. |
| cargo-supply-chain | [package](https://crates.io/crates/cargo-supply-chain) | Dependency author/owner inspection. |
| cargo-cyclonedx | [package](https://crates.io/crates/cargo-cyclonedx) | Software bill of materials. |
| cargo-about | [package](https://crates.io/crates/cargo-about) | License reporting. |
| cargo-dist / dist | [axodotdev/cargo-dist](https://github.com/axodotdev/cargo-dist) | Package and release binaries. |
| cargo-release | [package](https://crates.io/crates/cargo-release) | Release/version workflows. |
| release-plz | [package](https://crates.io/crates/release-plz) | Automated releases. |
| cargo-deb | [package](https://crates.io/crates/cargo-deb) | Debian packages. |
| cargo-generate-rpm | [package](https://crates.io/crates/cargo-generate-rpm) | RPM packages. |
| diffoscope | [diffoscope](https://diffoscope.org/) | Detailed build artifact comparison. |
| reprotest | [reproducible-builds](https://reproducible-builds.org/tools/) | Build reproducibility under varying environments. |

## 9. Cross compilation, alternative orchestration and native interop

| Tool | Source | Role |
|---|---|---|
| cross | [cross-rs/cross](https://github.com/cross-rs/cross) | Containerized cross compilation. |
| cargo-zigbuild | [package](https://crates.io/crates/cargo-zigbuild) | Use Zig toolchain for cross linking. |
| Zig | [ziglang/zig](https://github.com/ziglang/zig) | Native compiler/linking toolchain; not a Rust frontend. |
| cargo-xwin | [package](https://crates.io/crates/cargo-xwin) | Cross compile to Windows MSVC targets. |
| xwin | [package](https://crates.io/crates/xwin) | Windows SDK/CRT toolchain preparation; separate SDK license constraints. |
| cargo-ndk | [package](https://crates.io/crates/cargo-ndk) | Android NDK builds. |
| wasm-pack | [rustwasm/wasm-pack](https://github.com/rustwasm/wasm-pack) | WebAssembly packaging. |
| wasm-bindgen | [wasm-bindgen](https://github.com/wasm-bindgen/wasm-bindgen) | Rust/JavaScript WASM bindings. |
| wasm-tools | [bytecodealliance/wasm-tools](https://github.com/bytecodealliance/wasm-tools) | WASM binary tooling and validation. |
| Binaryen / wasm-opt | [WebAssembly/binaryen](https://github.com/WebAssembly/binaryen) | Optimize WebAssembly binaries; measure runtime and output. |
| cargo-component | [bytecodealliance/cargo-component](https://github.com/bytecodealliance/cargo-component) | WASM component builds. |
| wit-bindgen | [bytecodealliance/wit-bindgen](https://github.com/bytecodealliance/wit-bindgen) | Component interface bindings. |
| cc-rs | [package](https://crates.io/crates/cc) | Compile native C/C++ from build.rs. |
| cmake-rs | [package](https://crates.io/crates/cmake) | Invoke CMake from Cargo build scripts. |
| pkg-config-rs | [package](https://crates.io/crates/pkg-config) | Native dependency detection. |
| bindgen | [rust-lang/rust-bindgen](https://github.com/rust-lang/rust-bindgen) | Generate Rust FFI declarations from C/C++ headers. |
| cbindgen | [mozilla/cbindgen](https://github.com/mozilla/cbindgen) | Generate C/C++ headers from Rust APIs. |
| cxx | [dtolnay/cxx](https://github.com/dtolnay/cxx) | Safe Rust/C++ bridge generation. |
| autocxx | [google/autocxx](https://github.com/google/autocxx) | C++ bindings for Rust. |
| UniFFI | [mozilla/uniffi-rs](https://github.com/mozilla/uniffi-rs) | Foreign language bindings generation. |
| PyO3 / maturin | [PyO3](https://github.com/PyO3/pyo3), [maturin](https://github.com/PyO3/maturin) | Python extension builds and packaging. |
| napi-rs | [napi-rs/napi-rs](https://github.com/napi-rs/napi-rs) | Node.js native module tooling. |
| Bazel / rules_rust | [Bazel](https://github.com/bazelbuild/bazel), [rules_rust](https://github.com/bazelbuild/rules_rust) | Hermetic build and remote cache experiments. |
| Buck2 | [facebook/buck2](https://github.com/facebook/buck2) | Rust-written build system with Rust rules and incremental graph. |
| Pants | [pantsbuild/pants](https://github.com/pantsbuild/pants) | Multi-language build orchestration; check Rust support for chosen version. |
| Nix / Crane | [Nix](https://github.com/NixOS/nix), [Crane](https://github.com/ipetkov/crane) | Reproducible dependency/build derivations and shared store. |
| cargo2nix | [cargo2nix/cargo2nix](https://github.com/cargo2nix/cargo2nix) | Translate Cargo projects to Nix builds. |
| buildbarn | [buildbarn](https://github.com/buildbarn) | Remote build execution/cache infrastructure. |
| BuildKit | [moby/buildkit](https://github.com/moby/buildkit) | Container build caching, including Cargo workflow experiments. |

## 10. Compression, storage and memory primitives for CRust research

These are candidate building blocks, not confirmed direct rustc dependencies. Use them to construct controlled experiments. Do not assume a cryptographic hash alone proves compiler compatibility.

| Project | Source | Candidate use |
|---|---|---|
| Zstandard / zstd-rs | [zstd](https://github.com/facebook/zstd), [Rust package](https://crates.io/crates/zstd) | Fast lossless compression with selectable levels and dictionaries. |
| LZ4 / lz4_flex | [lz4](https://github.com/lz4/lz4), [Rust package](https://crates.io/crates/lz4_flex) | Low-latency compression and decompression. |
| flate2 / miniz_oxide | [flate2](https://crates.io/crates/flate2), [miniz_oxide](https://crates.io/crates/miniz_oxide) | DEFLATE compatibility experiments. |
| Brotli | [Rust package](https://crates.io/crates/brotli) | Alternative compression ratio/speed comparisons. |
| BLAKE3 | [BLAKE3-team/BLAKE3](https://github.com/BLAKE3-team/BLAKE3) | Fast content hashing for duplicate discovery and integrity. |
| SHA-2 | [package](https://crates.io/crates/sha2) | Interoperable content integrity hashing. |
| xxHash | [xxhash-rust](https://crates.io/crates/xxhash-rust) | Fast non-cryptographic filtering, not untrusted cache integrity. |
| memmap2 | [package](https://crates.io/crates/memmap2) | Mapped file access; benchmark paging and lifetimes. |
| object | [package](https://crates.io/crates/object) | Read/write object file formats. |
| gimli / addr2line | [gimli](https://crates.io/crates/gimli), [addr2line](https://crates.io/crates/addr2line) | DWARF and debug information inspection. |
| goblin | [package](https://crates.io/crates/goblin) | ELF/PE/Mach-O parsing. |
| redb | [package](https://crates.io/crates/redb) | Embedded key/value metadata index prototype. |
| SQLite / rusqlite | [SQLite](https://www.sqlite.org/), [rusqlite](https://crates.io/crates/rusqlite) | Transactional cache metadata and measurements. |
| rkyv | [package](https://crates.io/crates/rkyv) | Zero-copy serialization experiments; not drop-in compiler format. |
| postcard / bincode | [postcard](https://crates.io/crates/postcard), [bincode](https://crates.io/crates/bincode) | Compact encoding research; verify maintenance and format guarantees. |
| tempfile | [package](https://crates.io/crates/tempfile) | Temporary file lifecycle and atomic write workflows. |
| walkdir / ignore | [walkdir](https://crates.io/crates/walkdir), [ignore](https://crates.io/crates/ignore) | Artifact inventory and traversal. |
| rayon | [rayon-rs/rayon](https://github.com/rayon-rs/rayon) | CPU-parallel hashing or analysis with bounded concurrency. |
| crossbeam | [crossbeam-rs/crossbeam](https://github.com/crossbeam-rs/crossbeam) | Concurrent structures and work scheduling. |
| tracing | [tokio-rs/tracing](https://github.com/tokio-rs/tracing) | Structured telemetry for CRust. |
| jemalloc / mimalloc | [jemalloc](https://github.com/jemalloc/jemalloc), [mimalloc](https://github.com/microsoft/mimalloc) | Alternative allocator experiments; benchmark rather than assume benefit. |
| bumpalo / smallvec / thin-vec | [bumpalo](https://crates.io/crates/bumpalo), [smallvec](https://crates.io/crates/smallvec), [thin-vec](https://crates.io/crates/thin-vec) | Allocation and compact data representation experiments. |
| Btrfs / OpenZFS | [Btrfs](https://btrfs.readthedocs.io/), [OpenZFS](https://github.com/openzfs/zfs) | Filesystem compression and copy-on-write baseline; not compiler optimization itself. |
| restic / Borg | [restic](https://github.com/restic/restic), [Borg](https://github.com/borgbackup/borg) | Content-addressed/deduplicated backup design references, not live artifact caches. |

## 11. Greek/Roman name search index and representative Rust projects

The original remembered project is unresolved. Do not confuse sound-alike projects with compiler optimization software.

| Name | Source | What it is |
|---|---|---|
| Polonius | [repository](https://github.com/rust-lang/polonius) | Borrow-checking research, directly relevant to rustc. |
| Aeneas / Charon / Eurydice | [project family](https://aeneasverif.github.io/projects/) | Verification, MIR extraction, Rust-to-C translation. |
| Soteria | [docs](https://soteria-tools.com/docs) | Symbolic execution. |
| Argus | [repository](https://github.com/cognitive-engineering-lab/argus) | Trait error analysis. |
| Ariadne | [package](https://crates.io/crates/ariadne) | Compiler-style diagnostic rendering library. |
| Moira | [earlier candidate](https://github.com/tpt-solutions/tpt-moira) | Experimental compiler, claims not independently benchmarked here. |
| Verus | [repository](https://github.com/verus-lang/verus) | Verification; rejected as remembered name. |
| Rome / Biome | [Rome](https://github.com/rome/tools), [Biome](https://github.com/biomejs/biome) | JS/TS tooling written in Rust; Rome was an earlier project. |
| Dioxus | [repository](https://github.com/DioxusLabs/dioxus) | UI framework; rejected as remembered name. |
| Eudoxus | [earlier candidate](https://github.com/uclid-org/eudoxus) | Formal modeling, not general Rust compilation. |
| Dionysos | [earlier candidate](https://github.com/dfir-dd/dionysos) | Cybersecurity scanner, not rustc. |
| Eunomia | [organization](https://github.com/eunomia-bpf) | eBPF observability ecosystem, not a Rust compiler. |
| Daedalus | [repository](https://github.com/GaloisInc/daedalus) | Data description/parser compiler, not general rustc. |
| Aletheia | [repository](https://github.com/eddinos2/aletheia) | Binary analysis project; name shared by other software. |
| Electrolysis / Creusot | [Electrolysis](https://github.com/Kha/electrolysis), [Creusot](https://github.com/creusot-rs/creusot) | Verification research; see section 7. |
| Dionysius / Eunoxis | No confirmed exact match | Search terms to preserve for future discovery. |

### 11.1 Representative application ecosystem: benchmark inputs, not core compiler tools

| Project | Source | Why benchmark it |
|---|---|---|
| Tokio | [tokio-rs/tokio](https://github.com/tokio-rs/tokio) | Async runtime; feature combinations and test builds. |
| futures | [rust-lang/futures-rs](https://github.com/rust-lang/futures-rs) | Generic async abstractions. |
| async-std | [package](https://crates.io/crates/async-std) | Alternative async ecosystem; review status. |
| smol | [smol-rs/smol](https://github.com/smol-rs/smol) | Smaller async workload. |
| serde / serde_json | [serde](https://github.com/serde-rs/serde), [JSON](https://github.com/serde-rs/json) | Derive macros, generics, metadata. |
| syn / quote | [syn](https://github.com/dtolnay/syn), [quote](https://github.com/dtolnay/quote) | Proc macro frontend costs. |
| regex | [rust-lang/regex](https://github.com/rust-lang/regex) | Library compilation and feature variants. |
| rayon | [rayon](https://github.com/rayon-rs/rayon) | Parallel generic code. |
| axum / hyper / tower | [axum](https://github.com/tokio-rs/axum), [hyper](https://github.com/hyperium/hyper), [tower](https://github.com/tower-rs/tower) | Async service and middleware graphs. |
| actix-web | [actix/actix-web](https://github.com/actix/actix-web) | Alternative web stack. |
| reqwest / rustls | [reqwest](https://github.com/seanmonstar/reqwest), [rustls](https://github.com/rustls/rustls) | Networking, TLS and native/build feature combinations. |
| sqlx / Diesel | [sqlx](https://github.com/launchbadge/sqlx), [Diesel](https://github.com/diesel-rs/diesel) | Database macros and feature matrix. |
| clap | [clap-rs/clap](https://github.com/clap-rs/clap) | Macro and feature-rich CLI. |
| ripgrep | [BurntSushi/ripgrep](https://github.com/BurntSushi/ripgrep) | Practical CLI and release binary. |
| Bevy / wgpu | [Bevy](https://github.com/bevyengine/bevy), [wgpu](https://github.com/gfx-rs/wgpu) | Large graphics/game dependency graphs. |
| Servo | [servo/servo](https://github.com/servo/servo) | Large browser engine and native build dependencies; stress test. |
| Tauri / Dioxus | [Tauri](https://github.com/tauri-apps/tauri), [Dioxus](https://github.com/DioxusLabs/dioxus) | Cross-platform application and macro-heavy UI builds. |
| Polars / DataFusion | [Polars](https://github.com/pola-rs/polars), [DataFusion](https://github.com/apache/datafusion) | Large generic data-processing graphs. |
| Arrow | [apache/arrow-rs](https://github.com/apache/arrow-rs) | Generic data representations and SIMD. |
| Burn / Candle | [Burn](https://github.com/tracel-ai/burn), [Candle](https://github.com/huggingface/candle) | ML compilation and optional native/GPU features. |
| Wasmtime | [repository](https://github.com/bytecodealliance/wasmtime) | Compiler/runtime stress test. |
| rust-analyzer / Cargo / rustc | [rust-analyzer](https://github.com/rust-lang/rust-analyzer), [Cargo](https://github.com/rust-lang/cargo), [rustc](https://github.com/rust-lang/rust) | Self-hosting and tooling workloads; rustc bootstrap is a separate benchmark. |
| MacroCrawler | User-owned workload; no public repository assumed | Real-world private stress test, separate from public reproducible benchmark set. |

## 12. Exact reproducible inventory of any pinned Rust revision

No hand-written list can guarantee every transitive dependency. Generate a versioned inventory from the compiler source and the selected toolchain instead. The commands are illustrative Linux shell commands, not executed in this research session. Do not initialize all large submodules on a small USB without checking free space.

```bash
# On an SSD with enough space, select a particular release or commit.
git clone --depth 1 https://github.com/rust-lang/rust.git rust-src
cd rust-src
git rev-parse HEAD > rust-revision.txt
git show HEAD:.gitmodules > rust-submodules.txt
git ls-tree -r HEAD | awk '$1 == "160000"' > rust-gitlinks.txt
git ls-tree -r --name-only HEAD | grep -E '(^|/)Cargo\.toml$' > rust-manifests.txt
git ls-tree -r --name-only HEAD | grep -E '(^|/)Cargo\.lock$' > rust-lockfiles.txt
find compiler src/tools library src/bootstrap -name Cargo.toml -print | sort > present-manifests.txt
rustc -Vv > installed-rustc.txt
cargo -Vv > installed-cargo.txt
rustup show > installed-toolchains.txt
rustup component list --installed > installed-components.txt
```

The default clone above records main at checkout time; for reproducibility choose and check out a specific tag/commit first. Git tree commands do not descend into submodule contents. Initialize only needed submodules according to the official build guide, then recurse in those repositories. Use `cargo metadata --locked --format-version 1 --manifest-path PATH` for each selected workspace after obtaining its dependencies. Add `--filter-platform TARGET` for platform-scoped graphs; record features and host dependencies separately. Offline mode may fail unless dependencies have already been downloaded. Cargo.lock lists resolved packages, not necessarily every package actually compiled in a particular configuration. Capture bootstrap logs and Cargo JSON compiler-artifact events to identify actual invocation/output edges. Native C/C++ build systems, tools called by build.rs, dynamic system libraries and CI dependencies need separate inspection.

Recommended inventory columns: revision, package/tool, upstream source, role, direct/transitive, host/target, enabled features, license, artifact paths, measured bytes, measured build time, required/optional, and evidence. Keep this generated census separate from the curated atlas.

## 13. CRust research priorities: where to modify and what to measure

| Priority | Layer | First experiment | Main risk |
|---|---|---|---|
| P0 | Measurement | Inventory all target/build/cache files; record peak and retained bytes. | Inaccurate accounting of shared/hard-linked/sparse files. |
| P0 | Baseline | rustc-perf + actual workload matrix; repeat clean, warm and edited builds. | Confounding hardware, flags and filesystem differences. |
| P1 | Cargo | Safe quota-aware cache eviction and per-unit retention; coordinate with upstream cache design. | Deleting needed artifacts, concurrency and invalidation. |
| P1 | Metadata | Measure duplicate rmeta/rlib metadata and upstream embedding work. | Compiler format and pipeline compatibility. |
| P1 | Dependency graph | Avoid unnecessary dependencies, feature/version builds where semantically valid. | Incorrect feature unification or changed behavior. |
| P1 | Codegen/linker | Compare LLVM, Cranelift, TPDE and supported linkers. | Runtime quality and compatibility trade-offs. |
| P2 | Incremental cache | Compress cold artifacts, retain hot ones, compare recomputation cost. | Slow rebuilds, stale cache, extra disk during compression. |
| P2 | Query engine | Profile redundant allocations, repeated work and large data structures. | Correctness bugs and cross-crate invalidation. |
| P2 | Debug data | Measure debug formats and split/compressed debug information. | Loss of debugging usability. |
| P3 | Generics / LLVM | Reduce redundant codegen or identical specialization work. | ABI, symbols, semantics, and optimizer interactions. |
| P3 | Bootstrap | Optimize repeated self-hosting builds separately. | Comparing stage1 vs stage2 as if equivalent. |

### 13.1 Proposed performance contract (research goals, not promises)

- Maximum configured storage budgets: 128 GB, 64 GB, 32 GB, 16 GB and 10 GB; test representative projects and report failures. A physical 128 GB drive offers less than 128 GiB and must reserve filesystem/operational space.
- Report peak allocated bytes, final allocated bytes, logical bytes, bytes read/written, CPU time, wall time, peak process-tree memory, final binary size, test outcomes and runtime benchmarks. Include Cargo home, toolchain, temp files and remote cache as separate scopes; report combined local usage too.
- Measure both cold and warm caches, no-op rebuild, one-file edit, feature changes, branch changes, toolchain change, clean release and test builds. Pin versions, target, profiles, lockfiles, CPU job count, allocator, linker, and filesystem. Keep identical correctness/debugging requirements when claiming efficiency gains.
- Use several repetitions and report dispersion. Record cache misses as well as hits. Rebuilding instead of retaining is a trade-off; reduced retained space does not imply reduced peak space or reduced time.
- Hard storage enforcement requires a safe admission/eviction strategy and accounting for in-flight writes; if essential data cannot fit, fail cleanly with an explanation. Never promise arbitrary projects fit in 10 GB.
- Treat cache contents as untrusted when shared across trust boundaries. Keys must include every relevant compiler/toolchain/target/flag/input identity. Use atomic publication, locking, integrity checks, crash recovery and corruption tests. Never hardlink mutable artifacts merely because their current bytes match.
- Keep source and results on the USB if desired; execute high-write benchmark builds on an SSD and use a constrained filesystem or quota to simulate USB capacity. Benchmark the actual USB separately if desired, never assume its I/O reflects rustc algorithmic performance.

### 13.2 Proposed milestone order

1. **CRust census**: read-only analyzer, CSV/JSON output, peak-space sampling, duplicate detection and comparison reports.
2. **CRust benchmarks**: baseline across Serde, Tokio, Cargo, Bevy, Servo and selected rustc-perf cases; add Rust bootstrap separately.
3. **CRust cache experiments**: bounded cache, compression/deduplication, regeneration cost and correctness; start outside Cargo with disposable build data.
4. **CRust Cargo experiments**: coordinate with upstream maintainers; implement narrowly scoped changes with tests.
5. **CRust rustc experiments**: profile-driven improvements in metadata, serialization, allocation, query invalidation or codegen.
6. **Upstream contribution**: reproduce results, follow contributor policy, avoid unsupported performance claims. Check current AI-assistance policies before submitting code.

## 14. Primary sources and further discovery

The following official sources were consulted for the core architecture, self-build tools, profiling, and storage roadmap. The broad third-party lists are a curated starting inventory, not a per-repository maintenance audit.

- [Rust workspace manifest](https://github.com/rust-lang/rust/blob/main/Cargo.toml)
- [Rust Git submodules](https://github.com/rust-lang/rust/blob/main/.gitmodules)
- [Rust bootstrap README](https://github.com/rust-lang/rust/blob/main/src/bootstrap/README.md)
- [Rust compiler source layout](https://rustc-dev-guide.rust-lang.org/compiler-src.html)
- [Build and run the compiler](https://rustc-dev-guide.rust-lang.org/building/how-to-build-and-run.html)
- [Bootstrapping stages](https://rustc-dev-guide.rust-lang.org/building/bootstrapping/what-bootstrapping-does.html)
- [Compiler code generation](https://rustc-dev-guide.rust-lang.org/backend/codegen.html)
- [Profiling the compiler](https://rustc-dev-guide.rust-lang.org/profiling.html)
- [Rust benchmark suite](https://rustc-dev-guide.rust-lang.org/profiling/with-rustc-perf.html)
- [Optimized compiler distribution builds](https://rustc-dev-guide.rust-lang.org/building/optimized-build.html)
- [Cargo build performance guide](https://doc.rust-lang.org/cargo/guide/build-performance.html)
- [Cargo third-party subcommands directory](https://github.com/rust-lang/cargo/wiki/Third-party-cargo-subcommands)
- [Target directory size reduction goal](https://goals.rust-lang.org/2026/target-dir-size.html)
- [Cargo cross-workspace cache goal](https://goals.rust-lang.org/2026/cargo-cross-workspace-cache.html)
- [Cache tracking issue](https://github.com/rust-lang/goals/issues/626)
- [Target size contributor opportunities](https://goals.rust-lang.org/2026/contributors.html)
- [2025 compiler performance survey](https://blog.rust-lang.org/2025/09/10/rust-compiler-performance-survey-2025-results/)
- [Rust 1.100 release and build directory layout](https://blog.rust-lang.org/2026/11/12/Rust-1.100.0/)
- [Experimental TPDE goal](https://goals.rust-lang.org/2026/tpde.html)
- [GCC Rust overview](https://blog.rust-lang.org/2024/11/07/gccrs-an-alternative-compiler-for-rust/)
- [RAPx analysis documentation](https://safer-rust.github.io/RAPx-Book/)
- [Aeneas project family](https://aeneasverif.github.io/projects/)
- [Rust formal methods tool index](https://fmtools.fyi/inputs/rust/)
- [Awesome Rust discovery catalog](https://github.com/rust-unofficial/awesome-rust)
- [Rust organizations](https://github.com/rust-lang), [rust-lang compiler team](https://www.rust-lang.org/governance/teams/compiler), [crates.io](https://crates.io/), [lib.rs](https://lib.rs/)
- [Rust AI contribution policy](https://forge.rust-lang.org/policies/llm-usage.html)

**Limitations:** The direct Rust repository tool and submodule listing is grounded in a retrieved main-branch snapshot, not a pinned local clone. Community projects may have changed names, owners, licensing or maintenance status. No code was built, installed, executed or benchmarked. The exact Greek-named project remains unidentified. CRust priorities and target budgets are proposed engineering choices, not measured results or upstream commitments.
