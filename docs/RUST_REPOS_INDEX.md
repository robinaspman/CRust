# Rust repositories index (116)

Read 2026-12-01 from shallow clones on the KINGSTON drive (`rust-repos/`). Machine-readable copy:
`data/rust_repos.json`; query it with `cargo crust ecosystem`. Facts only: no code from these projects is in CRust.
**MIT-ok** = CRust (MIT) could take code under that license, keeping its notice; the rest (GPL, LGPL, MPL, CDDL,
unknown) are ideas-only. What CRust learned from them: [ECOSYSTEM_LESSONS.md](ECOSYSTEM_LESSONS.md).

Totals: 28,030,236 lines of Rust in 6,784 crates · MIT-ok: 104 of 116 · licenses: MIT OR Apache-2.0 47, Apache-2.0 23, MIT 21, MPL-2.0 5, unknown 4, Apache-2.0 OR MIT 4, Apache-2.0 WITH LLVM-exception 2, Apache-2.0/MIT 2, Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT 2, GPL-3.0 1, CDDL-1.0 1, Unlicense OR MIT 1, CC0-1.0 1, LGPL 1, BSD 1

| # | Repository | License | MIT-ok | Crates | Rust lines | Topics | CRust relevance |
|---|---|---|---|---|---|---|---|
| 1 | mozilla/sccache | Apache-2.0 | yes | 3 | 68,430 | caching, compiler, storage | 12 |
| 2 | TheDan64/inkwell | Apache-2.0 | yes | 2 | 38,875 | build-speed, compiler | 8 |
| 3 | flamegraph-rs/flamegraph | MIT OR Apache-2.0 | yes | 1 | 1,394 | cargo-tooling, profiling | 7 |
| 4 | rust-embedded/cargo-binutils | MIT OR Apache-2.0 | yes | 1 | 977 | cargo-tooling, compiler | 7 |
| 5 | rust-lang/miri | MIT OR Apache-2.0 | yes | 28 | 136,778 | cargo-tooling, compiler | 7 |
| 6 | rui314/mold | MIT | yes | 27 | 91,921 | compiler, profiling | 6 |
| 7 | rust-fuzz/cargo-fuzz | MIT OR Apache-2.0 | yes | 1 | 3,704 | cargo-tooling, verification | 6 |
| 8 | transact-rs/sqlx | MIT OR Apache-2.0 | yes | 30 | 85,207 | build-speed, data | 6 |
| 9 | Byron/dua-cli | MIT | yes | 2 | 35,567 | storage, cli | 5 |
| 10 | bytecodealliance/cargo-component | Apache-2.0 WITH LLVM-exception | yes | 3 | 12,162 | cargo-tooling, wasm | 5 |
| 11 | wasmerio/wasmer | MIT | yes | 36 | 333,904 | cargo-tooling, cli | 5 |
| 12 | wild-linker/wild | MIT OR Apache-2.0 | yes | 7 | 123,036 | build-speed | 5 |
| 13 | cargo-bins/cargo-binstall | unknown | no | 18 | 32,350 | cargo-tooling | 4 |
| 14 | dfir-dd/dionysos | GPL-3.0 | no | 1 | 2,653 | cargo-tooling | 4 |
| 15 | EmbarkStudios/cargo-deny | MIT OR Apache-2.0 | yes | 53 | 24,064 | cargo-tooling | 4 |
| 16 | mozilla/cargo-vet | Apache-2.0/MIT | yes | 2 | 27,329 | cargo-tooling | 4 |
| 17 | obi1kenobi/cargo-semver-checks | Apache-2.0 OR MIT | yes | 637 | 49,874 | cargo-tooling | 4 |
| 18 | rust-lang/cargo | MIT OR Apache-2.0 | yes | 557 | 349,637 | cargo-tooling | 4 |
| 19 | sharkdp/hyperfine | MIT OR Apache-2.0 | yes | 1 | 8,802 | profiling, cli | 4 |
| 20 | cognitive-engineering-lab/argus | MIT | yes | 18 | 12,840 | compiler | 3 |
| 21 | dtolnay/proc-macro2 | MIT OR Apache-2.0 | yes | 4 | 7,839 | compiler | 3 |
| 22 | facebookexperimental/MIRAI | MIT | yes | 10 | 51,812 | compiler | 3 |
| 23 | ferrocene/ferrocene | Apache-2.0 | yes | 397 | 4,336,034 | compiler | 3 |
| 24 | jonhoo/inferno | CDDL-1.0 | no | 1 | 12,207 | profiling | 3 |
| 25 | mozilla/grcov | MPL-2.0 | no | 3 | 15,326 | compiler | 3 |
| 26 | rust-lang/compiler-builtins | MIT | yes | 14 | 56,225 | compiler | 3 |
| 27 | rust-lang/measureme | MIT OR Apache-2.0 | yes | 9 | 7,446 | compiler | 3 |
| 28 | rust-lang/polonius | Apache-2.0/MIT | yes | 3 | 6,709 | compiler | 3 |
| 29 | rust-lang/rustc-perf | unknown | no | 1021 | 3,329,119 | profiling | 3 |
| 30 | sslab-gatech/Rudra | Apache-2.0 | yes | 3 | 6,153 | compiler | 3 |
| 31 | tokio-rs/tracing | MIT | yes | 18 | 71,801 | profiling | 3 |
| 32 | tpt-solutions/tpt-moira | MIT OR Apache-2.0 | yes | 6 | 64,285 | compiler | 3 |
| 33 | bytecodealliance/wasm-tools | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | yes | 28 | 204,289 | wasm, cli | 2 |
| 34 | meta/buck2 | MIT OR Apache-2.0 | yes | 157 | 940,385 | packaging | 2 |
| 35 | rust-fuzz/afl.rs | Apache-2.0 | yes | 3 | 2,464 | verification | 2 |
| 36 | actix/actix-web | MIT OR Apache-2.0 | yes | 11 | 93,595 | web | 1 |
| 37 | AlexEne/twiggy | Apache-2.0 | yes | 8 | 6,569 | wasm | 1 |
| 38 | apache/arrow-rs | Apache-2.0 | yes | 30 | 545,891 | data | 1 |
| 39 | bytecodealliance/wasmtime | Apache-2.0 WITH LLVM-exception | yes | 103 | 844,998 | cli | 1 |
| 40 | bytecodealliance/wit-bindgen | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | yes | 15 | 62,256 | cli | 1 |
| 41 | clap-rs/clap | MIT OR Apache-2.0 | yes | 8 | 84,730 | cli | 1 |
| 42 | diesel-rs/diesel | Apache-2.0 | yes | 49 | 206,806 | data | 1 |
| 43 | gfx-rs/wgpu | MIT OR Apache-2.0 | yes | 35 | 406,920 | wasm | 1 |
| 44 | hyperium/hyper | MIT | yes | 1 | 36,523 | web | 1 |
| 45 | mstange/samply | Apache-2.0 | yes | 15 | 74,816 | cli | 1 |
| 46 | pola-rs/polars | MIT | yes | 46 | 659,563 | data | 1 |
| 47 | rust-lang/rust-analyzer | MIT OR Apache-2.0 | yes | 49 | 597,584 | web | 1 |
| 48 | rustsec/rustsec | unknown | no | 20 | 34,255 | data | 1 |
| 49 | seanmonstar/reqwest | MIT OR Apache-2.0 | yes | 2 | 28,162 | web | 1 |
| 50 | smol-rs/smol | Apache-2.0 OR MIT | yes | 1 | 1,770 | web | 1 |
| 51 | tokio-rs/axum | MIT | yes | 60 | 49,418 | web | 1 |
| 52 | wasm-bindgen/wasm-bindgen | MIT OR Apache-2.0 | yes | 63 | 391,081 | wasm | 1 |
| 53 | wasm-bindgen/wasm-pack | MIT OR Apache-2.0 | yes | 2 | 8,744 | wasm | 1 |
| 54 | AeneasVerif/charon | Apache-2.0 | yes | 27 | 95,990 |  | 0 |
| 55 | apache/datafusion | Apache-2.0 | yes | 51 | 1,089,928 |  | 0 |
| 56 | axodotdev/cargo-dist | MIT OR Apache-2.0 | yes | 13 | 34,709 |  | 0 |
| 57 | bevyengine/bevy | MIT OR Apache-2.0 | yes | 104 | 728,428 |  | 0 |
| 58 | biomejs/biome | MIT OR Apache-2.0 | yes | 113 | 1,418,380 |  | 0 |
| 59 | bootandy/dust | Apache-2.0 | yes | 1 | 5,159 |  | 0 |
| 60 | BurntSushi/ripgrep | Unlicense OR MIT | yes | 11 | 58,530 |  | 0 |
| 61 | casey/just | CC0-1.0 | yes | 3 | 66,694 |  | 0 |
| 62 | creusot-rs/creusot | LGPL | no | 15 | 101,297 |  | 0 |
| 63 | cross-rs/cross | MIT OR Apache-2.0 | yes | 2 | 16,620 |  | 0 |
| 64 | crossbeam-rs/crossbeam | MIT OR Apache-2.0 | yes | 8 | 46,491 |  | 0 |
| 65 | DioxusLabs/dioxus | MIT OR Apache-2.0 | yes | 123 | 203,168 |  | 0 |
| 66 | dtolnay/cxx | MIT OR Apache-2.0 | yes | 8 | 24,449 |  | 0 |
| 67 | dtolnay/quote | MIT OR Apache-2.0 | yes | 2 | 3,627 |  | 0 |
| 68 | dtolnay/syn | MIT OR Apache-2.0 | yes | 15 | 71,050 |  | 0 |
| 69 | eddinos2/aletheia | MIT OR Apache-2.0 | yes | 3 | 96,866 |  | 0 |
| 70 | egraphs-good/egg | MIT | yes | 1 | 12,015 |  | 0 |
| 71 | egraphs-good/egglog | MIT | yes | 10 | 83,296 |  | 0 |
| 72 | flux-rs/flux | MIT | yes | 26 | 122,478 |  | 0 |
| 73 | google/autocxx | MIT OR Apache-2.0 | yes | 20 | 37,840 |  | 0 |
| 74 | huggingface/candle | MIT OR Apache-2.0 | yes | 25 | 226,673 |  | 0 |
| 75 | model-checking/kani | MIT OR Apache-2.0 | yes | 240 | 160,904 |  | 0 |
| 76 | mozilla/cbindgen | MPL-2.0 | no | 30 | 19,950 |  | 0 |
| 77 | mozilla/uniffi-rs | MPL-2.0 | no | 88 | 77,372 |  | 0 |
| 78 | napi-rs/napi-rs | MIT | yes | 19 | 115,247 |  | 0 |
| 79 | nextest-rs/nextest | MIT OR Apache-2.0 | yes | 18 | 128,140 |  | 0 |
| 80 | nnethercote/dhat-rs | MIT OR Apache-2.0 | yes | 1 | 2,566 |  | 0 |
| 81 | pkolaczk/fclones | MIT | yes | 2 | 12,709 |  | 0 |
| 82 | prusti/prusti | Apache-2.0 | yes | 43 | 123,105 |  | 0 |
| 83 | PyO3/maturin | MIT OR Apache-2.0 | yes | 68 | 39,973 |  | 0 |
| 84 | PyO3/pyo3 | MIT OR Apache-2.0 | yes | 36 | 128,269 |  | 0 |
| 85 | raviqqe/melior | Apache-2.0 | yes | 2 | 16,612 |  | 0 |
| 86 | rayon-rs/rayon | MIT OR Apache-2.0 | yes | 5 | 41,660 |  | 0 |
| 87 | rome/tools | MIT | yes | 50 | 300,186 |  | 0 |
| 88 | Rust-GPU/rust-cuda | Apache-2.0 | yes | 43 | 78,763 |  | 0 |
| 89 | Rust-GPU/rust-gpu | MIT OR Apache-2.0 | yes | 86 | 69,732 |  | 0 |
| 90 | rust-lang/backtrace-rs | MIT OR Apache-2.0 | yes | 8 | 9,192 |  | 0 |
| 91 | rust-lang/book | Apache-2.0 | yes | 557 | 17,805 |  | 0 |
| 92 | rust-lang/chalk | MIT OR Apache-2.0 | yes | 8 | 53,460 |  | 0 |
| 93 | rust-lang/futures-rs | Apache-2.0 | yes | 15 | 45,373 |  | 0 |
| 94 | rust-lang/goals | MIT | yes | 4 | 10,224 |  | 0 |
| 95 | rust-lang/reference | Apache-2.0 | yes | 7 | 9,532 |  | 0 |
| 96 | rust-lang/regex | MIT OR Apache-2.0 | yes | 8 | 162,243 |  | 0 |
| 97 | rust-lang/rust | Apache-2.0 | yes | 382 | 4,135,219 |  | 0 |
| 98 | rust-lang/rust-bindgen | BSD | yes | 6 | 93,061 |  | 0 |
| 99 | rust-lang/rust-clippy | MIT OR Apache-2.0 | yes | 70 | 301,280 |  | 0 |
| 100 | rust-lang/rustc_codegen_cranelift | Apache-2.0 | yes | 2 | 23,149 |  | 0 |
| 101 | rust-lang/rustc_codegen_gcc | MIT OR Apache-2.0 | yes | 6 | 38,298 |  | 0 |
| 102 | rust-lang/rustfmt | Apache-2.0 OR MIT | yes | 19 | 69,615 |  | 0 |
| 103 | rust-lang/rustup | MIT OR Apache-2.0 | yes | 1 | 45,740 |  | 0 |
| 104 | rust-unofficial/awesome-rust | unknown | no | 1 | 1,452 |  | 0 |
| 105 | rustls/rustls | Apache-2.0 | yes | 15 | 86,223 |  | 0 |
| 106 | safer-rust/RAPx | MPL-2.0 | no | 413 | 98,980 |  | 0 |
| 107 | serde-rs/json | MIT OR Apache-2.0 | yes | 3 | 23,438 |  | 0 |
| 108 | serde-rs/serde | Apache-2.0 | yes | 6 | 42,625 |  | 0 |
| 109 | servo/servo | MPL-2.0 | no | 86 | 590,068 |  | 0 |
| 110 | tauri-apps/tauri | Apache-2.0 OR MIT | yes | 25 | 115,594 |  | 0 |
| 111 | tokio-rs/loom | MIT | yes | 1 | 10,918 |  | 0 |
| 112 | tokio-rs/tokio | MIT | yes | 12 | 192,196 |  | 0 |
| 113 | tower-rs/tower | MIT | yes | 5 | 16,170 |  | 0 |
| 114 | tracel-ai/burn | MIT OR Apache-2.0 | yes | 65 | 503,994 |  | 0 |
| 115 | trailofbits/dylint | Apache-2.0 | yes | 65 | 27,987 |  | 0 |
| 116 | verus-lang/verus | MIT | yes | 59 | 762,245 |  | 0 |
