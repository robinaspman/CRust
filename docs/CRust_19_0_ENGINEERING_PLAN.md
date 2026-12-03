# CRust 19.0 — Surgical Recompilation Edge-Case Laboratory

**Status:** Implemented experimental testing harness; not a modified Cargo or rustc and not a proved optimization.

## Why this milestone

Rust's **Relink Don't Rebuild** work explores compiler-derived public interface hashes to avoid rebuilding downstream crates when an upstream edit does not affect what dependent crates need. The official proposal tracks important unresolved cases: trait implementations, private metadata access, source spans and debug information, generics/inlining, symbol mangling and Cargo integration. Source text and function signatures alone cannot decide compatibility.

**Upstream links (consulted 2026-12-02):**

- [2026 RDR goal](https://goals.rust-lang.org/2026/relink-dont-rebuild.html)
- [rustc RDR tracking issue #158844](https://github.com/rust-lang/rust/issues/158844)
- [Cargo downstream rebuild issue #14604](https://github.com/rust-lang/cargo/issues/14604)
- [Compiler team RDR major change proposal #790](https://github.com/rust-lang/compiler-team/issues/790)

## What the actual implementation does

The new [`tools/crust_rdr_lab.py`](../tools/crust_rdr_lab.py) generates a **three-crate workspace** using only the Rust standard library:

```text
core (edited) -> adapter (dependent) -> app (dependent)
```

It runs `cargo check` or `cargo build` three times per case with a **private target directory**: cold, warm, and after one controlled source edit. For reproducibility:

1. No registry or Git dependencies. `cargo --locked --offline` and a generated lockfile.
2. A new output directory is mandatory; existing directories and symlink destinations are rejected.
3. Each case gets its own Cargo target directory; no existing project is modified or cleaned.
4. It captures Cargo compiler-artifact events (`fresh` vs newly built), wall time, and retained target bytes.
5. It streams hashes of `.rmeta`, `.rlib`, and object files, classifying byte changes without interpreting them as public interface hashes.
6. It stores toolchain identity as a SHA-256 of `rustc --version --verbose` and `cargo --version`; it does not retain local compiler path strings.
7. It never sets unstable flags, patches rustc, overrides Cargo invalidation or rewrites build artifacts.
8. The evidence includes explicit `false` fields for verified public hashes, proof of unnecessary rebuilds, and permission to reuse artifacts.

This lab **does not measure peak storage, RAM usage, clean-build population distributions or true optimization speedups**. Repetition and independent controlled comparisons would be required for performance claims.

## Eight experiments

| Case | Source change | What it probes |
|---|---|---|
| `private_equivalent` | Equivalent private arithmetic | Avoidable-looking rebuilds that still require compiler proof |
| `private_behavior` | Change private implementation behavior | Signatures do not imply semantic equivalence |
| `public_body` | Rewrite public wrapper body | Span/debug-info sensitivity |
| `inline_body` | Change inline public function implementation | Cross-crate codegen and inlining |
| `public_constant` | Change public constant value | Const propagation into dependents |
| `trait_impl` | Add public trait implementation | Trait metadata and coherence dependencies |
| `doc_comment` | Change documentation only | Source span and diagnostic identity |
| `disabled_cfg_body` | Edit disabled `cfg` code | Freshness vs compiler-selected code |

## Usage

```bash
# Inspect the cases; does not execute Rust
python3 tools/crust_rdr_lab.py list

# Execute the whole matrix with real Cargo, on a machine with Rust installed
python3 tools/crust_rdr_lab.py suite --output /tmp/crust19-matrix --operation check

# Inspect a single case with native code generation
python3 tools/crust_rdr_lab.py run --case inline_body \
  --output /tmp/crust19-inline --operation build

# Run the offline Python tests, no Rust required
python3 -m unittest discover -s tools/tests -p test_crust_rdr_lab.py -v
```

The `suite` command produces `suite.json` and `report.md`, plus independent `case/evidence.json` and `case/report.md` files. Source data is locally generated; no third-party projects are built. Real Cargo builds can still execute local toolchain code, and the tools require trust in the installed Rust compiler.

## Experimental acceptance criteria

CRust should not claim a compiler optimization until a future version demonstrates:

1. A true compiler-provided, context-correct public/private interface signal; don't substitute rustdoc public surface or matching `.rmeta` bytes.
2. Correctness under traits, inlining, consts, `cfg`, metadata reachability, spans and compiler version changes.
3. Cargo/rustc-owned decisions about whether to rebuild and link; never a heuristic binary reuse hack.
4. End-to-end tests across stable/nightly toolchains and platform targets, including comparison against unmodified upstream Cargo.
5. Repeatable compilation speed, RAM and peak-storage measurements with acceptable overhead.

If the compiler feature is not available, classify it as **not available** and retain normal Cargo behavior.

## Important information from the upstream tracking issue

The upstream RDR work is explicitly **not yet equivalent to a stable, safe generic public-signature hash**. The official tracking issue describes unfinished Cargo integration and known complications including private resolver information, trait impl hashing, line spans, symbol mangling and the cost of computing hashes. The 2026 goal itself lists planned but *estimated*, rather than measured, speedups for selected examples.

CRust's contribution at this stage is a controlled regression-fixture set that could help engineers test upstream RDR as it develops. Integration into an actual compiler fork would require independent compiler engineering and substantially greater verification.

## Release verification

- 29 new offline Python tests in `tools/tests/test_crust_rdr_lab.py`.
- Rust compilation and the CI matrix have **not** been executed inside the authoring environment if Cargo/rustc are unavailable.
- The 18.0 tooling, Ada/SPARK models, research atlases, and MIT source-fetcher are preserved.
- This project still requires a root license review before public redistribution.
