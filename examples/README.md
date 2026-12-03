# Reproducible first CRust 4.0 experiment

Use a trusted Rust project and an internal SSD for the intensive Cargo builds. Keep the 128 GiB USB for source code, observations and research notes if it has limited sustained write performance.

```bash
# Run from CRust_4_0 after `cargo install --path .`.
cargo crust benchmark --manifest /project/Cargo.toml --output /tmp/crust-run-01 --runs 3 --operation build
cargo crust plan --path /tmp/crust-run-01 --budget-gib 10
cargo crust scan --path /tmp/crust-run-01 --duplicates --min-duplicate-mib 2 --compare-read-mib 256

# Select a single interesting file reported by `scan`:
cargo crust experiment --file /tmp/crust-run-01/debug/deps/libexample.rlib --levels 1,3,7
```

Note: sample path `libexample.rlib` is illustrative; select a file that actually exists in your own build directory. The output tree remains available after benchmarking; manually inspect or remove it only when you're finished, using your normal filesystem tools.

Compare runs made with the **same Rust version, dependencies, Cargo features, profile, CPU and filesystem**. Repeat experiments to establish noise/error bars. Never interpret zstd size alone as a promised saving from a future compiler change.
