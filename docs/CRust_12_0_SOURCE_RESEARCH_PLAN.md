# CRust 12.0 — Reproducible Source Research

## Research upgrade

Version 12 adds the MIT Source Fetcher 2.0 to the CRust toolchain research package. It does **not** rewrite or automatically use upstream projects; it obtains *pinned research snapshots* and preserves MIT evidence. CRust 11 compiler-evidence commands remain unchanged.

### Why this upgrade matters

Reproducing a storage benchmark requires exactly the same dependency inputs. "Latest on GitHub" is not reproducible. Different upstream commits can change codegen, Cargo feature graphs, build times, and licenses. Source Fetcher 2.0 records the exact 40-character commit ID, archive digest, license text digest, and revision-scoped extraction path.

### Phase gates

1. **Acquire:** select from curated catalog; resolve immutable commit; verify the ZIP and root license text; save `sources.lock.json`.
2. **Reproduce:** run `--frozen` to use only pinned offline archives, with zero GitHub calls.
3. **Audit:** run `--verify` to validate archives and license notices, and optionally `--verify-extracted` for byte-for-byte extracted source integrity.
4. **Benchmark:** choose candidate libraries—LZ4, Rayon, Walkdir, Hyperfine—then compare against a baseline with the same compiler, build flags, hardware and input files.
5. **Integrate:** prefer a small number of Cargo dependencies, pinned via `Cargo.lock`, after reviewing MSRV, licenses across the dependency graph and vulnerabilities. Do not copy entire projects into the compiler.
6. **Upstream:** only submit measured patches with compatibility/CI testing and relevant Rust contributor policies respected.

## Safety boundaries

- Never trust the repository name or `license` field alone; **root MIT text** is still mandatory. A repository can include independently licensed content.
- SHA-256 protects against accidental or malicious modification relative to the *local lock*. It does **not** establish maintainer identity or protect against an attacker who can rewrite the lockfile itself.
- Live downloading and compilation were not exercised in the isolated authoring environment. CI configuration exists for later execution.
- The downloader never executes downloaded code and never edits Cargo manifests or build caches.
- The downloaded repository is not automatically suitable for use as a library: `rust-lang/cargo`, `rustc-perf` and other projects may be better as references or external tools.
- MIT may be an option in a **dual-licensed** repo; carry the exact copyright/permission text when reusing MIT-covered code. Check other files and transitive dependencies separately.
- No license is imposed on CRust by this upgrade. **Before publishing CRust as open source, select an explicit license and add a root LICENSE file.**

## Release acceptance checklist

- Python 3.10+ standard library syntax; offline unit/integration suite passes.
- Offline `--frozen` and `--verify` cannot make HTTP requests.
- Pinned archives are rejected after SHA-256 modification.
- Unsafe ZIP paths, symlinks, duplicate entries and case-folded collisions are rejected even without `--extract`.
- GitHub authentication never follows an HTTP redirect outside `api.github.com`.
- Source extraction paths include the pinned commit ID to eliminate stale checkout confusion.
- Existing CRust 11 commands and source are preserved in this package; Rust compilation and Rust test suite remain unverified here.

## Next: CRust 13.0

Create a **benchmark harness** that evaluates actual candidate dependencies against CRust's existing storage analyzer using controlled inputs, produces comparative evidence, and writes measured acceptance criteria for integration. It must not claim speedups without before/after measured runs.

See the [84-item problem register](CRUST_RUST_PROBLEMS_MASTER.md), the [MIT downloader guide](../tools/mit_sources/README.md), and the [research ecosystem atlas](RUST_ECOSYSTEM_ATLAS.md).
