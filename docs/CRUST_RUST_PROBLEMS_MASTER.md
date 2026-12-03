# CRust — Master Register of 84 Rust Problem Areas

> **Scope note:** This is the 84-item research inventory from our CRust design discussions, **not an official Rust defect count**. Entries are a mixture of verified long-running concerns, performance trade-offs, open research questions, historical issues, and subjective developer-experience problems. A change in one compiler version may already have improved some of them. Validate individually against upstream before labeling any as a confirmed defect.

## Decision framework

- **CRust direct:** build artifacts, compilation time, Cargo caching, metadata, compiler RAM, binary size and measured resource budgets.
- **CRust adjacent:** diagnostics, async code efficiency, tooling integration, dependency and supply-chain observability.
- **Outside core CRust:** redesigning Rust syntax, language governance, cross-language standardization, fixing the global maintainer economy.
- **Safety:** do not skip a rebuild solely because rustdoc output or user-provided interface hash is unchanged. rustc owns codegen and reuse correctness.

## Inventory

### Compiler execution and compilation time

**Primary owner:** Compiler / Perf  
**CRust priority:** High

| # | Problem / research hypothesis | CRust approach |
|---:|---|---|
| 1 | Slow clean compilation | Trace actual compiler work and compare clean, warm and edit builds; propose upstream changes only after benchmarks. |
| 2 | Slow incremental compilation | Trace actual compiler work and compare clean, warm and edit builds; propose upstream changes only after benchmarks. |
| 3 | Unnecessary downstream crate recompilation | Trace actual compiler work and compare clean, warm and edit builds; propose upstream changes only after benchmarks. |
| 4 | Incomplete parallelization within individual crates | Trace actual compiler work and compare clean, warm and edit builds; propose upstream changes only after benchmarks. |
| 5 | Computationally expensive trait resolution | Trace actual compiler work and compare clean, warm and edit builds; propose upstream changes only after benchmarks. |
| 6 | Expensive generic monomorphization | Trace actual compiler work and compare clean, warm and edit builds; propose upstream changes only after benchmarks. |
| 7 | Expensive procedural macro execution | Trace actual compiler work and compare clean, warm and edit builds; propose upstream changes only after benchmarks. |
| 8 | Slow linking and limited incremental linking | Trace actual compiler work and compare clean, warm and edit builds; propose upstream changes only after benchmarks. |
| 9 | Heavyweight LLVM processing in development builds | Trace actual compiler work and compare clean, warm and edit builds; propose upstream changes only after benchmarks. |
| 10 | Limited coordination of parallel compilation | Trace actual compiler work and compare clean, warm and edit builds; propose upstream changes only after benchmarks. |
| 11 | Compilation of unused dependency functionality | Trace actual compiler work and compare clean, warm and edit builds; propose upstream changes only after benchmarks. |
| 12 | Diminishing returns from compiler micro-optimizations | Trace actual compiler work and compare clean, warm and edit builds; propose upstream changes only after benchmarks. |

### Storage and disk efficiency

**Primary owner:** Storage / Cargo  
**CRust priority:** Highest

| # | Problem / research hypothesis | CRust approach |
|---:|---|---|
| 13 | Large target directories | Measure artifact bytes and lifetime; evaluate deduplication, eviction, compression and bounded caches. |
| 14 | Duplicated compiler metadata | Measure artifact bytes and lifetime; evaluate deduplication, eviction, compression and bounded caches. |
| 15 | Large incremental compilation artifacts | Measure artifact bytes and lifetime; evaluate deduplication, eviction, compression and bounded caches. |
| 16 | Large debugging information files | Measure artifact bytes and lifetime; evaluate deduplication, eviction, compression and bounded caches. |
| 17 | Duplicate artifacts across projects | Measure artifact bytes and lifetime; evaluate deduplication, eviction, compression and bounded caches. |
| 18 | Duplicate artifacts across build configurations | Measure artifact bytes and lifetime; evaluate deduplication, eviction, compression and bounded caches. |
| 19 | Accumulation of obsolete artifacts | Measure artifact bytes and lifetime; evaluate deduplication, eviction, compression and bounded caches. |
| 20 | Incomplete automated artifact garbage collection | Measure artifact bytes and lifetime; evaluate deduplication, eviction, compression and bounded caches. |
| 21 | Lack of build-storage budget enforcement | Measure artifact bytes and lifetime; evaluate deduplication, eviction, compression and bounded caches. |
| 22 | Storage-heavy continuous integration caches | Measure artifact bytes and lifetime; evaluate deduplication, eviction, compression and bounded caches. |
| 23 | Disk consumption across Git branches/worktrees | Measure artifact bytes and lifetime; evaluate deduplication, eviction, compression and bounded caches. |
| 24 | Storage requirements when building rustc itself | Measure artifact bytes and lifetime; evaluate deduplication, eviction, compression and bounded caches. |

### Cargo and build management

**Primary owner:** Cargo / Cache  
**CRust priority:** Highest

| # | Problem / research hypothesis | CRust approach |
|---:|---|---|
| 25 | Incomplete cross-workspace compilation caching | Profile Cargo invocation, cache behavior and dependency graph; coordinate with Cargo maintainers. |
| 26 | Limited artifact sharing between build modes | Profile Cargo invocation, cache behavior and dependency graph; coordinate with Cargo maintainers. |
| 27 | Cargo and IDE lock contention | Profile Cargo invocation, cache behavior and dependency graph; coordinate with Cargo maintainers. |
| 28 | Unnecessary build-script execution in some situations | Profile Cargo invocation, cache behavior and dependency graph; coordinate with Cargo maintainers. |
| 29 | Complicated dependency feature resolution | Profile Cargo invocation, cache behavior and dependency graph; coordinate with Cargo maintainers. |
| 30 | Duplicate dependency versions | Profile Cargo invocation, cache behavior and dependency graph; coordinate with Cargo maintainers. |
| 31 | Insufficient build bottleneck diagnostics | Profile Cargo invocation, cache behavior and dependency graph; coordinate with Cargo maintainers. |
| 32 | System-library and native dependency build complexity | Profile Cargo invocation, cache behavior and dependency graph; coordinate with Cargo maintainers. |

### Compiler memory and generated code

**Primary owner:** Memory / Codegen  
**CRust priority:** High

| # | Problem / research hypothesis | CRust approach |
|---:|---|---|
| 33 | High peak compiler RAM usage | Measure peak memory or binary size; test compiler/codegen improvements with correctness checks. |
| 34 | Overlarge compiler-internal data structures | Measure peak memory or binary size; test compiler/codegen improvements with correctness checks. |
| 35 | Unnecessary internal copies and allocations | Measure peak memory or binary size; test compiler/codegen improvements with correctness checks. |
| 36 | Memory-heavy parallel compilation | Measure peak memory or binary size; test compiler/codegen improvements with correctness checks. |
| 37 | Duplicated monomorphized machine code | Measure peak memory or binary size; test compiler/codegen improvements with correctness checks. |
| 38 | Large binaries for some workloads | Measure peak memory or binary size; test compiler/codegen improvements with correctness checks. |
| 39 | Memory bloat of async futures | Measure peak memory or binary size; test compiler/codegen improvements with correctness checks. |
| 40 | Inefficient async state-machine generation | Measure peak memory or binary size; test compiler/codegen improvements with correctness checks. |
| 41 | Difficulties with dynamic linking guarantees | Measure peak memory or binary size; test compiler/codegen improvements with correctness checks. |
| 42 | Limited automatic code outlining | Measure peak memory or binary size; test compiler/codegen improvements with correctness checks. |

### Language architecture

**Primary owner:** Rust language team  
**CRust priority:** Low (mostly outside CRust)

| # | Problem / research hypothesis | CRust approach |
|---:|---|---|
| 43 | Steep learning curve | **Not a CRust fix by default**; improve diagnostics only, coordinate with language team. |
| 44 | Complex ownership and borrowing rules | **Not a CRust fix by default**; improve diagnostics only, coordinate with language team. |
| 45 | Complicated lifetime relationships | **Not a CRust fix by default**; improve diagnostics only, coordinate with language team. |
| 46 | Increasing language complexity | **Not a CRust fix by default**; improve diagnostics only, coordinate with language team. |
| 47 | Unstable or incomplete trait specialization | **Not a CRust fix by default**; improve diagnostics only, coordinate with language team. |
| 48 | Limitations of const generics for some use cases | **Not a CRust fix by default**; improve diagnostics only, coordinate with language team. |
| 49 | Difficulty expressing self-referential data structures | **Not a CRust fix by default**; improve diagnostics only, coordinate with language team. |
| 50 | Known type-system soundness issues | **Not a CRust fix by default**; improve diagnostics only, coordinate with language team. |

### Asynchronous programming

**Primary owner:** Language / async ecosystem  
**CRust priority:** Adjacent

| # | Problem / research hypothesis | CRust approach |
|---:|---|---|
| 51 | Complex async programming model | Optional specialized optimization research; benchmark before changing generated async code. |
| 52 | Fragmentation among async runtimes | Optional specialized optimization research; benchmark before changing generated async code. |
| 53 | Gaps between async and synchronous APIs | Optional specialized optimization research; benchmark before changing generated async code. |
| 54 | Dynamic dispatch limitations for async traits | Optional specialized optimization research; benchmark before changing generated async code. |
| 55 | Unresolved async destruction semantics | Optional specialized optimization research; benchmark before changing generated async code. |
| 56 | Complex cancellation and pinning semantics | Optional specialized optimization research; benchmark before changing generated async code. |

### Development tools and debugging

**Primary owner:** Tooling / Diagnostics  
**CRust priority:** Adjacent

| # | Problem / research hypothesis | CRust approach |
|---:|---|---|
| 57 | High rust-analyzer resource use in large projects | Offer measurement/reporting and integrations with existing tools; avoid inventing a debugger. |
| 58 | Uneven debugger support across platforms | Offer measurement/reporting and integrations with existing tools; avoid inventing a debugger. |
| 59 | Difficulty debugging optimized code | Offer measurement/reporting and integrations with existing tools; avoid inventing a debugger. |
| 60 | Incomplete visibility into build bottlenecks | Offer measurement/reporting and integrations with existing tools; avoid inventing a debugger. |
| 61 | Occasionally complex compiler diagnostics | Offer measurement/reporting and integrations with existing tools; avoid inventing a debugger. |
| 62 | Fragmented performance profiling tooling | Offer measurement/reporting and integrations with existing tools; avoid inventing a debugger. |

### Security and dependency management

**Primary owner:** Supply chain  
**CRust priority:** Adjacent

| # | Problem / research hypothesis | CRust approach |
|---:|---|---|
| 63 | Dependency supply-chain attacks | Use reproducible pinning, verified checksums, license evidence and isolated builds; not full security certification. |
| 64 | Build scripts and proc macros executing untrusted code | Use reproducible pinning, verified checksums, license evidence and isolated builds; not full security certification. |
| 65 | Abandoned dependencies | Use reproducible pinning, verified checksums, license evidence and isolated builds; not full security certification. |
| 66 | Security bugs in unsafe Rust code | Use reproducible pinning, verified checksums, license evidence and isolated builds; not full security certification. |
| 67 | Incomplete integrated SBOM workflows | Use reproducible pinning, verified checksums, license evidence and isolated builds; not full security certification. |

### Ecosystem interoperability

**Primary owner:** Ecosystem  
**CRust priority:** Outside core scope

| # | Problem / research hypothesis | CRust approach |
|---:|---|---|
| 68 | Fragmented native GUI ecosystem | Maintain interop and toolchain compatibility; no promise to solve entire ecosystem. |
| 69 | Complex C++ interoperability | Maintain interop and toolchain compatibility; no promise to solve entire ecosystem. |
| 70 | No stable general-purpose Rust ABI | Maintain interop and toolchain compatibility; no promise to solve entire ecosystem. |
| 71 | Cross-compilation difficulties on some targets | Maintain interop and toolchain compatibility; no promise to solve entire ecosystem. |
| 72 | Uneven libraries across application domains | Maintain interop and toolchain compatibility; no promise to solve entire ecosystem. |

### Specification and verification

**Primary owner:** Language / verification  
**CRust priority:** Mostly outside scope

| # | Problem / research hypothesis | CRust approach |
|---:|---|---|
| 73 | Incomplete end-to-end formal specification | Consume upstream verification evidence; never claim full formal correctness from hashes. |
| 74 | Unresolved unsafe-code semantics | Consume upstream verification evidence; never claim full formal correctness from hashes. |
| 75 | Difficulty building compatible alternative compilers | Consume upstream verification evidence; never claim full formal correctness from hashes. |
| 76 | Incomplete high-assurance/certification tooling | Consume upstream verification evidence; never claim full formal correctness from hashes. |

### Governance and organizational capacity

**Primary owner:** Rust governance  
**CRust priority:** Outside CRust engineering scope

| # | Problem / research hypothesis | CRust approach |
|---:|---|---|
| 77 | Insufficient funding for some infrastructure goals | Organizational—not fixed by compression; contribute focused upstream patches and documentation. |
| 78 | Shortage of qualified compiler maintainers | Organizational—not fixed by compression; contribute focused upstream patches and documentation. |
| 79 | Limited review capacity | Organizational—not fixed by compression; contribute focused upstream patches and documentation. |
| 80 | Lengthy consensus and stabilization processes | Organizational—not fixed by compression; contribute focused upstream patches and documentation. |
| 81 | Historical leadership and moderation disputes | Organizational—not fixed by compression; contribute focused upstream patches and documentation. |
| 82 | Maintainer burnout risk | Organizational—not fixed by compression; contribute focused upstream patches and documentation. |
| 83 | Uneven engineering priorities | Organizational—not fixed by compression; contribute focused upstream patches and documentation. |
| 84 | Reliance on volunteer and corporate-backed contributors | Organizational—not fixed by compression; contribute focused upstream patches and documentation. |

## Milestones that can be demonstrated

| CRust milestone | Measurable acceptance criteria |
|---|---|
| M1 — Evidence collection | Repeatable clean / warm / edited Cargo builds with time, disk, peak RAM and rustc version recorded |
| M2 — Storage lifecycle | Separate live/obsolete/cacheable artifacts; report recoverable bytes and correctness-safe alternatives |
| M3 — Real source provenance | Pin upstream code to commits, verify archive SHA-256 and license evidence, generate notices |
| M4 — Proof of reduction | Show tested decrease on agreed benchmark suite; report slowdowns and regressions too |
| M5 — Compiler integration | Upstream-reviewed compiler-derived hashes; never assume public API equivalence implies binary compatibility |

## Primary upstream references (starting points, not proof for every row)

- [Rust Project Goals](https://rust-lang.github.io/rust-project-goals/)
- [Cargo repository](https://github.com/rust-lang/cargo)
- [rustc performance suite](https://github.com/rust-lang/rustc-perf)
- [Rust compiler repository](https://github.com/rust-lang/rust)
- [Rust language reference](https://doc.rust-lang.org/reference/)
- [Rust Forge](https://forge.rust-lang.org/)
- [CRust ecosystem atlas](RUST_ECOSYSTEM_ATLAS.md)

**Licensing:** this inventory documents research questions. It is not a substitute for checking each upstream repository license and contributor policy.
