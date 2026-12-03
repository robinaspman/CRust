# CRust 11.0 — Rustdoc JSON probe

Nightly Rust is required to generate real compiler documentation metadata.

```bash
rustup toolchain install nightly
cargo run -- api-probe --output /tmp/crust11-body-01 --scenario private-equivalent --json
cargo run -- api-probe --output /tmp/crust11-const-01 --scenario public-const --json
cargo run -- api-probe --output /tmp/crust11-add-01 --scenario public-addition --json
```

The expected *hypothesis* is that the unchanged function signature in the first case will lead to no observed rustdoc public-surface change; the constant change and public addition should be detected. Actual outcomes have **not** been run or measured here. Check `report.json`, `before-rustdoc.json`, and `after-rustdoc.json` and report unexpected output to CRust as a regression fixture.

Never use an unchanged rustdoc report to skip a downstream build. The rustc `public_api_hash` implementation must make that decision within its own dependency and code-generation rules.
