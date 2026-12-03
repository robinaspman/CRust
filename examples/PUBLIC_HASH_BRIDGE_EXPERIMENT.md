# CRust 20.0 — Compiler Public Hash Bridge Experiment

This research experiment is aimed at users who have access to a **trusted, compatible experimental build of rustc** with the as-yet unstable public-hash metadata inspector. Standard stable/nightly Rust may not expose it.

1. Run `python3 tools/crust_public_hash_bridge.py probe` to inspect compiler readiness.
2. Use CRust 19's disposable workspace as your experiment: run `python3 tools/crust_rdr_lab.py list` and choose a case. Cargo normally produces `.rmeta` and `.rlib` files in its private target directory.
3. If an experimental rustc **really supports `-Zls=public_hash`**, run `collect` on the before and after `.rmeta` (or `.rlib`), separately. Provide the *exact same context strings* only when they genuinely represent the same compiler, build flags, target, feature set and profile.
4. Run `verify` on each record, then `compare`. The comparison will say whether the two reported hashes match, differ, or cannot be compared.
5. Correlate with the CRust 19 report and CRust 17 compiler traces, but **do not use matching hashes to bypass Cargo**.

Illustrative classification (not from real compiler runs):

| Classification | Meaning |
|---|---|
| `MATCHING_EXPERIMENTAL_COMPILER_HASH` | Same parsed experimental hash; caller context and compiler version match; **not reuse permission** |
| `CHANGED_EXPERIMENTAL_COMPILER_HASH` | Different parsed experimental hashes under otherwise matching context |
| `INCOMPARABLE_BUILD_CONTEXT` | Compiler or caller-attested build setting differs |
| `NO_COMPARABLE_COMPILER_HASH` | Missing/failed/unsupported or ambiguous experimental output |

**Security:** Don't point the tool at untrusted compiler binaries. Compilation tools and build scripts can execute arbitrary code. Don't publish source paths, raw compiler diagnostics or sensitive build metadata in a public report. CRust records digests rather than full compiler output, but the caller-declared identifiers may still reveal project names.

Upstream: https://github.com/rust-lang/rust/issues/158844
