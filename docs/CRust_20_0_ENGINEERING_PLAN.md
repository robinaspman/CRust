# CRust 20.0 — Experimental Public Hash Bridge

**Project:** CRust — Compression Rust / Compiler Surgeon  
**Date:** 2026-12-02  
**Status:** Implemented observational research tool; no modified Rust compiler and no demonstrated performance optimization.

## Why this milestone

The prior CRust releases instrumented Cargo rebuilds, captured `.rmeta` / `.rlib` file changes, inspected rustdoc's public surface, and constructed an eight-scenario Relink Don't Rebuild (RDR) regression lab. None of those sources carries the **compiler's actual declared public API identity**, which must be maintained by rustc and coordinated with Cargo before downstream builds can be skipped.

The Rust compiler team's [2026 RDR goal](https://goals.rust-lang.org/2026/relink-dont-rebuild.html) and its [tracking issue #158844](https://github.com/rust-lang/rust/issues/158844) identify an *experimental* `public_api_hash` mechanism. A proposed compiler metadata inspection command is `rustc -Zls=public_hash <artifact>`; this is **not guaranteed to be present**, including on current standard nightly toolchains. CRust's 20.0 bridge handles an unsupported command by producing evidence with no parseable hash—not by fabricating one or skipping compilation.

## Implemented code

[`tools/crust_public_hash_bridge.py`](../tools/crust_public_hash_bridge.py) adds four subcommands:

| Command | Outcome | Requirements |
|---|---|---|
| `probe` | Inspect a compiler's advertised nightly capability; never compiles code | Trusted `rustc` binary |
| `collect` | Query an existing `.rmeta` / `.rlib` with the experimental `-Zls=public_hash` mechanism; record provenance digests | Explicit opt-in; trusted experimental compiler and artifact |
| `verify` | Recompute evidence-record checksums and reject mutated documents | Existing CRust evidence JSON |
| `compare` | Compare experimental public-hash evidence for two artifacts, with strict compiler and declared-context equivalence | Two verified evidence files |

A hash is only accepted when the compiler output contains an unambiguous explicitly labeled hex line. If upstream changes the output format, the bridge fails closed as `no_recognized_public_hash_line`. This parser is a **prototype interoperability adapter**, not a stable upstream protocol.

An evidence record is bound to the exact artifact bytes (SHA-256), compiler version output (SHA-256), compiler inspection output (SHA-256), and caller-supplied crate/build context. The evidence JSON also carries its own integrity digest. Digests detect accidental modifications; **they do not authenticate the compiler, the person providing the context, or the origin of the artifact**.

## Important correctness boundaries

1. No method instructs Cargo to reuse, copy, replace, hard-link, or delete compiled artifacts.
2. An unchanged public hash is **not sufficient in CRust** to declare binary compatibility or authorize a build skip. RDR correctness must be established upstream in rustc and Cargo.
3. Crate name, target, features, profile, and `compiler_flags_id` are **caller-attested**. CRust cannot independently confirm the metadata was built with those exact inputs.
4. `.rmeta` and `.rlib` content can differ without an externally observable interface change, but equality or inequality is not a safety proof.
5. The experimental RDR feature currently has unresolved areas including metadata reachability, trait implementations, symbol mangling, spans/diagnostics and Cargo integration. It may also add hashing overhead.
6. No Rust code is compiled by `collect`: it inspects an artifact that already exists. The caller must trust the compiler and artifact.
7. `compare` refuses to report comparable hashes when the compiler-version digest or declared context differs. `NO_COMPARABLE_COMPILER_HASH` is the correct outcome when the experimental command is absent or unparseable.
8. The result always includes `recompilation_reuse_authorized: false`, regardless of hash match.

## How to run

```bash
# Always safe: optional inspection of whether your rustc advertises the feature
python3 tools/crust_public_hash_bridge.py probe --rustc rustc

# Requires a trusted experimental rustc with working -Zls=public_hash
# and a compatible, already-built .rmeta artifact.
python3 tools/crust_public_hash_bridge.py collect \
  --rustc /path/to/experimental/rustc \
  --artifact /path/to/libcore-xxxxx.rmeta \
  --output /tmp/core-before.json \
  --crate core --target x86_64-unknown-linux-gnu \
  --profile dev --features default --compiler-flags-id my-flags-sha256 \
  --trust-artifact-and-compiler

# Produce another record after building your changed crate, then compare:
python3 tools/crust_public_hash_bridge.py compare \
  --before /tmp/core-before.json --after /tmp/core-after.json \
  --output /tmp/crust20-comparison

python3 tools/crust_public_hash_bridge.py verify --record /tmp/core-before.json
```

If the installed compiler does not implement the proposed introspection protocol, the record reports no compiler hash. That is a useful outcome, not a bug in the test.

## Relation to CRust's existing tools

- Use **CRust 19 RDR lab** for eight independent source-edit experiments and actual Cargo recompilation events.
- Use **CRust 17 rustc wrapper** for per-crate compile invocation timings.
- Use **CRust 11 rustdoc JSON** for additional public *documentation surface* evidence (not interchangeable with compiler API hashing).
- Use **CRust 16 Ada contract gate** for evaluation of benchmarks and correctness evidence, **never** as compiler-safety proof.
- Use this **CRust 20 bridge** to observe the compiler's own experimental interface-hash signal *when one is exposed*.

## Next research (not implemented)

- Work with upstream compiler maintainers on an actual, versioned public-hash inspection schema.
- When upstream adds reliable metadata inspection, map the 19.0 RDR cases to real compiler-generated public hashes.
- Correlate measured rebuilds with hash change classifications while validating feature flags, targets, output kinds and rustc versions.
- Add end-to-end cargo/rustc integration tests, including adversarial cases for traits, const generics, inlining, `cfg`, spans and diagnostics.
- Only then benchmark whether upstream *RDR itself* reduces time, peak storage, RAM usage and energy on large workspaces.

## Verification

Offline unit tests (`tools/tests/test_crust_public_hash_bridge.py`) cover parsing, integrity, context mismatch, file safety, unsupported compiler behavior, collection with a mocked rustc and command-line reports. They **do not** execute Rust; mocked output is a test fixture and not observed upstream hash data.

The source release also retains the 19.0 engineering plans and the 84-problem register. Rust compilation and experimental real-rustc collection remain for a Rust-equipped environment.
