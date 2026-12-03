# CRust 21.0 — Network Surgery: opt-in HTTP transfer and verification laboratory

## Scope and why

CRust 20 studied compiler-derived public hashes; CRust 21 retains those
experiments and introduces a **separate network research module** for future
source-download / remote-cache / compressed-artifact work. Networking is *not*
a direct cure for local compilation time or target-directory growth.

Cargo already has `http-transport-curl` and `http-transport-reqwest` paths in
its source. Rustup also favors reqwest. We do not fork Cargo or claim that
rewriting cURL makes it faster. See upstream links at the end.

## Actually implemented in 21.0

1. `tools/crust_network.py` provides an isolated Python standard-library
   HTTPS downloader with an exact-host allowlist, expected SHA-256,
   streaming length bound, redirect prohibition, non-overwrite behavior,
   transfer timing, and JSON output.
2. An optional Rust-native `reqwest` transfer executable lives in
   `experiments/crust-net-reqwest`. It uses blocking reqwest 0.13.5 with
   rustls, disables HTTP redirects and proxy inheritance, caps streamed data,
   and checks SHA-256. It is not referenced from root `Cargo.toml`.
3. The Python control app can invoke the Rust helper with `--backend reqwest`
   and independently verify the emitted file before declaring success.
4. A single-backend benchmark mode records independent runs, transfer times,
   checksums and retained bytes. Measurements are *not* attribution of
   performance gains. A fair comparison must control TLS, startup overhead,
   cache state, network latency, proxies and remote endpoint variance.
5. A local HTTP test server exercises download safety without fetching
   untrusted Internet code. The optional GitHub Actions job builds and integration-tests
   the reqwest helper; it has **not** been executed in this authoring environment.
6. `research/network_adapters.json` catalogs urlx, rsurl and sccache for
   future research. Their integration is **not implemented**.

## Core safety contract

- Exact expected host (`--allow-host`) and HTTPS required for ordinary traffic.
- Plain HTTP permitted only for an explicitly enabled literal 127.0.0.1/::1
  local test endpoint.
- Redirects are rejected, rather than automatically allowing origin changes.
- All downloaded data is bounded and content verified against an expected
  SHA-256 supplied separately from the transfer.
- An existing destination is never intentionally overwritten.
- CRust never executes received data, imports projects, changes Cargo config,
  bypasses rustc, or mutates a developer's existing cache.
- **Trusted-endpoint requirement:** A user-specified DNS host may still be
  vulnerable to DNS rebinding or local network resolution. The current CLI
  is appropriate for approved research endpoints, not untrusted multi-tenant
  URL submission. For cloud deployment, pin resolved public addresses and
  enforce an egress firewall.
- Credential handling and GitHub redirects are deliberately out of scope.
- The Rust helper's exit record is not trusted: the Python parent rehashes
  the resulting file.

## Usage

```bash
# Run real local Python network tests without Cargo:
python3 -m unittest discover -s tools/tests -p test_crust_network.py -v

# Build experimental Rust transport (requires Cargo, pulls crates.io dependencies):
cargo build --manifest-path experiments/crust-net-reqwest/Cargo.toml --release

# Download a known artifact from an approved HTTPS host; replace placeholder hash:
python3 tools/crust_network.py fetch \
  --url https://example.com/archive.bin --allow-host example.com \
  --sha256 <EXPECTED_64_HEX_SHA256> --out /tmp/known-artifact.bin

# Compare repeated trials of ONE transport (do not claim a cross-engine speedup):
python3 tools/crust_network.py bench \
  --url https://example.com/archive.bin --allow-host example.com \
  --sha256 <EXPECTED_64_HEX_SHA256> --backend reqwest \
  --helper experiments/crust-net-reqwest/target/release/crust-net-reqwest \
  --output /tmp/crust21-reqwest-bench --runs 5
```

The `bench` command stores the downloaded fixtures in a new directory so
retained footprint is auditable. Never use untrusted inputs; URL-based HTTP
clients can still expose internal networks without network-level controls.

## Surgical development sequence

| Phase | Deliverable | Status |
|---|---|---|
| N1 | Exact-host, pinned-hash bounded transfer contract | Implemented; Python loopback tested |
| N2 | Optional reqwest helper + parent verification | Implemented; Rust build unverified locally |
| N3 | CI proof of Rust helper integration | Workflow authored, execution unverified |
| N4 | Baseline vs Rust end-to-end comparison at controlled endpoints | Not yet executed |
| N5 | Source-fetcher transport integration with GitHub redirect rules | Not implemented |
| N6 | Adapter audit for urlx / rsurl | Research only |
| N7 | Authenticated content-addressed remote artifact caching | Not implemented |
| N8 | Benchmark remote caching + compile time + storage together | Not implemented |

## Dependency reproducibility

The experiment fixes the direct `reqwest` version, but cannot pin all
transitive crates without a checked-in `Cargo.lock`. Because Cargo is not
available in this environment, **no lockfile is generated or fabricated**.
Before a release-quality measurement, run `cargo generate-lockfile --manifest-path
experiments/crust-net-reqwest/Cargo.toml` on a Rust machine, review the
transitive dependencies, and commit that generated lockfile.

## Critical boundaries

- This is not a libcurl-compatible replacement and does not change Cargo's
  own transport backend.
- Remote cache reuse must additionally verify compiler versions, build flags,
  dependencies and trusted cache keys. File hashing alone is not sufficient.
- Bundling additional networking crates can worsen **compile time and storage**;
  the helper therefore remains isolated from the main `cargo-crust` crate.
- The parent CRust project does not yet include a settled top-level open-source
  license. Do not copy external source just because it has an MIT option.
- No real compiler speedup, disk savings or production throughput improvements
  are claimed as part of this release.

## Official/reference links

- Cargo source transport flags: https://github.com/rust-lang/cargo/blob/master/Cargo.toml
- Rustup downloader migration: https://blog.rust-lang.org/inside-rust/2026/07/03/rustup-update-1.30/
- reqwest docs: https://docs.rs/reqwest/latest/reqwest/
- sccache project: https://github.com/mozilla/sccache
