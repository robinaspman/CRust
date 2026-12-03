"""The one file to read instead of the 116 repos: atlas (capabilities with file:line), real build settings,
and a checked verdict per repo. Args: ATLAS_DIR FACTS LEVERS VERDICTS OUT"""
import importlib.util
import json
import sys
from collections import Counter, defaultdict
from pathlib import Path

atlas_dir, facts_p, levers_p, verdicts_p, out_p = map(Path, sys.argv[1:6])
atlas = json.loads((atlas_dir / "atlas.json").read_text())
facts = {r["repo"]: r for r in json.loads(facts_p.read_text())}
levers = {r["repo"]: r for r in json.loads(levers_p.read_text())}
spec = importlib.util.spec_from_file_location("v", verdicts_p)
mod = importlib.util.module_from_spec(spec)
spec.loader.exec_module(mod)
V = mod.V
ROOT = "~/Downloads/rust-repos-staging"
# Where to actually read, per capability: chosen by hand after the atlas, every path checked to exist in the clones
CHECKED_SOURCE = {
    "incremental-and-fingerprints": "rust-lang/cargo `src/compiler/fingerprint/mod.rs`, `dirty_reason.rs`; rust-lang/rust `compiler/rustc_incremental/`",
    "build-caching": "mozilla/sccache `src/compiler/rust.rs` (what makes a rustc call cacheable), `src/cache/`",
    "build-timing-and-profiling": "rust-lang/cargo `src/compiler/timings/`; rust-lang/measureme `analyzeme/`; rust-lang/rustc-perf `collector/src/compile/`; sharkdp/hyperfine `src/benchmark/`",
    "job-scheduling-and-parallelism": "rust-lang/cargo `src/compiler/job_queue/`; rust-lang/rust `compiler/rustc_monomorphize/src/partitioning.rs` (codegen units)",
    "dependency-resolution-and-features": "rust-lang/cargo `src/resolver/features.rs`, `resolve.rs`; EmbarkStudios/cargo-deny `src/bans/` (duplicates, bans); nextest `workspace-hack/` (hakari)",
    "linking-and-codegen": "wild-linker/wild `libwild/`; rust-lang/rustc_codegen_cranelift `src/`; rui314/mold",
    "test-running": "nextest-rs/nextest `nextest-runner/src/config/` (profiles, test groups, retries)",
    "diagnostics-and-fixes": "rust-lang/cargo `crates/rustfix/src/` (applying suggestions); rust-lang/rust-clippy `clippy_utils/src/sugg.rs`",
    "binary-size-and-bloat": "AlexEne/twiggy `analyze/` (dominators, retained size); rust-lang/rust `compiler/rustc_monomorphize/`",
    "compile-memory": "nnethercote/dhat-rs `src/lib.rs` (peak heap); rust-lang/measureme (per-query memory)",
    "build-scripts-and-proc-macros": "dtolnay/syn, quote, proc-macro2 (the derive cost); rust-lang/cargo `crates/build-rs/`",
    "workspace-and-crate-graph": "rust-lang/cargo `src/compiler/unit_graph.rs`, `src/workspace/`",
}

# CRust's own modules per capability (src/*.rs, 12.17), checked by hand
CRUST_MODULES = {
    "incremental-and-fingerprints": "fingerprint.rs, rebuild_log.rs, engine.rs (why/predict), rdr.rs",
    "build-caching": "cache_stats.rs (sccache stats)",
    "build-timing-and-profiling": "timings.rs, benchmark.rs, trace.rs, `time`, engine.rs (predict --timings: critical path, 12.16)",
    "job-scheduling-and-parallelism": "ram.rs (RAM gate, safe jobs)",
    "dependency-resolution-and-features": "weak_spots.rs (unused deps, feature churn), peers.rs",
    "linking-and-codegen": "advisor.rs (proposals), peers.rs",
    "test-running": "test_merge.rs, test_drift.rs, bin_gate.rs",
    "diagnostics-and-fixes": "test_drift.rs (MachineApplicable only)",
    "binary-size-and-bloat": "bloat.rs (12.15; --against: what a change did)",
    "compile-memory": "ram.rs (ram-watch, ram-plan)",
    "build-scripts-and-proc-macros": "weak_spots.rs (build-script rerun, derive weight)",
    "workspace-and-crate-graph": "engine.rs (engine-map), partition.rs, layer.rs, shape.rs (12.17: the longest chain beside the peers)",
}


def name(repo: str) -> str:
    return repo.replace("__", "/")


def reuse(lic: str) -> str:
    l = lic.lower()
    if any(x in l for x in ("mit", "apache", "bsd", "isc", "unlicense", "cc0", "zlib")) and "gpl" not in l.replace(" or ", "|").split("|")[0]:
        return "reuse (keep notice)"
    if "mpl" in l:
        return "MPL: keep files separate"
    if "gpl" in l or "cddl" in l:
        return "ideas only"
    return "check per crate"


lines: list[str] = []
w = lines.append
w("# CRust — the 116 Rust repositories, consolidated")
w("")
w(f"Built 2026-12-02 by Architect (ZipMaster atlas, focus `rust-build`, atlas v{atlas.get('version')}) over the full git clones in "
  f"`{ROOT}`, then checked repo by repo by Claude. **Read this file instead of the repositories.** Each claim names its "
  "source (`repo: path:line` or the repo's Cargo.toml/.cargo/config.toml); open a clone only to go deeper on one of them.")
w("")
w("Companion files: `RUST_ECOSYSTEM_ATLAS.md` (desk research, 30 Nov, not checked against clones), `ECOSYSTEM_LESSONS.md`, "
  "`RUST_REPOS_INDEX.md`. Machine-readable: `data/rust_peers.json` (built into `cargo crust peers`) and the atlas JSON "
  "(`~/.local/share/apiplanner/crust-atlas/atlas.json`).")
w("")
w("## 1. How it was checked")
w("")
w("1. **Atlas (automatic):** every repo's source read file by file (vendored, `target/`, `.git` skipped; per-repo cap 12,000 files "
  "/ 60 MB, so rust-lang/rust, ferrocene and rustc-perf are sampled, not whole). Twelve build-tooling capabilities are matched on "
  "symbol names, paths and code lines; each keeps its strongest `file:line`.")
w("2. **Build settings (exact):** each root `Cargo.toml` `[profile.*]`/`[workspace]` and `.cargo/config.toml` parsed as TOML: the values the "
  "project really ships, not keywords.")
w("3. **By hand:** each repo's README lead, license, size, manifests, build scripts, proc-macro crates and last commit read, and a "
  "verdict written for CRust (section 5). Claims taken from memory were checked against the clones; two were wrong and corrected "
  "(Cargo's compiler lives in `src/compiler/` in this checkout; Wild's incremental linking is a goal, not shipped).")
w("")

# 2. CRust's place
w("## 2. What CRust covers, and the gaps")
w("")
w("The atlas ranks by evidence volume, so a huge repository can lead a capability it is not about: rustc-perf's "
  "evidence partly comes from benchmark copies in `collector/compile-benchmarks/` (libc, cargo), Ferrocene is a downstream "
  "copy of rustc (it doubles rust-lang/rust's weight), and wasm-bindgen leads dependency features only because `web-sys` "
  "has thousands of feature-gated files. **The column 'Checked source' is the one to read**; the atlas column is kept as evidence.")
w("")
w("| Capability | Checked source (read this) | Atlas lead (by volume) | Atlas read-first | CRust today |")
w("|---|---|---|---|---|")
placement = (atlas.get("target") or {}).get("placement") or {}
for cap in atlas["capabilities"]:
    best = (atlas.get("best") or {}).get(cap) or []
    if not best:
        continue
    lead = best[0]
    ev = ", ".join(f"`{e['file']}:{e['line']}`" for e in lead.get("evidence", [])[:3])
    place = placement.get(cap) or {}
    mods = CRUST_MODULES.get(cap, "")
    if place.get("gap") and cap == "binary-size-and-bloat":
        crust = mods + " — closed after the atlas ran"
    elif place.get("gap"):
        crust = "**gap**" + (f" (partly: {mods})" if mods else "")
    else:
        crust = mods or "cargo-crust"
    w(f"| {cap} | {CHECKED_SOURCE.get(cap, '')} | {lead['project']} ({lead.get('license')}) | {ev} | {crust} |")
w("")
w("Runner-ups per capability (score):")
w("")
for cap in atlas["capabilities"]:
    best = (atlas.get("best") or {}).get(cap) or []
    if len(best) > 1:
        w(f"- **{cap}:** " + ", ".join(f"{b['project']} ({b['score']})" for b in best[1:6]))
w("")

# 3. settings
w("## 3. What 116 projects really set (Cargo.toml / .cargo/config.toml)")
w("")
tally = Counter()
who = defaultdict(list)
for repo, r in levers.items():
    p = r.get("profiles") or {}
    dev, rel = p.get("dev") or {}, p.get("release") or {}
    for k, v in dev.items():
        if k == "package":
            key = ("dev", "package.<crate> overrides", "")
            tally[key] += 1
            who[key].append(f"{name(repo).split('/')[1]} ({', '.join(list(v)[:3])})")
        elif k == "build-override":
            tally[("dev", "build-override", "")] += 1
            who[("dev", "build-override", "")].append(name(repo).split("/")[1])
        else:
            key = ("dev", k, json.dumps(v))
            tally[key] += 1
            who[key].append(name(repo).split("/")[1])
    for k, v in rel.items():
        if isinstance(v, dict):
            key = ("release", k, "")
        else:
            key = ("release", k, json.dumps(v))
        tally[key] += 1
        who[key].append(name(repo).split("/")[1])
    for prof in p:
        if prof not in ("dev", "release", "test", "bench"):
            tally[("custom profile", prof, "")] += 1
            who[("custom profile", prof, "")].append(name(repo).split("/")[1])
w("| Where | Setting | Value | Projects | Who |")
w("|---|---|---|---|---|")
for (where, k, v), n in sorted(tally.items(), key=lambda kv: (kv[0][0] != "dev", -kv[1], kv[0])):
    if n < 2 and where == "custom profile":
        continue
    w(f"| {where} | `{k}` | {('`'+v+'`') if v else ''} | {n} | {', '.join(who[(where, k, v)][:8])} |")
w("")
w("Custom profiles used once: " + ", ".join(sorted(f"`{k}` ({who[(w_, k, v)][0]})" for (w_, k, v), n in tally.items()
                                                    if w_ == "custom profile" and n == 1)))
w("")
res = Counter(str(r.get("resolver")) for r in levers.values())
w(f"Resolver: {', '.join(f'{k}: {v}' for k, v in sorted(res.items()))}. Nextest config: "
  f"{sum(1 for r in levers.values() if r.get('nextest'))} projects.")
w("")
w("**Lessons for a fast edit loop** (each backed by the rows above):")
w("")
w("- `debug = \"line-tables-only\"` in dev (Dioxus, DataFusion, Biome, Polars, egglog, cargo-binstall): backtraces keep file:line, "
  "objects and links shrink. The MacroCrawler engine uses `debug = 1`.")
w("- Optimise hot dependencies inside dev (`[profile.dev.package.X] opt-level`): 24 projects; most common are `insta`/`similar` "
  "(snapshot diffs), hashes (`sha2`), compression (`miniz_oxide`, `zstd-sys`), and the project's own heavy core (rust-analyzer: "
  "rowan; Wasmer: cranelift-codegen). Compiled once, never rebuilt.")
w("- `build-override` for build scripts and proc macros (cargo-binstall, rustc_codegen_gcc, Prusti, Wasmtime, rustup …).")
w("- Separate ship profiles (`dist`, `release-lto`, `production`) from the iterate profile: `codegen-units = 1` (20 projects) and "
  "LTO (24) appear only in shipping profiles.")
w("- A `profiling` profile (8 projects; 14 counting release-with-debug kinds) so perf/samply runs don't slow normal release builds.")
w("- Non-portable flags to flag: `target-cpu=native` in build rustflags (candle).")
w("")

# 3b. workspace shapes (tools/repo_shapes.py → data/rust_workspace_shapes.json)
shapes_p = Path(__file__).resolve().parent.parent / "data" / "rust_workspace_shapes.json"
shapes = json.loads(shapes_p.read_text())["repos"] if shapes_p.is_file() else []
if shapes:
    w("## 3b. How the 116 workspaces are shaped (the build's critical path)")
    w("")
    w("Read from every clone's Cargo.toml (`tools/repo_shapes.py`, no cargo): the member crates and the **longest chain** of "
      "normal and build path dependencies between them. Cargo can build crates beside each other, but never the links of one "
      "chain: its length is the floor under a clean or deep rebuild, whatever the job count.")
    w("")
    multi = [r for r in shapes if r["crates"] >= 2]
    depths = sorted(r["depth"] for r in multi)
    w(f"{len(shapes)} repositories, {len(multi)} with two or more crates. Depth: median {depths[len(depths)//2]}, "
      f"90th percentile {depths[int(len(depths)*0.9)]}, deepest {depths[-1]}.")
    w("")
    w("| Repository | Crates | Depth | Most depended on | Longest chain (first links) |")
    w("|---|---|---|---|---|")
    for r in sorted(multi, key=lambda r: (-r["crates"], -r["depth"]))[:16]:
        chain = " → ".join(r["chain"][:5]) + (" → …" if len(r["chain"]) > 5 else "")
        w(f"| {name(r['repo'])} | {r['crates']} | {r['depth']} | {r['hub']} ({r['hub_dependents']}) | {chain} |")
    w("")
    support = ("test", "fixture", "mock", "diagnostic-tools", "docker", "bench", "dev-tools")  # = src/shape.rs
    sup = lambda c: any(x in c.lower() for x in support)
    large = [r for r in shapes if r["crates"] >= 30]
    under = [r for r in large if any(sup(b) and not sup(a) for a, b in zip(r["chain"], r["chain"][1:]))]
    w(f"**What the large workspaces have in common (measured):** {len(large) - len(under)} of the {len(large)} with 30+ crates "
      "have no test, fixture, mock, docker, bench or dev-tools crate under a product crate in their longest chain. Such kits "
      "are dev-dependencies there: Biome's `biome_test_utils` is a `[dev-dependencies]` entry in 26 crates and a normal one in 1. "
      "`cargo crust shape` sets a workspace beside these rows and flags each such link in its chain.")
    w("")
    w("**The MacroCrawler engine (2026-12-02):** 205 crates, depth 21 (peers of a like size: buck2 25, Biome 25, rust-lang/rust "
      "22, Ferrocene 22, Dioxus 13), so its depth is ordinary. Three support crates sit in it: `macrocrawler-five-set → "
      "macrocrawler-diagnostic-tools` (five-set uses `engineering_escalation` from it), `macrocrawler-diagnostics → "
      "macrocrawler-combined-test-support`, and `browser-engine → macrocrawler-docker` (behind its `docker` feature). "
      "**Measured with `cargo crust shape --cut` (12.18):** cutting the first link shortens the chain by one crate only "
      "(21 → 20), because `macrocrawler-run → macrocrawler-combined-test → macrocrawler-diagnostic-tools` keeps the tooling "
      "in it; cutting both test links also gives 20, as another chain of that length takes over. So the payoff of these "
      "cuts is one crate of the critical path, and fewer rebuilds when the tooling changes (diagnostic-tools 7 → 5).")
    w("")
    w("")

# 4. the upgrade made
w("## 4. Upgrades made from this read (2026-12-02)")
w("")
w("- **CRust 12.14 `cargo crust peers [--manifest Cargo.toml] [--json]`** (`src/peers.rs`, data `data/rust_peers.json`): a workspace's "
  "profiles beside these 116 projects, lever by lever, naming the projects that do it, and listing which crates the peers optimise "
  "in dev that are in *your* Cargo.lock. On the engine: dev.debug=1 → line-tables-only (6 peers); dev package candidates "
  "similar (6), miniz_oxide (3), sha2 (2) …; build-override already set; no profiling profile.")
w("- **CRust 12.15 `cargo crust bloat BINARY`** (`src/bloat.rs`): code size per crate, largest functions, generic functions "
  "compiled once per type, sections; the binary-size gap of section 2 (method of cargo-bloat, twiggy, cargo-llvm-lines). On the "
  "engine (336 MiB): serde_json `deserialize_struct` compiled **2,930 times = 20 MiB**; clap's derived `Args` parser is the "
  "largest function (440 KB); `.strtab`+`.symtab` 62 MiB (strip = false).")
w("- **CRust 12.15 `bloat --against OLD_BINARY`** (`api-p crust bloat --against prev`: the newest qualified engine build "
  "beside the one before): what a change did to file, `.text`, each crate and each generic function's copies. LLVM's local "
  "suffixes (`.llvm.123`, `.cold`) are dropped first, so a renamed copy is no false change. Two engine builds: 53 s in debug, "
  "4.8 s in release.")
w("- **CRust 12.16 `predict --timings cargo-timing.html`** (`api-p crust predict` passes the newest report itself): the crates "
  "that may rebuild, summed along their longest chain from the last build's measured per-crate seconds. On the 2026-12-02 "
  "engine change (sources_router.rs, accumulator_lead.rs): **~15.3 min** on the path acquisition-adapters → production-hydra "
  "→ validation → operator-runtime → … beside the real 16 min of the build before; api-p used seconds × crates before.")
w("- **CRust 12.17 `cargo crust shape`** (`src/shape.rs`, data `data/rust_workspace_shapes.json` from `tools/repo_shapes.py`; "
  "`api-p crust shape`): section 3b, the longest member-crate chain beside the 116 workspaces, support crates in it flagged.")
w("- **CRust 12.18 `shape --add|--cut DEPENDENT=DEPENDENCY`** (`api-p crust shape --add …`): the workspace as it would "
  "be: chain length before and after, how many members rebuild when the dependency changes, and a refusal when an "
  "edge closes a cycle. It answered two real questions the same day: the places tier could not take its trade words "
  "from public-data-production-hydra by dependency (a cycle: hydra already depends on the adapters crate), so the "
  "generated copy was the only way; and the recommended test-crate cuts are worth one crate of the chain (above).")
w("- **Bug fixes, 2026-12-02 (afternoon):** `target-usage` walked each profile folder twice (its parts, then the whole "
  "folder again) and stat'ed every file both times; now once, with folders free of `stat`: the engine's 165 GiB USB "
  "target went from over 60 s to 8.7 s. `bloat --against` prints the build folder and binary, not two full paths. "
  "APIPlanner's qualify counted CRust's own `cargo build` as an engine build and refused; it now counts only cargo/rustc "
  "inside the engine's folder. The engine build's green bar counts down the critical path (each link's seconds from "
  "`predict --timings`, `critical_path_steps`), and `scripts/cargo_bar.py` gives any cargo command the same bar.")
w("- **Recommendation, not applied (needs a full engine build to measure):** the engine reads JSON through both readers "
  "(639 `serde_json::from_str`, 1,141 `from_slice`, 7 `from_reader`); `StrRead` and `SliceRead` are different types, so a "
  "struct read both ways is compiled twice. `from_slice(s.as_bytes())` gives the same values for any `&str`. Measure: "
  "`api-p crust bloat` before/after (the `deserialize_struct` copies) and `api-p crust diff` on the build time.")
w("- **Architect (ZipMaster atlas)**: reads project folders and git checkouts, not only zips; new `--focus rust-build` taxonomy "
  "(12 capabilities); a root-level target crate now gets code evidence (its `src/` prefix never matched before) and a binary crate's "
  "`mod x;` list is read; license from Cargo.toml when there is no LICENSE file; tighter binary-size matching.")
w("")

# 5. per repo
w("## 5. Every repository, checked")
w("")
w("Role: **tool** builds/tests/caches/links Rust (CRust's own field) · **core** the toolchain · **analysis** reads or verifies Rust · "
  "**lib** a widely used library · **workload** a large project whose build is a test case · docs/other.")
w("")
proj = {p["zip"]: p for p in atlas.get("projects", [])}
by_role = defaultdict(list)
for repo in sorted(V, key=str.lower):
    by_role[V[repo][0]].append(repo)
for role in ("tool", "core", "analysis", "workload", "lib", "docs", "other"):
    if not by_role.get(role):
        continue
    w(f"### {role} ({len(by_role[role])})")
    w("")
    w("| Repository | License → use | Size | Build signals | For CRust |")
    w("|---|---|---|---|---|")
    for repo in by_role[role]:
        f = facts.get(repo, {})
        p = proj.get(repo, {})
        caps = sorted((p.get("capabilities") or {}).items(), key=lambda kv: -kv[1].get("score", 0))[:2]
        cap_txt = "; ".join(f"{c} `{(d.get('evidence') or [{}])[0].get('file','')}:{(d.get('evidence') or [{}])[0].get('line','')}`"
                            for c, d in caps if d.get("evidence"))
        signals = ", ".join(x for x in [f"{f.get('manifests')} manifests" if f.get("manifests") else "",
                                        f"{f.get('build_rs')} build.rs" if f.get("build_rs") else "",
                                        f"{f.get('proc_macro_crates')} proc-macro" if f.get("proc_macro_crates") else "",
                                        "nextest" if f.get("nextest_config") else "",
                                        ("levers: " + ",".join(f.get("levers", []))) if f.get("levers") else ""] if x)
        lic = f.get("license", "?")
        w(f"| [{name(repo)}](https://github.com/{name(repo)}) | {lic[:34]} → {reuse(lic)} | {f.get('rs_lines', 0):,} lines · "
          f"last {f.get('last_commit','?')} | {signals} | {V[repo][1]}" + (f" Atlas: {cap_txt}." if cap_txt else "") + " |")
    w("")

w("## 6. Reading a repo further")
w("")
w(f"Clones: `{ROOT}/<owner>__<repo>` (full history). Re-run the atlas (cached by git HEAD, only changed repos are read again):")
w("")
w("```")
w(f"api-p zipmaster atlas {ROOT} --focus rust-build --target /media/robin/KINGSTON/CRust_11_0 --jobs 4 --out ~/.local/share/apiplanner/crust-atlas")
w("cargo crust peers --manifest /path/to/Cargo.toml")
w("python3 tools/make_md.py ~/.local/share/apiplanner/crust-atlas data/repo_facts.json data/repo_levers.json tools/verdicts.py "
  "docs/RUST_REPOS_CONSOLIDATED.md   # this file again")
w(f"python3 tools/repo_shapes.py {ROOT} data/rust_workspace_shapes.json   # then rebuild CRust: the data is built in")
w("```")
out_p.write_text("\n".join(lines) + "\n")
print(out_p, len("\n".join(lines)), "bytes")
