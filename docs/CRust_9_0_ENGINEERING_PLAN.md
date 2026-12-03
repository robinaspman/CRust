# CRust 9.0 — Cargo Fingerprint Intelligence

**Version:** 0.9.0 · **Date:** 2026-12-01 · **Status:** implemented source, not compiled here.

## Problem

CRust 8.0 compared compiler outputs byte-for-byte, but was unable to explain why Cargo invalidated a unit. The Cargo build system records private fingerprints under profile-specific `.fingerprint` directories, including JSON records describing parts of its tracking inputs. These are useful *research observations* when combined with the official Cargo JSON `compiler-artifact` events.

## Implementation

```text
                  CRust-owned test workspace
                             │
                   cold + warm Cargo build
                             │
            ┌────────────────┴────────────────┐
            ▼                                 ▼
   compiler-artifact capture        private fingerprint capture
       (max 128 MiB)                     (max 32 MiB)
            │                                 │
            └──────────┬──────────────────────┘
                       ▼
           controlled copy-only source edit
                       │
                  Cargo rebuild
                       │
            ┌──────────┴───────────────┐
            ▼                          ▼
       artifact diffs            fingerprint diffs
            └──────────┬───────────────┘
                       ▼
           scenario report JSON + Markdown
                       │
       human reviews observations and upstream
       Relink Don't Rebuild correctness needs
```

**Implemented:**

1. `cargo crust fingerprints --path TARGET_DIR --json` inventories internal fingerprint records by broad category, file count and logical bytes without reading or exporting full contents.
2. In `trial` and the five-case `matrix`, CRust takes an exact bounded copy of cache fingerprint records before an edit and compares real bytes afterward.
3. For JSON records that changed and are no larger than 1 MiB, CRust compares parsed JSON values and emits only **top-level changed field names**, *not values*. Unknown/invalid JSON is not interpreted.
4. A 32 MiB baseline limit, skipped symlinks, no overwriting, output-location restrictions and an entry-count limit reduce the risk of unsafe or excessive scans. Entries over budget appear as `unverified`.
5. The previous artifact diff and Cargo `fresh`/rebuilt counters are retained, so findings can be correlated for human analysis.

**Not implemented:** An actual public Rust interface hash, custom rustc metadata, proof of reusable downstream machine code, automatic recompilation suppression, memory savings or compilation speedups.

## How to run

```bash
cargo fmt --all -- --check
cargo test --all-targets
cargo run -- fingerprints --path /path/to/target --json
cargo run -- trial --output /tmp/crust9-trial-new --operation check --json
cargo run -- matrix --output /tmp/crust9-matrix-new --operation check --json
cargo run -- matrix --output /tmp/crust9-matrix-build-new \
  --operation build --scenarios private-equivalent,inline-value,public-const --json
```

All output destinations must be **new**. The baseline and subsequent build operate in a disposable four-crate workspace. The commands invoke Cargo and therefore execute the fixture's build process; do not extend them to untrusted projects without sandboxing.

## Analyze results

For each scenario, compare:

- **Cargo action:** How many compilation units were `fresh` or rebuilt?
- **Artifact result:** Did `.rmeta`, `.rlib`, or other selected compiler outputs change?
- **Cargo fingerprint result:** Which internal record files changed? When parseable, which JSON field *names* differ?
- **Performance result:** What were the cold/warm/edit wall-clock times and post-build cache sizes?

A change to `deps` or `profile` in a Cargo internal JSON record can suggest a rebuild-input difference, but is not a robust cause classification. Different compiler versions, build modes and artifact names require interpretation. No observation authorizes manual artifact reuse.

## Roadmap toward a genuine optimizer

**R9.1 — Reproducibility:** Verify `cargo test --all-targets`, `cargo fmt --check` and CI on Linux/macOS/Windows. Run repeated trials with pinned Rust toolchain and controlled system load. Check behavior under both build and check.

**R9.2 — Correlation:** Build an explicit, versioned map linking a Cargo *unit* and its rustc command, documented JSON compile event and **observed** internal fingerprint records. Measure how frequently a private implementation edit dirties downstream units.

**R9.3 — Upstream interface hashes:** Collaborate with rustc's *Relink Don't Rebuild* implementation. Consume only **compiler-supported public-interface metadata** that includes relevant inlining, generics, constants and linkage semantics. Never infer safe reuse from source textual signatures or internal Cargo fingerprints.

**R9.4 — Soundness regression suite:** Build adversarial experiments involving procedural macros, build scripts, cross-crate inlining, generic instantiations, public constants, feature flags, target triples, profile/RUSTFLAGS changes and compiler versions. Compare against fully clean authoritative builds.

**R9.5 — Measured improvement:** Only after soundness checks should a compiler-integrated optimization be benchmarked for rebuild wall time, cache bytes, peak RAM and final binary equivalence. Upstream patches should be as narrow as possible.

## Relevant official references

- Cargo internal fingerprint tracking: https://doc.rust-lang.org/stable/nightly-rustc/cargo/compiler/fingerprint/index.html
- Cargo JSON build event protocol: https://doc.rust-lang.org/cargo/reference/external-tools.html
- Rust Relink Don't Rebuild goal: https://goals.rust-lang.org/2026/relink-dont-rebuild.html
- Cargo build cache documentation: https://doc.rust-lang.org/cargo/reference/build-cache.html

## Validation statement

Package structure can be checked in Python. This authoring environment has no Rust toolchain. **No claim of a successful Cargo build, passing Rust test suite, or improved compiler performance is made.**
