# What CRust learned from the 116 Rust repositories

Read 2026-12-01 (shallow clones in `KINGSTON/rust-repos/`, index in [RUST_REPOS_INDEX.md](RUST_REPOS_INDEX.md)).
Written in CRust's own words; **no code or documentation text was copied** (CRust is MIT; ideas are not covered by
a license, code is). Each lesson names where it was read, so it can be checked again.

## 1. Why Cargo rebuilds a crate — the authority CRust must agree with
*Read: Cargo's `src/compiler/fingerprint/mod.rs` and `dirty_reason.rs`.*

- A unit is dirty when its fingerprint is missing (a fresh target), when any fingerprinted value changed, or when
  a **source file's mtime is newer than the unit's dep-info file**. A dependency's change propagates upward.
- Fingerprinted values include the rustc version, profile, **enabled features**, RUSTFLAGS, target, LTO, config
  settings, `[lints]` and the dependencies' hashes. Enabled features are also part of the unit's filename hash, so
  **different section sets compile separate copies of a crate** (they do not overwrite each other; they add up).
- Cargo's own reason names: `RustcChanged`, `FeaturesChanged`, `RustflagsChanged`, `ProfileConfigurationChanged`,
  `EnvVarChanged`, `UnitDependencyInfoChanged`, `FsStatusOutdated`, `FreshBuild`, … — CRust's `why` uses the
  same words for its hints so a reader can look them up in Cargo.
- Mtime freshness is imprecise by design; nightly `checksum-freshness` compares sizes + checksums instead.
  **For the engine:** a target on an exFAT USB drive works with mtimes (exFAT keeps 10 ms timestamps), but a copy
  that changes mtimes (rsync without `-t`, a restore) makes Cargo rebuild everything.

**In CRust 12.0:** `why` flags a fresh target / toolchain change and names where the rebuild started; the hint
table below names the Cargo reason to look for.

## 2. What a compiler cache can and cannot reuse
*Read: the shared compiler cache's `docs/Rust.md`, `docs/MultiLevel.md`, `docs/Local.md`.*

- Cacheable: library crates compiled without incremental (release builds are not incremental). **Not cacheable:**
  anything that calls the system linker — `bin`, `dylib`, `cdylib` and **`proc-macro` crates** — and incremental
  (debug) workspace crates unless explicitly allowed.
- A cache key comes from the dep-info file list + outputs + arguments; proc macros that read files are a known gap.
- Caches can be **layered**: a small fast level first (local disk), a large slow level after it (another disk or a
  remote store), with hits copied back into the fast level.

**For the engine:** the binary `macrocrawler-testing` and every proc-macro crate always recompile when dirty; a
3 GB laptop cache (capped 2026-12-01) can keep a second, large level on the USB build drive instead of growing.

## 3. Linking is its own cost
*Read: the two fast-linker projects' READMEs (one 2–5× faster than the usual system linkers, one aiming at
incremental linking).*

- A big binary's final link is serial and is paid on **every** rebuild of anything under it; a faster linker
  (selected per target in `.cargo/config.toml`) shortens every engine build, sectioned or not.

**In CRust:** `why` reports the build time; when only a handful of workspace crates compiled but the build still
took minutes, the hint points at linking.

## 4. Finding duplicates cheaply
*Read: the duplicate-file finder's "algorithm" section.*

- Group by size first, then hash only a small prefix, then a suffix, and the full content last — most files drop out
  before a full read. CRust's `scan --duplicates` already caps reads; the staging order is the lesson.

## 5. One crate, several versions
*Read: the dependency-policy checker's `bans` docs (`multiple-versions`).*

- Two versions of the same crate in one build compile twice and link twice; the fix is usually one `cargo update -p`
  or aligning one dependency's version range.

**In CRust 12.0:** `engine-map` lists the crates that appear in more than one version in the plain build.

## 6. Public API evidence from rustdoc JSON
*Read: the semver checker's README.*

- A mature tool already lints API changes from rustdoc JSON and warns that the format is unstable and changes
  often — the same boundary CRust 11.0 keeps (`rustdoc-diff` is evidence, never a reason to skip compiling).

## 7. Measuring honestly
*Read: the command-line benchmark tool's README; the compiler performance suite and its self-profiler.*

- Warm-up runs, enough repetitions, outlier detection (other programs, caches) and exported raw numbers.
  CRust's `benchmark`/`trace` follow this; engine build times in receipts are single samples, so CRust compares
  medians over several receipts, never one build against one build.
- `cargo build --timings` (stable) writes a per-crate timeline; it is the next source for per-crate seconds.

## Hints `why` gives (CRust 12.0)

| Evidence in the build log | Hint | Learned from |
|---|---|---|
| mostly external crates compiled | fresh target or toolchain/flags change (Cargo: `FreshBuild`, `RustcChanged`, `RustflagsChanged`) — keep the target, or give the compile cache a large second level | §1, §2 |
| "Text file busy (os error 26)" | a build script ran while still open for writing; retry, or keep build scripts on a local disk | engine 2026-12-01 |
| one workspace crate pulled in most of the rebuild | a hub crate: splitting its stable API from its implementation would rebuild less | §1, `engine-map` |
| few crates compiled but a long build | the final link dominates: try a faster linker for this target | §3 |
