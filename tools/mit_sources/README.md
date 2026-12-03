# CRust MIT Source Fetcher 2.0

**Reproducible, offline-verifiable research downloads for CRust.** Python 3.10+ standard library only. The tool is *not* an installation system, code copier, dependency manager, security scanner or blanket license certification.

## Quick start

```bash
# See the 19 candidates without network access
python3 crust_mit_fetch.py --all --list

# Download 8 core candidates, pin the exact Git revisions and preserve licenses
python3 crust_mit_fetch.py --group core --output ~/CRust-Research/MIT-Sources

# Download the entire curated catalog (19 candidate repositories)
python3 crust_mit_fetch.py --all --output ~/CRust-Research/MIT-Sources

# Extract the exact snapshot for each commit (distinct directory per revision)
python3 crust_mit_fetch.py --all --extract --output ~/CRust-Research/MIT-Sources

# Reproduce the pinned source set **offline**, refusing missing or altered archives
python3 crust_mit_fetch.py --frozen --output ~/CRust-Research/MIT-Sources

# Verify archive hashes, repository-level MIT text and copied license notices offline
python3 crust_mit_fetch.py --verify --output ~/CRust-Research/MIT-Sources

# Optionally also verify every extracted file byte-for-byte (slower)
python3 crust_mit_fetch.py --verify --verify-extracted --output ~/CRust-Research/MIT-Sources

# Offline tests; do not download any GitHub source
python3 -m unittest discover -s tests -v
```

You can select custom GitHub source with `--repo OWNER/REPO`. Custom repositories must pass the **same MIT evidence checks** as curated candidates; `--repo` does not bypass safeguards. The `--group` choices are `core`, `benchmark`, `audit` and `upstream`; `--all` means **all curated entries**, not all GitHub Rust projects. Fresh downloads follow the **current default branch at invocation time**; reproducibility requires retaining the generated `sources.lock.json` and source archives.

## New in 2.0

| Feature | Behavior |
|---|---|
| `sources.lock.json` | Saves exact 40-character Git commit, snapshot SHA-256, license SHA-256 and source paths |
| `--frozen` | Zero-network, exact cached revisions only; fails if an archive is missing or altered |
| `--verify` | Revalidates downloaded ZIPs and preserved root MIT notices without network |
| `--verify-extracted` | Checks full extracted source trees against the pinned ZIPs, including missing/extra files |
| Versioned output directories | `sources/owner__repo__<12-hex-SHA>` so subsequent GitHub updates cannot masquerade as an older tree |
| ZIP validation | Checks path traversal, Windows-style escapes, symlinks, special files, duplicate/case-conflicting names and uncompressed limits even without extraction |
| Token guard | Rejects GitHub API redirects to domains other than `api.github.com` before credentials could follow |
| Partial success handling | If any candidate fails, retains the previous lockfile and writes failed/skipped details in the manifest |
| Offline tests | 28 tested cases covering tampering, reproducibility, extraction and archive safety |

**Important:** this tool screens **repository-level MIT evidence**. It does not prove that *every source file* is MIT. Repositories can contain Apache-2.0-licensed code, third-party vendored components, images, fonts or dependencies with separate obligations. An MIT option in `MIT OR Apache-2.0` is acceptable for the relevant covered code, provided its exact terms apply and you retain notices.

## Recommended research order

| Project | Intended role | Why research it? |
|---|---|---|
| `PSeitz/lz4_flex` | Library candidate | Benchmark fast lossless compression against CRust's existing Zstandard experiment |
| `BurntSushi/walkdir` | Library candidate | Potentially faster and safer directory traversal |
| `rayon-rs/rayon` | Library candidate | Parallel file scanning, hashing, duplicate verification |
| `serde-rs/serde` | Library candidate | Better structured metadata and report formats |
| `sharkdp/hyperfine` | External research tool | Time clean/warm builds; control repeated measurements |
| `rust-lang/rustc-perf` | Reference + research | Study how real compiler-performance regressions are measured |
| `EmbarkStudios/cargo-deny` | External audit tool | Audit actual Cargo dependency graph licensing and advisories |
| `rust-lang/cargo` | Reference only | Study Cargo architecture and potential upstream targets |
| `tokio-rs/tokio` | Benchmark target | Large, complex test workspace; not a drop-in compression library |

The `catalog.json` contains the complete 19-entry curated list. The source set can change licensing or layout in the future, so **live acceptance is decided only when an exact snapshot passes validation**. The download tool does not add repositories to Cargo.toml, run build scripts or compile downloaded code.

## Output layout

```text
~/CRust-Research/MIT-Sources/
  sources.lock.json                  # exact revisions/checksums; check into your research repo if appropriate
  source-manifest.json               # includes successes / failures from latest invocation
  ATTRIBUTIONS.md                    # summary of project-level MIT evidence
  archives/OWNER__REPO__COMMIT.zip
  licenses/OWNER__REPO__COMMIT__MIT.txt
  sources/OWNER__REPO__COMMIT/       # only if --extract
```

A lockfile is **not a digital signature**. If an attacker can change both the lockfile and the archives, SHA-256 comparisons cannot establish authenticity. Verify against GitHub's trusted repository and reviewed releases/commits as appropriate; compile potentially untrusted code only in an isolated environment. Never share `GITHUB_TOKEN` or commit it to source control.

## Current limitations

- An empty or stale local cache cannot be populated by `--frozen`; run a fresh download first.
- GitHub metadata and archive downloads are not exercised by the offline tests in this environment.
- No transitive SBOM audit, CVE scan, test execution or independent license certification is performed.
- The current plugin is meant for **research**. Prefer integrating selected dependencies using Cargo and `Cargo.lock` over copying full upstream repositories into CRust.
- Rust compilation and the CRust compiler experiments must be tested separately; this downloader does not accelerate rustc.
- CRust's main repository still requires a chosen root LICENSE file before publication as a truly open-source project.

See `docs/LICENSING_AND_SAFETY.md` and `docs/INTEGRATION_PLAN.md` for additional guidance.
