# CRust 12.0 — Engine Link: the MacroCrawler Engine's Build Evidence and Storage

**Written:** 2026-12-01, by Claude Code on the owner's laptop (where the engine lives).
**Status (2026-12-01, evening):** compiled and tested on the laptop (Rust 1.93): 114 tests, clippy `-D warnings`
clean, installed at `~/.local/bin/cargo-crust`, MIT. Phases 0–5, 7 and 8 done, Phase 6 open, Phase 9 (the compile
layer, the owner's ask: "CRust as a layer atop the engine's Rust compiling, so the AI and I see how to compress
compile time and need fewer GB") done in its first form. Status per phase below.

## Where CRust stands (read from the 11.0 kit)

- 15 commands, ~3,900 lines: `scan`, `plan`, `experiment` (zstd), `benchmark`, `impact`, `trace`, `trial`, `matrix`,
  `diff`, `fingerprints`, `rebuild-log`, `interface`, `rustdoc-diff`, `api-probe`.
- **Never compiled.** Every milestone since 3.0 says "no Rust toolchain in this authoring environment". The laptop
  has one, so 12.0 starts by making 11.0 real.
- `Cargo.toml` says `version = "1.1.0"` while the docs say 11.0; `tools/__pycache__/` was shipped inside the zip.
- The GitHub CI workflows are written but not used here (APIPlanner's GitHub CI is switched off on purpose), so
  verification runs locally.
- Nothing in APIPlanner calls CRust yet.

## Why the engine needs it (measured problems, not guesses)

| Engine problem | Seen | CRust piece that answers it |
|---|---|---|
| 121-crate workspace; changing a widely used crate (sha2, acquisition-contracts) rebuilds nearly everything (19–50 min) | memory notes, 2026-11 | `impact`, `trace`, `rebuild-log` |
| Sectioned builds (`section-front-door,crawl,level2`) are chosen by hand ("sections before full binary") | owner rule | `impact` + a section map |
| `target` on exFAT USB drives: "Text file busy (os error 26)" on run after run with a fresh target | 2026-12-01, 新加卷 + SP PC60 | `rebuild-log` patterns + a drive check |
| USB hub drops killed a build mid-run (2026-11-29) | `api-p drives doctor` | evidence in receipts, not CRust's job to fix |
| Targets 8.6 GB + 5.3 GB, sccache 8.1 GB (capped to 3 GB today) | Care System map 2026-12-01 | `scan`, `plan` |
| No answer to "why did this build take 40 minutes?" | build receipts only hold seconds + exit code | `trace` + `fingerprints` per crate |

## The plan, in order

### Phase 0 — Make 11.0 real (first, small)
1. `cargo test --all-targets` on the laptop (only when the owner says build); fix every compile error and failing test.
2. Bump `Cargo.toml` to `12.0.0`; drop `tools/__pycache__`; `cargo clippy -- -D warnings`.
3. Run each README command once against its own fixtures; record the real outputs in `docs/VALIDATION_REPORT.md`
   (replacing "unverified").

**Done when:** every command runs, tests pass locally, and the report shows real numbers.

### Phase 1 — The engine adapter: `crust engine`
- Read the engine workspace with `cargo metadata --format-version 1 --offline` (already parsed with serde_json).
- **Section map:** for each `section-*` feature of `macrocrawler-testing`, the crates it pulls in. This becomes
  `engine-sections.json`: `{section: [crates], crate: [sections]}`.
- **Hub crates:** crates ranked by how many workspace crates depend on them (reverse-dependency count) — the
  ones whose edits cause near-full rebuilds.
- Read-only: never touches `target`, never runs a build.

### Phase 2 — Why a build took long: build telemetry from `api-p builds run`
- APIPlanner's build runner (`project_builds.py`) adds, opt-in, `--message-format json-render-diagnostics` and
  `CARGO_LOG=cargo::core::compiler::fingerprint=info` into the build log it already writes.
- After each build, `crust trace` + `crust rebuild-log` read that log and write a per-crate summary:
  crates rebuilt, the reason category (source changed, dependency changed, feature changed, fresh target),
  and time per crate.
- The build receipt gains `crust: {rebuilt: N, fresh: M, top_reasons: [...], slowest: [...]}`.
- Privacy as today: aggregated categories, no private paths out of the log.

**Answers:** "this build rebuilt 412 crates because `acquisition-contracts` changed" in one line.

### Phase 3 — Before the build: predict it (`crust impact` on the git diff)
- Input: the engine's changed files (git diff) + the Phase 1 map.
- Output: the crates that will rebuild, the sections they belong to, and an estimate from earlier receipts
  (seconds per crate from Phase 2 history).
- APIPlanner's runner prints it before compiling:
  `this change rebuilds 37 crates (sections: crawl, level2), about 6 min`.
- It also **suggests the minimal `--section` set**, which turns the owner's "sections before full binary" rule
  into a checked step instead of a judgement call.

### Phase 4 — Storage: CRust measures, Care System and PComp act
- `crust scan --path <engine>/target --duplicates` (local and USB targets) feeds the Care System's map:
  stale profiles (`debug` left after release-only use), old `incremental/` folders, duplicate dependency
  versions, and the space per section binary.
- `crust plan --budget-gib N` becomes an input to `api-p care-routes plan` (shown, never deleting by itself).
- **Compression:** CRust's own zstd `experiment` stays a measuring tool; packing goes through PComp
  (maximum levels, verified), so there is one compressor.

### Phase 5 — USB build robustness evidence
- `crust rebuild-log` learns the "Text file busy (os error 26)" pattern: count per build, crate names,
  whether it was a fresh target.
- A `crust target-check` reports the target's filesystem (exFAT/ext4), whether it is on USB and behind a hub,
  and the build-script count (each build script is a program cargo runs at once: the race's surface).
- **Experiment (measured, not assumed):** keep `target/release/build` (build scripts) on the laptop disk and the
  rest on the drive, compare the race count and build time. Ship only if the numbers say so.

### Phase 6 — Where to split crates (research from 10.0/11.0, aimed at the engine)
- Run `rustdoc-diff` / `api-probe`-style comparisons on the engine's hub crates over recent commits.
- Report the edits that changed **only bodies** (public surface the same) but still rebuilt many dependents.
- Ranked advice: "splitting X's implementation from its API would have saved ~N crate rebuilds over the last
  20 builds". **Advice only:** Cargo/rustc still decide every rebuild (the boundary that every CRust milestone keeps).

### Phase 7 — Dependency hygiene
- From `Cargo.lock`: the same crate in several versions, heavy default features, and build-script-heavy crates
  in the hot sections. Ranked by build time from Phase 2.

### Phase 8 — Wiring into APIPlanner
- `api-p crust engine|why|predict|storage|target-check` (thin wrapper calling the CRust binary, JSON in/out).
- MCP tool `crust` for agents; SpeedMeistro takes the per-crate times (night map); Care System takes the
  storage plan; the Upgrader gets the Phase 6/7 advice as upgrade candidates.
- The CRust binary is built once into `~/.local/bin` (its own tiny target, local disk).

## Status per phase (2026-12-01)

| Phase | State | What exists |
|---|---|---|
| 0 Make it real | **done** | first compile ever; fixed 11.0's `impact::Report` Debug, unused imports, the unseen `caveat`, clippy findings |
| 1 Engine map | **done** | `engine-map`: crates per section (from `cargo tree -p`, Cargo's own feature resolution), hub crates, duplicate versions with who pulls them and what to do |
| 2 Why it was slow | **done** | `why` (+ hints), `timings` (Cargo's `--timings` report; engine builds now pass it), receipts carry both |
| 3 Predict | **done** | `predict`: changed files → crates → rebuilds per section, a time estimate, the exact `cargo test` command for what changed |
| 4 Storage | **done** | `target-usage`, `scan --duplicates` staged (size → edges → bytes), `advise` disk figures |
| 5 USB robustness | **done** | `setup` names an exFAT/FAT/NTFS target; APIPlanner retries "Text file busy" up to 8 times |
| 6 Where to split crates | open | needs rustdoc evidence on the hub crates over several commits |
| 7 Dependency hygiene | **done** | duplicate versions + actions; 7 of the engine's 50 are the workspace's own to align |
| 8 Wiring | **done** | `api-p crust status, engine, predict, why, timings, cache, setup, test-imports, ecosystem` |
| 9 Compile layer | **first form** | `build`, `advise`, `target-usage`, `cache-stats`, `setup`, `test-imports` (below) |

### Phase 9 — The compile layer: CRust on top of the engine's compiling

The owner's goal: compile in less time and with fewer GB, with the evidence where both the owner and an AI agent
read it (every command has `--json`; every build leaves a report).

**Commands**

- `cargo crust build [--manifest M] -- ARGS`: runs `cargo build ARGS --timings`, keeps Cargo's output, measures the
  target folder before and after, and writes `<target>/crust/build-<time>.json` + `.md`: time, growth in GB, what
  compiled and where the rebuild started (`why`), the slowest crates and the serial tail (`timings`). Cargo decides
  the build; the layer measures.
- `cargo crust advise [--map engine-map.json] [--html timing.html]`: ranked measures, each with evidence, the
  trade-off and the exact config lines, built from `setup`, `cache-stats`, `target-usage`, a timing report and the
  engine map. Advice only: CRust changes no setting.
- `cargo crust target-usage`: per profile, what the target holds (deps, incremental, build scripts, fingerprints,
  final artifacts), on disk, hard links once.
- `cargo crust cache-stats`: the shared compile cache's hit rate and why compiles were not cached.
- `cargo crust setup`: profiles, wrapper, linker, target filesystem, jobs.
- `cargo crust test-imports`: test modules calling functions they don't import (release builds never compile tests).

**What it found on the engine (2026-12-01)**

| Evidence | Number |
|---|---|
| target folder on 新加卷 (exFAT) | 47 GB: release 20.8 (incremental 12.6), debug/test 26.2 (incremental 17.3) |
| incremental data | 30 of the 47 GB |
| compile cache | Rust 95% hit, but 500+ compiles not cacheable as incremental; 3.0 of 3.0 GB full |
| crates in several versions | 50 (7 the workspace's own) |
| `advise` total | ~32 GB of disk in reach |

**The measures `advise` gives the engine today (ranked)**

1. Test/dev builds without incremental data and with line-tables debug info for one-off test runs (~19.5 GB).
2. `incremental = false` in `[profile.release]` (~12.6 GB, and the workspace crates enter the compile cache).
   Trade-off: one deep crate's edit-rebuild loop loses rustc's incremental reuse.
3. `build.build-dir` on the laptop's ext4 disk (stable since Cargo 1.91): no "Text file busy", faster small-file I/O.
4. Room for the compile cache, or a second, larger level.
5. Align the 7 versions the workspace asks for twice (quick-xml and base64 first).
6. One everyday section set (each set keeps its own copies of feature-different crates).

**Next for the layer**

- APIPlanner's build runner calls `cargo crust build` for engine builds (one report per build in the receipt).
- ~~`advise --apply-plan` writes a *proposal* file~~ **done 2026-12-02**: `cargo crust advise --apply-plan FILE.md`
  (per measure: the file, the exact lines, a note when the section already exists, undo, how to measure);
  `api-p crust advise` writes `compile-proposal.md` beside CRust's data. Nothing is applied.
- Measure each measure: **tool done 2026-12-02**: `cargo crust report-diff BEFORE.json AFTER.json` (time, GB
  written, crates compiled, parallelism, slowest crates before → after, a verdict) and `api-p crust diff` (the
  last two successful engine builds of the same command, from APIPlanner's receipts). Still to do: run it per
  measure on one commit and record the real minutes and GB beside the estimate.
- Per-crate memory peaks from the timing report (Cargo's `peak_memory`) for the 16 GB laptop.

## Rules it keeps
- Read-only toward the engine: no edits to `target`, fingerprints or the cache; no skipping compiler work.
- No builds unless the owner says build; Phases 1, 3, 4 and 6 work on existing files and logs.
- Builds stay one at a time, full speed, through `api-p builds run`.

## How we know it worked
| Measure | Today | Goal |
|---|---|---|
| Sectioned engine build | ~6 min (2026-11-30) | the same or less, with a per-crate reason for every rebuild |
| "Why was it slow?" | unknown | one line in the receipt |
| Section choice | by hand | suggested by `crust predict`, matching the real rebuild ≥ 90% |
| Near-full rebuilds | unknown count | counted per week, the causing crate named |
| Text-file-busy retries | up to 8 per fresh USB target | counted; fewer after the Phase 5 experiment |
| Target + cache space | ~17 GB | reported per section; cleanup proposed through Care System |

## Effort (rough)
Phase 0: small · 1: small · 2: medium (touches `project_builds.py`) · 3: medium · 4: small · 5: small + one
experiment · 6: research · 7: small · 8: small–medium.
**Order:** 0 → 1 → 2 → 3 first: those give the engine its biggest daily gain (knowing and predicting rebuilds).
