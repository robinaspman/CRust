# CRust 5.0 — Rebuild experiment with an independent toy workspace

The workspace in `examples/rebuild-workspace` is intentionally tiny and dependency-free:

```text
core (library)
  -> adapter (library)
      -> app (binary)
isolated (unrelated library)
```

## 1. Establish cold/warm baseline

```sh
cargo crust impact --metadata tests/fixtures/metadata.json --package crust_demo_core
cargo crust trace --manifest examples/rebuild-workspace/Cargo.toml --output /tmp/crust-v5-cold-001 --runs 2 --operation build --offline
```

Expected *shape* of the impact report: two downstream candidates (adapter and app), one unrelated package. The exact build event counts vary across Cargo versions.

## 2. Explore actual change propagation without having CRust alter code

Work on **your own copy** of the whole demo workspace. Do not edit the original CRust project if that would interfere with your local tests.

```sh
cp -a examples/rebuild-workspace /tmp/crust-rebuild-demo-copy
cargo build --manifest-path /tmp/crust-rebuild-demo-copy/Cargo.toml --target-dir /tmp/crust-rebuild-build-001 --message-format json
# Capture the next command's stdout to a file to compare JSON compiler-artifact events.
```

Now edit `core/src/lib.rs` in your **copied** workspace, changing `40 + 2` to `21 * 2` but leaving the public signature unchanged. Run the same Cargo command and inspect JSON `compiler-artifact` messages with `fresh` flags. Repeat after changing a public signature (updating adapter to match). You can also change an unrelated library. Compare clean and incremental build timings and the byte size of the build directory.

**This is a research procedure, not a proof of correctness.** Whether a downstream crate is rebuilt depends on rustc, Cargo and compilation options; one successful test of skipping dependent compilation would not justify an upstream optimization on its own.

## 3. Proposed advanced research

- Correct API/ABI/metadata compatibility fingerprints covering generics, inline functions, constants, trait implementations, macro expansion, build scripts and compiler settings.
- Dependency-aware re-linking where downstream compilation can safely be skipped.
- Artifact reuse verification via differential builds and property tests.
- Cold/warm/incremental benchmark suites with statistical variance and multiple platforms.
- Caching overhead vs reclaimed space trade-offs, including correctness, energy and cache churn.

See the [official Rust Project Goal](https://goals.rust-lang.org/2026/relink-dont-rebuild.html).
