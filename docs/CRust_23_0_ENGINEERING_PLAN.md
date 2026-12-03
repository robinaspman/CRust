# CRust 23.0 — Build identities from Cargo and rustc

**Status: implemented, offline-tested, measured on the MacroCrawler engine. Not a cache, not reuse.**

## Why

CRust 22.0's store accepts any context a caller writes, so a context could claim inputs it never checked. Phase
A4 asked for identities derived from the real toolchain and project. 23.0 does that for every field of the v1
context, so the 22.0 store, its records and its verifier stay unchanged.

## What each field comes from

| Field | Source |
|---|---|
| `crate` | `name@version` from `cargo metadata`; `[tests]` when dev edges are included |
| `rustc_version` | `rustc -vV`: release, commit hash, LLVM version |
| `target` | `--target`, else rustc's `host` |
| `profile`, `features` | the arguments, normalised (`default`, `no-default:a,b`, `all-features`) |
| `source_sha256` | SHA-256 over (path, content hash) of the package's files: `git ls-files --cached --others --exclude-standard`, else a walk skipping target/ and dot folders; nested packages excluded |
| `dependencies_sha256` | Cargo.lock's hash + each reachable path package's tree hash (normal and build edges) |
| `rustflags_sha256` | RUSTFLAGS family, CARGO_PROFILE_*/CARGO_BUILD_*/CARGO_TARGET_*, every `.cargo/config(.toml)` from the package up to `/` and CARGO_HOME, the workspace `[profile]` tables (whole manifest without tomllib) |

## Measured

The engine (`macrocrawler-testing`, 205-crate workspace, 151 path packages reached): 2.5 s with the cached
metadata, 4 s through `api-p crust identity`. Two runs with no edit give the same hash.

## Not covered (listed in every evidence file)

Environment read by build scripts beyond the flag family; native libraries, pkg-config and the linker;
proc-macro side effects; files outside package directories; registry sources beyond Cargo.lock's checksums.

## 23.1: attested identities (A3)

The wrapper keeps Cargo's `-C metadata` per unit (Cargo's hash over features, profile, dependency
metadata, rustc and target) plus a features hash, opt-level and target. `attest` binds them to the derived
identity. Neither side alone is enough: Cargo's hash ignores source contents; the derived identity can miss
an input Cargo saw. Two attested records whose derived identities agree but whose Cargo hashes differ are
reported as `missed_input`, the soundness alarm this research line needed.

## 23.2: the hit rate on real builds (A6)

`snapshot` (all 205 engine crates in 2.1 s) and `hits`: per pair of builds, the crates whose identity held
and why the others missed. A cascade-only miss is a crate recompiled although its own source did not change,
the number Relink-Don't-Rebuild would remove; `api-p crust hits` keeps that history from every engine build.

## 23.3: build-scoped identities

Test, bench and example folders that `cargo metadata` shows hold only such targets are left out of a non-test
identity (a dependent never compiles them). The derivation method is stamped on every evidence file and
snapshot, so a method change starts a new series instead of reading as a 0% hit rate.

## Next

Collect a week of engine snapshots, then weigh A5 (a local identity-keyed store for whole build outputs) against the
cascade share: when cascades dominate, the interface split (`cargo crust partition`) pays more than any cache.
