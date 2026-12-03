# CRust 22.0 — Distributed Artifact Intelligence

**Status: implemented as an opt-in research prototype, not integrated with Cargo/rustc.**

## Why this milestone

CRust 21.0 implemented verified network downloads but no store of reusable artifacts. CRust 22.0 connects a controlled download to an **immutable local content-addressed store**: a prerequisite for studying artifact reuse across machines and branches. The feature is intentionally isolated in `tools/crust_artifact_cache.py`. No new dependencies are added to CRust's main Cargo binary.

## Actual shipped capabilities

1. `put`: store a supplied build artifact by SHA-256 under `objects/sha256/aa/<digest>`; associate it with a strict, explicit, versioned build-context record under `records/<context-hash>.json`.
2. Deduplication of **exact byte-identical** objects: different contexts can refer to one object.
3. Immutable publication: no silent overwrite of existing objects, cache records or retrieval destinations. Conflicting artifacts for the same context are rejected.
4. `get`: verify the stored object's SHA-256 and exact recorded byte count before copying to a new destination. Cache misses and corruption fail closed.
5. `verify`: check object names, contents, records, references, logical byte counts and potential duplicate bytes avoided; recognize orphan objects without deleting them.
6. `fetch`: use CRust 21.0's bounded, explicit-host HTTP downloader to retrieve an **independently SHA-256-pinned** artifact, then admit it to the store. HTTPS is required unless explicitly testing on the loopback interface.
7. Complete offline Python tests, including a real localhost HTTP transfer, corruption and conflict cases.
8. Dedicated Linux/macOS CI workflow for stdlib cache and network tests (workflow included, not executed here).

## The cache identity problem

The reference context contains:

| Required field | Why it matters |
|---|---|
| `crate` | Distinguishes named units in this experiment |
| `rustc_version` | Prevents reuse across known compiler version changes |
| `target` | Prevents obvious cross-architecture confusion |
| `profile` | Differentiates dev/release-style builds |
| `features` | Tracks user-supplied feature selection |
| `source_sha256` | Labels the source input snapshot |
| `dependencies_sha256` | Labels the dependency input snapshot |
| `rustflags_sha256` | Labels the compiler flag snapshot |

**Important:** these are supplied by the caller, **not derived and authenticated by rustc**. They **do not** cover every possible input: build scripts, environment variables, proc macro state, compiler internals, target CPU features, linker configuration, generated files, native library versions, unstable metadata and filesystem-dependent behavior can all affect correctness. Therefore a matching record cannot authorize compiling or linking a cached artifact. This release treats entries as **opaque experimental data only**. Cargo's own fingerprint scheme is more elaborate, and it is not safe to substitute these records for Cargo's internal validity checks.

SHA-256 detects byte corruption relative to an expected digest. It does **not** make a downloaded artifact trustworthy. Pin the expected digest through a trusted independent channel and use approved remote endpoints. For production caches, stronger provenance and authenticated remote access are needed.

## Safety boundaries

- **No automatic Cargo cache injection or external build-directory modification**: `--store` points at a CRust-owned location; files provided with `--file` are read only.
- No automatic deletion, eviction, garbage collection, decompression or execution.
- No arbitrary remote URLs accepted: exact host, no redirects and known hashes. Remote backends are inherited from 21.0 and are opt-in.
- Existing output files are never replaced. Object and record locations reject symlinks.
- Bounded download sizes; local `put` and `get` cap objects at 1 GiB by default.
- Filesystem TOCTOU and cross-process concurrency are not fully threat-modelled. Use a private, trusted store; this is **not a hardened multi-tenant artifact server**.
- The CLI does not offer artifact *upload* or remote store writes, nor does it compress artifact bytes. Network retrieval does not automatically make builds faster.

## Practical usage

See `examples/REMOTE_ARTIFACT_CACHE_EXPERIMENT.md`. A short session:

```bash
# Run from repository root; the sample context is *illustrative*, not compiler-verified.
python3 tools/crust_artifact_cache.py put --store /tmp/crust22-store \
  --context examples/artifact-cache-context.sample.json \
  --file Cargo.toml
python3 tools/crust_artifact_cache.py verify --store /tmp/crust22-store
python3 tools/crust_artifact_cache.py get --store /tmp/crust22-store \
  --context examples/artifact-cache-context.sample.json \
  --out /tmp/crust22-retrieved-manifest.toml
```

Never use synthetic sample context values to decide whether compiled Rust binaries can be reused.

## Engineering priorities beyond 22.0

| Phase | Objective | Status |
|---|---|---|
| A1 | Local immutable, verified, content-addressed blob store | Implemented, tested offline |
| A2 | Host-bound pinned-hash remote blob import | Implemented, loopback tested |
| A3 | Provenance, compiler inputs and trustworthy signed attestations | **Not implemented** |
| A4 | Real `rustc`/Cargo-derived artifact compatibility identities | **Not implemented** |
| A5 | Authenticated remote cache storage and eviction | **Not implemented** |
| A6 | Comparative full-project cache hit / network / build-time benchmarks | **Not run** |
| A7 | Safe native Cargo compiler cache integration | **Not implemented** |
| A8 | Automatically enforced storage budget including peak use | **Not implemented** |

The next sensible milestone is **CRust 23 — Provenance and Cache Trust**: tie a cache object to a compiler-attested build invocation, then test cross-host reproducibility and rejection of mismatched inputs. Only after that should CRust investigate a Cargo/rustc-compatible reuse mechanism in collaboration with upstream maintainers.

## Related existing work

- `sccache`: established compilation cache; research rather than replace indiscriminately: https://github.com/mozilla/sccache
- Cargo build cache and artifacts: https://doc.rust-lang.org/cargo/reference/build-cache.html
- Cargo's wrapper support: https://doc.rust-lang.org/cargo/reference/environment-variables.html#rustc_wrapper
- Rust Relink Don't Rebuild research: https://goals.rust-lang.org/2026/relink-dont-rebuild.html

## Evidence status

The Python artifact-cache tests run without Rust. The Rust networking helper and real compiler integration still need Cargo/rustc, and no compilation speed or deployed storage reductions are claimed.
