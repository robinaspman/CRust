# CRust 23.11 — Cold rebuilds timed from cold builds (2026-12-02)

- `cargo crust predict --cold` (`engine::slowest_units`): each crate timed from its slowest timing on record, which
  is its cold compile once one is in the history. APIPlanner passes it when a `[profile]` table changed since the
  last good build (dependents get a new build key and compile without their incremental cache). The 2026-12-02
  profile edit: warm estimate 13.5 min, cold 36.0 min, real 33.7 min (in-sample: that build is now the history's
  cold record; the next cold rebuild is the real test). Warm predictions are unchanged.
- 1 new test (179 + 14).

# CRust 23.10 — Codegen plan, and profile edits in predict (2026-12-02)

- `cargo crust codegen-plan [--html REPORT] [--manifest Cargo.toml] [--profile release] [--min-seconds 60] [--json]`
  (`timings::codegen_plan`): the codegen-bound libraries of a timings report that the profile still builds at full
  optimisation, each with its `[profile.<p>.package.<crate>] opt-level = 1` table, the check a person makes first
  (not on the program's hot path: say why in a comment) and how to measure it. Crates with a table already are
  listed as kept with their opt-level; a profile at opt-level 0/1 gets none. Proposals only, nothing is written.
- APIPlanner: `api-p crust predict` sees `[profile]` edits. The tables are saved after every good engine build
  (`crust_cli.save_profiles`); a changed `[profile.<p>.package.X]` puts X's own manifest in the changed list (X
  and its dependents rebuild), a changed profile puts every member. Before, the 2026-12-02 opt-level edit of three
  crates read as "26 crates, ~3 min"; with it, 44 crates in the build.
- Each crate's time is its own newest 3 timings (`engine::median_units_per_crate`, `TIMINGS_PER_CRATE`), read
  from up to 30 reports (APIPlanner), not the last 5 reports: the 45 crates the 2026-12-02 profile edit recompiled
  had no time in those and `predict` said 1.6 min for a 33.7-minute build. Backtest over 23 engine builds: median
  error 26% → 20% (own last 3; 5 → 24%, 8 → 30%); that build −95% → −63% (crates never timed still count as 0).
- Measured on the engine: opt-level 1 for three codegen-bound crates cut their codegen by ~10% at best (221 → 208 s,
  173 → 189 s on a busier machine): within the noise, so `codegen-plan` says to measure, and why it proposes only.
- Workspace crates no report ever timed are estimated from their `src/` size at the median seconds per line of the
  rebuild's timed crates (`estimated_from_size`), not counted as 0. External crates stay `unmeasured`.
- Why the profile-edit build still ran 2.7× over the estimate, measured: not missing crates (with the per-crate
  window all 42 were timed: 12.7 min estimated) and not CPU contention (a CPU-capacity bound, codegen × 8 threads:
  24 builds 23% → 20%, that build −63% → −59%, not adopted). The engine's release profile is incremental, and a
  profile edit gives every dependent a new build key: they compile cold (public-data-analytics-runtime 845 s
  against 296 s warm) while the history is incremental rebuilds. `api-p crust predict` now says "cold rebuild"
  when a [profile] table changed, rather than guessing a factor from one build.
- 4 new tests (179 + 14).

# CRust 23.9 — Front end vs codegen per crate (2026-12-02)

- `cargo crust timings` (and `api-p crust timings`) splits each slow library (≥ 30 s) at its metadata: the front
  end (parsing, macros, type checking, up to `rmeta_time`) and codegen (after it), and calls it front-end bound,
  codegen bound or mixed, with the lever for each (`timings::front_and_back`, JSON `front_and_back`). Units whose
  metadata came at their very end can't be split and are counted apart.
- Engine, largest build (144 units): 51 slow libraries, 3,810 s front end and 3,924 s codegen. Codegen bound:
  macrocrawler-cli-core (80%), public-data-ai-lead-synthesis (72%), macrocrawler-information-synthesis-contracts
  (68%), macrocrawler-operator-core (67%): per-package codegen-units / opt-level (24 of the 116 projects set
  `[profile.dev.package.*]`). public-data-discovery is mixed (367 s + 295 s).
- Tried and dropped for `predict`: dividing each report by its own slowness (the median of its crates' time over
  their usual time) before the medians. Backtest: 24% → 28%, worse. 1 new test (177 + 14).

# CRust 23.8 — Backtest the rebuild-time model on past builds (2026-12-02)

- `cargo crust backtest [--dir target/cargo-timings] [--window 5] [--last 14] [--json]` (`src/backtest.rs`;
  `api-p crust backtest [--top N]`): every timings report in the folder replayed in order, its own crates timed
  from the medians of the reports before it and placed by `predict`'s rules, beside its real wall time; the old
  whole-crate model beside it. The edges come from the report (`unblocked_units`, `unblocked_rmeta_units`), so no
  `cargo metadata` is needed. Engine, 22 builds: median |error| pipelined 25%, unpipelined 49%. Window 5 (the one
  `predict` uses) is the best of 1/2/3/5/8 (38/39/43/25/28%).
- What the model still misses: a build that ran beside other heavy work (15.3 min for 41 crates beside a leads
  campaign) inflates the medians of the next builds (+110% … +160%). 2 new tests (176 + 14).

# CRust 23.7 — Rebuild time as Cargo pipelines it (2026-12-02)

- `predict --timings` places each crate as Cargo schedules it (`engine::rebuild_estimate`, `engine::crate_times`):
  a library starts once its library dependencies' metadata is written (each unit's `rmeta_time`, Cargo's
  `src/compiler/job_queue` pipelining, from the 116-repo read), a crate with no library (a binary, which links)
  waits for every crate under it to finish. The critical path is the chain that ends last; each step's seconds are
  what it adds, so the steps sum to the path and APIPlanner's build bar counts down true seconds.
- Why: whole crates summed along the chain ran over on every recent engine rebuild (+48% to +77%):
  public-data-discovery takes 662 s, but its dependents start at its metadata, 367 s in. Backtest over the engine's
  last 14 timed builds (`unblocked_units` / `unblocked_rmeta_units` as the edges, medians of the 5 reports before
  each): median error **54% → 24%**; the last six within +2% … +18% / −4% … −24%.
- The old figure stays in the output as `unpipelined_seconds`; `median_units` keeps each crate's median metadata time.
  1 new test (174 + 14 pass, clippy clean).

# CRust 23.6 — Rebuild time from the median of several timings reports (2026-12-02)

- `predict --timings` is repeatable: each crate's seconds are the median over the reports that built it
  (`engine::median_units`), then summed along the critical path as before. One report was a poor guide: a build
  that ran beside a leads campaign took 15.3 min and the next estimate said 13.5 min for a 3.8-minute build, and a
  report times only the crates its own build compiled. APIPlanner passes the last five.
- APIPlanner: build receipts' `compiled` is the crates rustc really compiled (the build bar had kept cargo's unit
  count, 1129 for a 22-crate rebuild); `api-p crust accuracy` reads the receipt's own count. Crate predictions on
  2026-12-02: 41/41 and 22/22 exact; the one miss (0 expected, 10 compiled) was the engine's .git build-script watch.
- `api-p crust hits` ranks the edited crates the cascades follow and points `partition` at the costliest.

# CRust 23.5 — Incremental caches on a filesystem without hard links (2026-12-02)

- `weak-spots` gains `incremental-without-hardlinks`: profiles with `incremental = true` whose target folder (symlinks
  resolved, filesystem from /proc/mounts) is exFAT/FAT/NTFS. rustc hard-links its incremental cache between
  sessions; there it copies every file instead ("hard linking files in the incremental compilation cache failed").
  The MacroCrawler engine: 4 incremental profiles, target on an exFAT USB drive, 42 GB release incremental cache.
- Note: `weak-spots` follows CARGO_TARGET_DIR like cargo does; run it without that variable to judge the
  project's own target folder.

# CRust 23.4 — Build scripts that rerun on every build (2026-12-02)

- `weak-spots` gains `build-script-watch`: it reads what each build script actually printed (the newest
  `target/<profile>/build/<crate>-<hash>/output` per crate) and lists watches that make cargo rerun it every time:
  a path that does not exist, or a `.git` directory (scanned recursively; `.git/index` changes on every
  `git status`). Relative paths are resolved against the package folder, as cargo does.
- Found on the MacroCrawler engine: `macrocrawler-local-agent` watched `.git`, so every release build reran it and
  recompiled 10 crates (307 s for a build with no source change); `macrocrawler-core` watched six secret files
  that don't exist, so every dev/test build reran it. Both fixed in the engine.
- First version mistakes, fixed before release: relative paths read against the working directory (10,661 false
  findings), stale outputs of older runs counted, generated files in the target folder flagged.

# CRust 23.3 — Build-scoped identities (2026-12-02)

- A dependency is only ever built as a lib, so its `tests/`, `benches/` and `examples/` folders now leave its
  identity when `cargo metadata` shows they hold only test/bench/example targets (a folder that also holds a
  lib/bin/proc-macro/build-script source stays in). The crate's own such folders count only for `--tests`.
  On the engine: 27 folders, 102 files, ~25k lines; 71 of its 1,469 uncommitted edits sit in them, and each
  used to count as a (false) cascade miss for every crate above it.
- Evidence and snapshots carry `derived_by` ("crust_artifact_identity 23.3"); `hits` marks snapshots of
  different methods `comparable: false` instead of reporting every crate as a miss. APIPlanner saves the first
  snapshot of a new method and leaves such pairs out of `api-p crust hits`.
- 4 new offline tests (265 in all).

# CRust 23.2 — Workspace snapshots and the identity-cache hit rate (2026-12-02)

- Plan phase A6, measured on real builds instead of a synthetic benchmark. `crust_artifact_identity.py snapshot`
  derives every workspace member's identity in one pass; `hits BEFORE AFTER` gives the share of crates an
  identity-keyed cache would have hit, and splits the misses into own-source edits, cascades (only a dependency
  moved: what Relink-Don't-Rebuild would save) and flag/toolchain changes.
- Speed: one `git ls-files` per work tree sliced per folder, the workspace `[profile]` tables parsed once, nested
  package checks by string prefix. The engine's 205 crates: 6.2 s → 2.1 s, identical hashes.
- APIPlanner: every engine build saves a snapshot when a crate changed and its receipt carries the hit rate;
  `api-p crust hits [--refresh]` shows the history.
- 3 new offline tests (261 in all), including git's listing against a plain walk.

# CRust 23.1 — Attested identities: Cargo's own unit hashes beside the derived ones (2026-12-02)

- Plan phase A3. The rustc trace wrapper also records, per compilation, Cargo's `-C metadata` unit hash, a SHA-256
  of the sorted `--cfg feature` list, the opt-level and an explicit `--target`; hashes and short tokens only, still
  no raw arguments or paths. Old trace events stay valid; new fields are validated on read.
- `crust_artifact_identity.py attest EVIDENCE --trace DIR`: pairs a derived identity with the crate's traced units;
  `attested_hash` covers both. It flags a target rustc got that the identity does not claim, and refuses traces
  without the crate or without unit hashes.
- `compare` on two attested records adds `missed_input`: Cargo's unit hash moved while every derived input stayed
  the same, i.e. the derived identity missed something for that change.
- 4 new offline tests (257 in all).

# CRust 23.0 — Artifact identities from Cargo and rustc (2026-12-02)

- `tools/crust_artifact_identity.py derive|compare` (phase A4 of the 22.0 plan): the v1 context is derived from
  `cargo metadata` (or a saved copy), `rustc -vV`, the package's files (git's listing, nested packages left out),
  Cargo.lock + the sources of every path package reached through normal/build edges (`--tests` adds dev edges),
  and the RUSTFLAGS/CARGO_PROFILE_*/CARGO_BUILD_* variables, `.cargo/config(.toml)` files and `[profile]` tables.
  Evidence lists what is not covered; `reuse_authorized` stays false. 10 offline tests.
- APIPlanner: `api-p crust identity [PACKAGE]` saves an identity when it changed and says what changed since the
  last one; engine build receipts carry `crust.identity` (hash + changed fields).
- Fix: `crust_surgery_bench` handed Cargo the `.py` trace module as RUSTC_WRAPPER; on a FAT drive mounted with
  `showexec` (this KINGSTON stick) it cannot be executed, so traced builds failed. A launcher in
  `~/.cache/crust/wrapper/` now runs it with the same interpreter (the 2 failing rustc-trace tests pass).
- `tools/verify_release.py` takes the release from Cargo.toml and `--write` regenerates the manifest; no more
  hard-coded "22.1". `check_package.py` accepts 23+.

# CRust 22.1 — the 22.0 kit merged with the 12.x Engine Link (2026-12-02)

- Merged the CRust 22.0 Upgrade Kit (research line 13.0–22.0: MIT source fetcher, compiler-surgery atlas and
  bench, Ada/SPARK contract gate, rustc trace, RDR lab and readiness, public hash bridge, network layer, artifact
  CAS) into the KINGSTON tree, three-way against the 11.0 kit: 88 new files and 2 docs from the kit, the 37 files
  and 8 source changes of the 12.x line kept, the 6 files both sides changed merged by hand (the kit's 12.0 plan is
  `docs/CRust_12_0_SOURCE_RESEARCH_PLAN.md`; `docs/CRust_12_0_ENGINEERING_PLAN.md` stays the Engine Link plan).
- `tools/check_package.py` holds both sides' checks; `PACKAGE_SHA256.json` is regenerated for release 22.1.
- 12.16 `predict --timings`: the rebuild's time along its critical path from cargo's per-crate seconds
  (`critical_path_steps`; the engine build bar counts it down).
- 12.17 `shape`: the longest member-crate chain beside 116 projects' workspace shapes; every product → test/tooling
  dependency listed. `bloat --against`; `target-usage` walks each folder once (60 s+ → 8.7 s on the engine).
- 12.18 `shape --add|--cut A=B`: the workspace as it would be (chain length, rebuild count, cycles refused).
- `why` says when a log holds no build and leaves out counts it lacks; the version comes from the package.
- A reader that stops early (`cargo crust … | head`) no longer makes CRust panic with "Broken pipe": it ends quietly
  (exit 141, as SIGPIPE would). Test: `a_reader_that_stops_early_gets_no_panic`.

## 22.0 — Distributed Artifact Intelligence (2026-12-02)

- Added immutable SHA-256 CAS (`tools/crust_artifact_cache.py`) with context-bound records, exact-byte deduplication, verification, no-overwrite retrieval and remote imports pinned to independent digests.
- Added context mutation/corruption/conflict/host-validation offline tests and real loopback HTTP import tests.
- Added full 22.0 engineering plan, reproducible isolated experiment instructions, and an opt-in CI workflow.
- Preserved prior compiler, network, Ada/SPARK, MIT-source and 84-problem research tools.
- **No Cargo/rustc patch, trusted compiler provenance, production cache reuse or measured performance improvement yet.**

## CRust 20.0 — Experimental rustc Public Hash Bridge (2026-12-02)

- Added `crust_public_hash_bridge.py` with capability probe, guarded collection, evidence verification and conservative comparison.
- Added offline tests and cross-platform CI for the bridge.
- Added engineering plan and reproducible research guide.
- No compiler modifications, speedup claims or cache reuse.

## CRust 19.0 — 2026-12-02

- Added `crust_rdr_lab.py`, a real-Cargo edge-case laboratory with eight generated, reproducible crate-edit scenarios and separate build caches.
- Added `run`, `list`, and `suite` commands with before/after compiler-artifact evidence, wall-clock timing, retained disk measurements and SHA-256 artifact change summaries.
- Added 29 offline regression tests and an opt-in real-Cargo GitHub Actions workflow.
- Retained Rust toolchain probing, rustc tracing, Ada/SPARK, MIT source fetcher and all earlier research modules.
- No compiler patch, public-API proof, safe artifact reuse or measured performance improvement is claimed.

## CRust 18.0 — 2026-12-02

- Added `tools/crust_rdr_readiness.py` with experimental rustc feature-flag probe
  (`--version --verbose`, `-Z help`) and conservative before/after trace comparison.
- Added source-integrity SHA-256 trace digests, compiler-call hot spots, and
  explicit non-proof indicators; no compiler decisions are changed.
- Added 19 offline tests and real-Rust CI experiment workflow.
- Kept 17.0 wrapper, 16.0 pipeline, Ada/SPARK, source fetcher and 84-problem register.
- No compiler acceleration or downstream rebuild skipping has been demonstrated.

# CRust 17.0 — Compiler Invocation Surgery (2026-12-02)

- Added a real opt-in `RUSTC_WRAPPER` with minimal per-rustc process timing,
  exit status and privacy-conscious hashed crate IDs. The wrapper forwards
  original compiler arguments and does not change crate freshness decisions.
- Integrated `--trace-rustc` into A/B benchmark and 16.0 surgical pipeline
  commands, including per-cold/warm compiler evidence in existing JSON reports.
- Added regression checks for wrapper failure behavior, incomplete tracing,
  path/name privacy, probe handling, malformed evidence and a simulated Cargo
  integration test. Added GitHub Actions CI experiment for real Cargo on Linux.
- Preserved all previous Rust source modules, the Ada/SPARK model, the MIT
  fetcher and all 84 problem areas.
- Rust compilation and actual performance improvements are **not claimed**
  without a real toolchain and measured benchmark runs.

---

## CRust 15.0 — Ada/SPARK-Inspired Contract Surgery

- Added `tools/crust_ada_gate.py` with explicit benchmark acceptance contracts.
- Added source-bound, opt-in, offline Cargo test attestations on isolated copies.
- Added `policies/ada-contracts-default.json` (64 GiB research ceiling).
- Added small SPARK-mode Ada budget-admission model (not yet formally proven).
- Added reproducible synthetic fixtures, 32 offline tests and CI workflow.
- No compiler modifications, hard storage quota, proof of Rust correctness or
  benchmarked speed/storage improvement claimed.

## 14.0 (Surgical Benchmark Intelligence) — 2026-12-01

- Implemented Python 3 standard-library A/B experiment tool `tools/crust_surgery_bench.py`.
- Runs trust-scoped, isolated source copies using Cargo `--message-format=json --locked`, offline by default; collects cold and warm runs with alternating A/B order.
- Captures source checksums, Cargo artifact rebuild/fresh events, elapsed wall time and retained logical/allocated storage; emits JSON evidence, machine-readable evaluation and Markdown report.
- Detects and disqualifies identical-source false positives, differing dependency lockfiles and failed builds.
- Requires three independent repetitions by default; `CANDIDATE_FOR_REVIEW` is not a compiler speedup claim or correctness proof.
- Redacts package identifiers as hashes; never stores raw stdout/stderr; preserves supplied projects.
- Added 32 new offline Python tests, including a full fake-Cargo integration run, plus a cross-platform Python CI workflow.
- Retained Rust tools, compiler-surgeon atlas, source fetcher and all earlier research documents unchanged apart from version metadata.
- Rust compilation and real-world Cargo speed benchmarks still require a Rust-equipped host and are not claimed here.

## CRust 13.0 — 2026-12-01

- Added 29 cross-language compiler/build-system concepts with provenance, Rust feature status, experimental tests and safety constraints.
- Added `tools/compiler_surgeon.py` (stdlib-only `audit`, `list`, `issue`, `show`, `plan` commands) and offline regression tests.
- Added all-84-problem crosswalk and compiler surgeon safety charter.
- Preserved CRust 12.0 runtime/code analysis and MIT Source Fetcher 2.0; no unsafe compiler bypasses.
- Updated package metadata to 1.3.0; Rust compilation remains unverified locally.

# CRust 12.0 — Reproducible Source Research (2026-12-01)

- Integrated MIT Source Fetcher 2.0 into `tools/mit_sources/`, preserving the 11.0 compiler-evidence research commands.
- Added pinned Git-commit `sources.lock.json`, offline frozen/verify modes, version-specific extraction paths, SHA-256 checks and fully verified extracted-tree option.
- Hardened ZIP inspection against path traversal, symlinks, duplicate/case-colliding entries and oversized content; restricted GitHub API token-bearing redirects to `api.github.com`.
- Added 27 offline Python unit and integration test cases, plus a cross-platform Python CI workflow.
- Added consolidated 84-item Rust problems master register (problem hypotheses, not official defects), engineering roadmap and legal release checklist.
- No Cargo/rustc compiler optimization has been demonstrated and no live third-party downloads have been performed.

---

# CRust 12.15 — Bloat (2026-12-02)

- Added `bloat BINARY [--top N] [--json]`: an ELF binary's code size per crate, its largest functions, generic
  functions compiled once per type (monomorphised copies grouped by name without the symbol hash) and section sizes,
  read from the symbol table with no dependency. The gap the 116-repo atlas found (binary size: no CRust module);
  the method of cargo-bloat/twiggy/cargo-llvm-lines, no code from them.
- First run on the engine (front-door+crawl+level2, 336 MiB): serde_json's `deserialize_struct` compiled 2,930
  times = 20 MiB of code; the clap-derived `Args` parser is the largest Rust function (440 KB); `.strtab`+`.symtab`
  are 62 MiB of the file (strip = false).

# CRust 12.14 — Peers (2026-12-02)

- Added `peers [--manifest Cargo.toml] [--json]`: a workspace's `[profile.*]` beside the real build settings of the
  116 cloned Rust projects (built-in `data/rust_peers.json`), lever by lever (dev debug, dev package opt-levels,
  build-override, a profiling profile, release codegen-units/LTO, resolver), each naming the projects that do it.
  Lists the crates peers optimise in dev that are in your Cargo.lock, with how many peers do it.
- `docs/RUST_REPOS_CONSOLIDATED.md`: the 116 repositories read once (Architect atlas, `--focus rust-build`, plus a
  checked verdict per repo), so nobody has to go through them again.
- Version 12.14.0 (the manifest still said 12.11.0 through 12.13).

# CRust 12.0 — Engine Link

- Added `engine-map`: per-section crate counts from Cargo's own feature resolution (`cargo tree -p PKG
  --features …`; `cargo metadata` unifies features across a workspace and cannot tell sections apart) and
  hub crates ranked by workspace dependents.
- Added `predict`: changed files → owning workspace crates → reverse-dependency upper bound, per section
  and for the chosen build; Cargo.lock / Cargo.toml / toolchain changes flagged.
- Added `why`: plain Cargo build output → crates compiled, workspace vs external, where the rebuild started,
  "Text file busy (os error 26)" races with the build-script crate, build time.
- Read-only cargo queries run `--locked --offline` first and fetch missing crate sources only when needed;
  other platforms' crates are filtered out (`--filter-platform` / `--target` = this host).
- Version is now `12.0.0` (the manifest said 1.1.0 since 11.0); `tools/__pycache__` removed from the kit.
- Wired into APIPlanner as `api-p crust status|engine|predict|why`; engine build receipts carry a `crust`
  summary and builds print a cache-only prediction line first.
- Checked on the real MacroCrawler engine (2026-12-01, through the APIPlanner wrapper's Python twin of the
  logic): 205 workspace crates / 1032 packages; plain build 799 crates; crawl 838, front-door 816,
  level2 832, qualification 832, market-research 808, leads-research 807; 34 changed files in 15 crates →
  up to 128 may rebuild, 80 of them in the front-door+crawl+level2 build.
- **MIT license** (`LICENSE`, `license = "MIT"` in Cargo.toml).
- Read 116 Rust repositories (28 million lines, 6,784 crates; 104 MIT-compatible): `data/rust_repos.json` +
  `docs/RUST_REPOS_INDEX.md` (facts only, no copied code) and `docs/ECOSYSTEM_LESSONS.md` (what Cargo's
  fingerprinting, a shared compiler cache, fast linkers, a duplicate finder, a dependency-policy checker, a semver
  checker and a benchmark tool teach CRust).
- Added `ecosystem` (the built-in index: `--topic`, `--search`, `--mit-only`); `why` now gives hints from those
  lessons; `engine-map` lists crates built in more than one version.
- Added `timings`: Cargo's own per-crate timing report (`cargo build --timings`, stable; the report embeds
  `const UNIT_DATA = [...]`, read from Cargo's source) → slowest crates, build-script time, parallelism, the
  serial tail. APIPlanner adds `--timings` to engine builds and keeps the slowest crates in each receipt.
- `engine-map` duplicate versions now say which crates pull each version in (where a version bump goes);
  the real engine has 50 such crates.
- Added `cache-stats`: the shared compile cache's own JSON statistics → hit rate and why compiles are not
  cached, with hints. On the laptop (2026-12-01): Rust 95.3% hit, but 295 workspace compiles never cacheable
  because the engine's release profile has `incremental = true`, 314 binaries/proc-macros (linker-finished), and
  the cache 99% of its 3 GiB cap (evicting).
- Added `setup`: a workspace's build setup against the lessons — release `incremental` with a rustc wrapper
  (the cache can't store those crates), the linker in use (`-fuse-ld=`) or an installed one left unused, the
  target folder's filesystem (exFAT/FAT/NTFS: "Text file busy", timestamps; FAT's 4 GiB files and 2 s times),
  LTO/codegen units/opt level, and build.jobs against CPU threads. Its small TOML line reader takes any line
  starting with `[` as a table header (the engine's `[target.'cfg(… = …)']` header holds an `=`; the first
  version misread it and said mold was unused — caught on the real engine, test added).
- Duplicate versions now carry an `action`: "align" when the workspace itself asks for several versions,
  "the workspace asks only for X" when our crates ask for one and outside crates for another, else
  "outside crates only". On the engine: 43 outside-only, 7 where the workspace asks for one of them
  (base64, quick-xml, rand_core, sha1, thiserror, toml, webpki-roots).
- `scan --duplicates` is staged like a dedicated duplicate finder: same size, then the same first and last
  4 KiB, and only then a full byte-for-byte comparison; the read budget counts bytes actually read (a pair that
  differs in its first block no longer costs two whole files). On the 3.2 GB compile cache: 0.4 s, 80 KB read
  to settle every candidate. Hard links stay excluded; every reported duplicate is still verified in full.
- Added `test-imports`: test modules that call a function of their own file without importing it (a release
  build never compiles test code, so this only surfaces when tests run). Text check, no compiler: 3,985 engine
  files in 0.6 s. It catches all three missing-function-import bugs found in the engine on 2026-12-01
  (field_hygiene, lead_synthesis, business_intelligence, checked on copies with the fixes undone); a type error
  (`&&str` in deep_keyword_research) or a missing type import (`Regex`) is outside a text check. Any `use`
  path counts, globs count, and std's prelude (`drop` …) is never reported. APIPlanner: `api-p crust
  test-imports`, and the pre-build line warns.
- **The compile layer** (plan Phase 9, the owner's ask): `build` (a measured `cargo build --timings`: time, target
  growth, why, slowest crates → `<target>/crust/build-<time>.json` + `.md`), `advise` (ranked measures with
  evidence, trade-off and config lines; advice only), `target-usage` (per profile: deps, incremental, build
  scripts, fingerprints, artifacts). From Cargo's own docs in the repo: `build.build-dir` (stable), incremental
  only for workspace members, `cache.auto-clean-frequency`. On the engine: 47 GB target, 30 GB of it incremental
  data; `advise` puts ~32 GB of disk in reach. `CARGO_TARGET_DIR` wins over the config, as in Cargo.
- **First compile and test (2026-12-01, laptop, Rust 1.93):** 98 tests pass (85 unit + 13 CLI), clippy
  `-D warnings` clean. Fixed on the way, all from 11.0: a test calling `unwrap_err` on a type without `Debug`
  (`impact::Report`), two unused imports, the advisor's never-shown `caveat` (now printed and in JSON), three
  `&PathBuf` parameters (clippy) and one clone (clippy).
- (12.0 was written before its first compile; see the line above for the compile and its fixes.)

---

# CRust 11.0

- Added `rustdoc-diff` to compare actual nightly `rustdoc` JSON output using public path, item-kind, and available item descriptors.
- Added `api-probe` to generate before/after compiler-produced evidence from a strictly disposable four-crate fixture.
- Added schema/version/target context checks, explicit incomplete-evidence verdicts, non-overwriting output, toolchain version consistency check, and 128 MiB input cap.
- Added fixtures, Rust unit and CLI smoke tests, and nightly CI scenario runs.
- **No false optimization claims:** still no compiler reuse, stable ABI proof, or measured resource savings.

---

# CRust release history

## CRust 10.0 — Compiler Boundary Evidence (2026-12-01)

- Added `src/interface.rs` and `cargo crust interface --before --after` for comparing strictly validated experimental interface-evidence manifests.
- The comparison checks rustc revision, target, profile, features/cfg, dependency context, codegen inputs and the reported public-interface digest. It **never** authenticates evidence or authorizes cache reuse.
- Added `src/rebuild_log.rs` and `cargo crust rebuild-log` to summarize unstable Cargo fingerprint diagnostics without exporting raw file paths.
- Added synthetic interface fixtures and a sample diagnostic log, source-level unit tests, CLI integration tests and a new engineering blueprint.
- Retained every feature and example from 9.0. No changes were made to rustc, Cargo, compiler artifacts or actual rebuild decisions.
- Rust compilation and benchmarks are not verified in the authoring environment.

# Changelog

## CRust 9.0 — Cargo Fingerprint Intelligence (2026-12-01)

- Added `fingerprints --path TARGET_DIR [--json]` read-only scanner for Cargo's internal `.fingerprint` directories.
- Added `src/fingerprint.rs` with bounded, byte-exact fingerprint snapshot capture and comparisons, classification, safe handling of symbolic links, and a best-effort top-level JSON field-change detector that never exports field values.
- Integrated independent fingerprint evidence into 5-scenario `matrix` and `trial` runs (`fingerprint-evidence/report.json` and `report.md`). Retained 8.0 compiler artifact evidence separately.
- Updated `trial` and `matrix` JSON schema to 9, added CLI integration checks and seven unit tests in the fingerprint module.
- Added engineer-focused documentation, compatibility warnings, cross-platform CI smoke workflow and package-structure assertions.
- No changes to Cargo, rustc, build cache behavior, APIs, ABI, or incremental compiler invalidation.
- Rust compilation and tests were **not** performed in the authoring environment.

# Changelog

## CRust 8.0 — Compiler Artifact Evidence

- Added bounded, byte-exact compiler-artifact capture and comparison for `trial` and `matrix`.
- Added per-scenario `artifact-evidence/report.json` and `report.md` and matrix-level evidence summary.
- Added five artifact-focused unit tests (one Unix-only) and extended CLI integration assertions.
- Updated source package version to `0.8.0` and documented correctness boundaries.
- No compiler optimizations, caching overrides, or artifact rewriting are implemented.

# CRust Changelog

## 7.0 (source milestone; cargo-crust v0.7.0) — 2026-12-01

- Added `matrix` CLI: five independently isolated, three-phase cold/warm/edit experiments across private implementation, inlining, public constant and public API scenarios.
- Recorded Cargo/rustc versions and generated both JSON and Markdown comparison reports in a brand-new output directory.
- Preserved the 6.0 single-case `trial` command while exposing a reusable scenario runner.
- Added safety and scenario-definition unit tests plus CLI integration coverage and CI smoke workflow.
- Added technical blueprint for safe compiler-integrated compatibility research, aligned with upstream Relink Don't Rebuild.
- **No rewriting of Cargo artifacts, automatic cache eviction, metadata tampering, or skipped recompilations.**
- **Rust compilation and tests have not been executed in the authoring environment.**


## 5.0 (source milestone; cargo-crust v0.5.0) — 2026-12-01

- Added `impact` command: conservative reverse-dependency closure from Cargo metadata, with ambiguous crate name protection.
- Added `trace` command: Cargo JSON `compiler-artifact` rebuilt/fresh event counts, diagnostics and time/storage samples, confined to a new dedicated target directory with explicitly guarded `--reuse` for subsequent source-change observations.
- Added a four-crate example workspace and metadata fixture to model change propagation.
- Added `serde_json` dependency for robust parsing of Cargo's published machine-readable outputs.
- Added 14 Rust tests (11 unit and 3 CLI integration), bringing the source inventory to 31 test functions.
- Preserved prior CLI commands; their JSON schema remains v4 while new 5.0 commands emit schema v5.
- No compiler caching, compiler recompilation strategy changes, or automatic artifact deletion yet.
- **Compilation and Rust tests have not been executed in the package authoring environment.**

## 4.0 (source milestone; cargo-crust v0.4.0) — 2026-12-01

- Added `plan` (non-destructive budget advisor with affected-byte breakdown).
- Added `experiment` (real Zstandard compression/decompression of explicitly selected files in private temporary space; byte verified).
- Added `benchmark` (cold-like and warm Cargo build timing with newly isolated target/build directories).
- Added an OS-matrix GitHub Actions test workflow.
- Refused snapshot recording of non-UTF-8 names rather than merging lossy paths.
- Preserved existing 3.0 scan/diff and duplicate analysis commands.
- Updated schema version to 4 in scan/diff/plan/experiment/benchmark JSON outputs.
- Added source tests for the new modules; **Rust compilation and tests not executed in authoring environment**.

## 3.0

- Added snapshots and before/after size diff.
- Added artifact classification and byte-verified opt-in duplicate analysis.
- Added hardlink-aware allocated block estimates on Unix.

## 2.0

- Initial read-only Cargo storage inspector.

## 6.0 (source milestone; cargo-crust v0.6.0) — 2026-12-01

- Added `trial` command: three-phase cold/warm/private-implementation-edit compilation experiment on a newly created, completely bundled four-crate workspace.
- Copied a fixture from **embedded source text** rather than a user-supplied path, minimizing risks from symlink traversal, untrusted file trees, and accidental edits to business projects.
- Reused CRust 5.0's guarded Cargo trace cache between experiment phases.
- Automatically compared actual `compiler-artifact` rebuild/fresh events with a transitive Cargo-metadata dependency graph.
- Added JSON schema v6 and human-readable reports, distinguishing observed rebuilds, candidate downstream dependents and unrelated crates.
- Added four unit tests and one CLI integration test, total **36** Rust test declarations.
- Extended cross-platform CI, package-structure checker and safety/engineering documentation.
- Preserved prior 2.0–5.0 commands and output schema contracts.
- **No direct Cargo/rustc optimization or changes to its recompilation decisions yet. Tests not executed in authoring environment.**

## CRust 21.0 — Network Surgery

- Optional reqwest + rustls isolated Rust helper and Python control transport.
- Exact-host allowlist, HTTPS, no redirect, size limit, SHA-256, non-overwrite.
- Independent parent re-hashing and reproducible local HTTP fixture tests.
- JSON benchmark reports; no claimed transport/compiler performance gains.
- urlx/rsurl/sccache research catalog; all previous features retained.
