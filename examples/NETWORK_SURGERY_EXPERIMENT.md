# CRust 21.0 Network Surgery lab

This research layer is optional: **no change to Cargo or rustc**.

```bash
python3 -m unittest discover -s tools/tests -p test_crust_network.py -v
cargo build --manifest-path experiments/crust-net-reqwest/Cargo.toml --release
```

When `CRUST_REQWEST_HELPER` is set to the compiled helper's absolute path,
the same local HTTP tests additionally exercise **real Rust-to-Python
integration** (an actual reqwest request to the loopback test server).

For actual files from a trusted source, obtain the expected SHA-256 **through
an independent trusted channel**. The project never fetches a SHA-256 from
the same unauthenticated response and calls it verification.

Use `python3 tools/crust_network.py --help` for the two commands. `bench`
reports times for a single transport and cannot establish one implementation
is universally faster. Real network performance depends on TLS handshake,
network conditions, connection reuse and runtime/process overhead.
