# Licensing and supply-chain guardrails for CRust

This downloader deliberately applies a narrower rule than "anything open source".

## Eligibility rule

The exact Git commit archive must contain a project-level MIT license text. A repository that explicitly declares a non-MIT SPDX identifier is refused. Repositories with GitHub SPDX `NOASSERTION` are accepted only when a standard project-level MIT text can be identified in a recognized license file.

This **does not** certify all code in that archive. In particular:

- Files may carry individual SPDX exceptions or distinct copyright terms.
- Vendored code, submodules, binaries, assets and documentation can have different licensing.
- Build-time and transitive Cargo dependencies have their own licensing obligations.
- GitHub metadata and a license file are evidence, not a legal opinion.
- Public visibility alone does not grant a right to reuse source code.

Examples intentionally excluded from MIT-only curation:

- `mozilla/sccache`: Apache-2.0.
- `gyscos/zstd-rs`: BSD-3-Clause (its Rust bindings; native zstd component has separate terms).
- `BLAKE3-team/BLAKE3`: CC0/Apache licensing options, not MIT.

MIT is permissive and typically allows commercial and noncommercial use and redistribution; retaining the original copyright and permission notice is an essential condition.

## What the script never does

- It does **not** rewrite Cargo.toml, Cargo.lock, or source code.
- It does **not** execute downloaded programs, `build.rs`, procedural macros, or tests.
- It does **not** delete or overwrite Cargo's target directory.
- It does **not** treat a public API hash or matching binary bytes as permission to skip compilation.
- It does **not** silently extract to your existing project directory.

Archive-only mode is recommended for initial inspection. The optional unpack mode rejects symlinks, path traversal, special files, and oversized unpacked archives. Existing extraction destinations are not overwritten.

## What to do before publication

1. Select the license for CRust itself and include a root `LICENSE` file (the examined CRust 11.0 ZIP had none).
2. Record the exact versions of source dependencies in `Cargo.lock`.
3. Run a license scanner (`cargo-deny`, `cargo-about`) and inspect individual exceptions.
4. Check for security advisories and maintainers' release notes.
5. Keep original copyright/permission notices and attribution.
6. Consider whether Apache-2.0, BSD-3-Clause, and CC0 tools could also be used legally with the license selected for CRust (different terms apply).

This README is practical engineering guidance and not legal advice.
