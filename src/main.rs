//! CRust 1.0 — Storage analysis and compilation compatibility research.
//! Nothing here rewrites, deletes, or compresses Cargo build artifacts.
mod artifact;
mod ecosystem;
mod peers;
mod shape;
mod bloat;
mod engine;
mod timings;
mod backtest;
mod fingerprint;
mod interface;
mod layer;
mod problems;
mod ram;
mod weak_spots;
mod partition;
mod rdr;
mod test_drift;
mod speed;
mod test_merge;
mod bin_gate;
mod momo;
mod rebuild_log;
mod runs;
mod rustdoc_api;
mod advisor;
mod cache_stats;
mod benchmark;
mod compression;
mod impact;
mod trace;
mod trial;
mod matrix;
mod scan;
mod setup;
mod test_imports;
mod snapshot;
mod util;

use scan::{Report, ScanOptions};
use std::collections::BTreeMap;
use std::env;
use std::path::PathBuf;
use std::process;
use util::{format_size, json_escape, GIB};

struct ScanConfig {
    root: PathBuf,
    json: bool,
    budget_gib: Option<f64>,
    snapshot: Option<PathBuf>,
    options: ScanOptions,
}
struct PlanConfig {
    root: PathBuf,
    budget_gib: f64,
    json: bool,
}
struct BenchmarkConfig {
    manifest: PathBuf,
    output: PathBuf,
    runs: usize,
    operation: String,
    offline: bool,
    json: bool,
}
struct ExperimentConfig {
    source: PathBuf,
    levels: Vec<u8>,
    max_bytes: u64,
    json: bool,
}
struct DiffConfig {
    before: PathBuf,
    after: PathBuf,
    json: bool,
    top: usize,
}

struct EngineArgs { metadata: Option<PathBuf>, manifest: PathBuf, package: String, json: bool, top: usize, sections: Vec<String>, changed: Vec<PathBuf>, changed_from: Option<PathBuf>, log: Option<PathBuf>, graph: bool, tree: Option<PathBuf>, plain_tree: Option<PathBuf>, section_trees: Vec<(String, PathBuf)>, timings: Vec<PathBuf>, cold: bool }

enum Command { Momo { root: PathBuf, manifest: Option<PathBuf>, min_body: usize, apply: bool, backup: PathBuf, top: usize, json: bool }, GateBins { manifest: PathBuf, krate: Option<String>, feature: String, apply: bool, backup: PathBuf, json: bool }, MergeTests { manifest: PathBuf, krate: Option<String>, apply: bool, backup: PathBuf, json: bool }, Speed { root: PathBuf, top: usize, json: bool }, Time { runs: usize, argv: Vec<String>, json: bool }, TestDrift { messages: PathBuf, root: PathBuf, apply: bool, backup: PathBuf, json: bool }, Rdr { manifest: PathBuf, commits: usize, top: usize, json: bool }, Partition { manifest: PathBuf, krate: Option<String>, top: usize, json: bool }, WeakSpots { manifest: PathBuf, top: usize, sources: bool, patch: Option<PathBuf>, remove_unused: bool, json: bool }, RamWatch(ram::WatchConfig), RamPlan { profile: PathBuf, profile_name: String, jobs: Option<usize>, top: usize, json: bool }, RunsUsage { path: PathBuf, keep_hours: u64, top: usize, json: bool }, Layer { action: String, manifest: PathBuf, target: Option<PathBuf>, html: Option<PathBuf>, map: Option<PathBuf>, stats: Option<PathBuf>, receipts: Option<PathBuf>, plan: Option<PathBuf>, rest: Vec<String>, json: bool }, TestImports { files: Vec<PathBuf>, json: bool }, ReportDiff { before: PathBuf, after: PathBuf, json: bool }, Setup { manifest: PathBuf, json: bool }, CacheStats { stats: Option<PathBuf>, tool: String, json: bool }, Timings { html: PathBuf, top: usize, json: bool }, Backtest { dir: PathBuf, window: usize, last: usize, json: bool }, CodegenPlan { html: PathBuf, manifest: PathBuf, profile: String, min: f64, json: bool }, Ecosystem(ecosystem::Query, bool), Peers { manifest: PathBuf, json: bool }, Shape { metadata: Option<PathBuf>, manifest: PathBuf, adds: Vec<(String, String)>, cuts: Vec<(String, String)>, json: bool }, Bloat { binary: PathBuf, against: Option<PathBuf>, top: usize, json: bool }, EngineMap(EngineArgs), Predict(EngineArgs), Why(EngineArgs), RustdocDiff { before: PathBuf, after: PathBuf, json: bool }, ApiProbe { output: PathBuf, scenario: trial::Scenario, json: bool }, Interface { before: PathBuf, after: PathBuf, json: bool }, RebuildLog { log: PathBuf, json: bool }, Fingerprints { root: PathBuf, json: bool }, Scan(ScanConfig), Diff(DiffConfig), Plan(PlanConfig), Experiment(ExperimentConfig), Benchmark(BenchmarkConfig), Impact(impact::Config), Trace(trace::Config), Trial(trial::Config), Matrix(matrix::Config), Help }

fn usage() {
    println!("CRust 23 — Engine Link + compiler research (cargo-crust {})", env!("CARGO_PKG_VERSION"));
    println!("Usage:");
    println!("  cargo crust engine-map [--metadata FILE | --manifest Cargo.toml] [--package BIN] [--top N] [--json]");
    println!("                         [--plain-tree FILE] [--section-tree NAME=FILE ...]   (saved cargo tree -p output)");
    println!("  cargo crust predict [--metadata FILE | --manifest Cargo.toml] [--package BIN] [--sections a,b] [--tree FILE]");
    println!("                      [--section-tree NAME=FILE ...]");
    println!("                      (--changed FILE ... | --changed-from LIST.txt) [--timings cargo-timing.html ...] [--cold] [--json]");
    println!("  cargo crust why --log BUILD.log [--metadata FILE | --manifest Cargo.toml] [--json]");
    println!("  cargo crust momo [--root DIR] [--manifest Cargo.toml: members only] [--min-body 20] [--top 15] [--apply] [--json]   (generic only to convert an argument → one compiled body)");
    println!("  cargo crust gate-bins [--manifest Cargo.toml] [--crate NAME] [--feature tools] [--apply] [--json]   (tool binaries only with --features)");
    println!("  cargo crust merge-tests [--manifest Cargo.toml] [--crate NAME] [--apply] [--backup DIR] [--json]   (one test binary per crate)");
    println!("  cargo crust speed [--root DIR] [--top 15] [--json]   (SpeedMeistro's runtime checks for Rust: blocking in async, N+1 awaits, regex per pass …)");
    println!("  cargo crust time [--runs 3] [--json] -- CMD ARGS…   (median of N runs, as SpeedMeistro's run)");
    println!("  cargo crust test-drift --messages FILE [--root DIR] [--apply] [--backup DIR] [--json]   (tests behind their types: rustc's own fixes applied)");
    println!("  cargo crust rdr [--manifest Cargo.toml] [--commits 200] [--top 15] [--json]   (Relink Don't Rebuild, replayed on the git history)");
    println!("  cargo crust partition [--manifest Cargo.toml] [--crate NAME] [--top 15] [--json]   (what an edit recompiles; the interface partition that stops it)");
    println!("  cargo crust weak-spots [--manifest Cargo.toml] [--top 15] [--no-sources] [--patch FILE] [--remove-unused] [--json]   (where rustc/cargo are weak on this workspace, with the fixes)");
    println!("  cargo crust ram-watch [--until-pid PID | --seconds N] [--interval-ms 250] [--profile FILE] [--json]   (each crate's peak memory, beside a build)");
    println!("  cargo crust ram-plan [--profile FILE] [--profile-name release] [--jobs N] [--top 12] [--json]   (heaviest crates, safe jobs, levers)");
    println!("  crust-ram-gate <rustc> <args…>   (cargo-crust linked under that name, as RUSTC_WRAPPER: heavy crates wait for memory)");
    println!("  cargo crust runs-usage [--path runs/testing/runs] [--keep-hours 24] [--json]   (engine run data on disk)");
    println!("  cargo crust problems [--manifest Cargo.toml] [--map engine-map.json] [--json]   (Rust's build problems, mapped)");
    println!("  cargo crust target-usage [--manifest Cargo.toml] [--target DIR] [--json]   (what the target folder holds)");
    println!("  cargo crust advise [--manifest Cargo.toml] [--map engine-map.json] [--html timing.html] [--apply-plan PROPOSAL.md] [--json]");
    println!("  cargo crust build [--manifest Cargo.toml] [--json] -- CARGO BUILD ARGS   (measured; report in <target>/crust/)");
    println!("  cargo crust test-imports FILE.rs ... | --files-from LIST [--json]   (test modules missing a use super::)");
    println!("  cargo crust report-diff BEFORE.json AFTER.json [--json]   (two `cargo crust build` reports: did a measure help?)");
    println!("  cargo crust setup [--manifest Cargo.toml] [--json]   (profiles, compile cache, linker, target filesystem)");
    println!("  cargo crust cache-stats [--stats saved.json] [--tool sccache] [--json]   (the rustc-wrapper cache)");
    println!("  cargo crust timings [--html target/cargo-timings/cargo-timing.html] [--top N] [--json]   (cargo build --timings)");
    println!("  cargo crust codegen-plan [--html REPORT] [--manifest Cargo.toml] [--profile release] [--min-seconds 60] [--json]   (opt-level tables for codegen-bound crates)");
    println!("  cargo crust backtest [--dir target/cargo-timings] [--window 3] [--last 14] [--json]   (predict's rebuild time vs real builds)");
    println!("  cargo crust bloat BINARY [--against OLD_BINARY] [--top N] [--json]   which crates make a binary big; with --against, what a change did");
    println!("  cargo crust shape [--manifest Cargo.toml | --metadata FILE] [--add|--cut DEPENDENT=DEPENDENCY …] [--json]   the longest chain of member crates (the critical path) beside 116 projects' workspace shapes");
    println!("  cargo crust peers [--manifest Cargo.toml] [--json]   your build profiles beside 116 Rust projects' real settings");
    println!("  cargo crust ecosystem [--topic caching|build-speed|cargo-tooling|compression|storage|...] [--mit-only]");
    println!("                        [--search WORD] [--top N] [--json]   (116 Rust repositories, facts only)");
    println!("  cargo crust fingerprints [--path TARGET_DIR] [--json]");
    println!("  cargo crust rustdoc-diff --before BEFORE.json --after AFTER.json [--json]");
    println!("  cargo crust api-probe --output NEW_DIR [--scenario private-equivalent|private-value|inline-value|public-const|public-addition] [--json]");
    println!("  cargo crust interface --before FILE.json --after FILE.json [--json]");
    println!("  cargo crust rebuild-log --log CARGO_LOG.txt [--json]");
    println!("  cargo crust scan [--path PATH] [--budget-gib N] [--json]");
    println!("                   [--snapshot NEW_FILE] [--duplicates]");
    println!("                   [--compare-read-mib N] [--min-duplicate-mib N] [--top N]");
    println!("  cargo crust diff --before FILE --after FILE [--json] [--top N]");
    println!("  cargo crust plan --path /path/to/target --budget-gib 10 [--json]");
    println!("  cargo crust experiment --file PATH [--levels 1,3,7] [--max-mib 128] [--json]");
    println!("  cargo crust benchmark --manifest Cargo.toml --output NEW_DIR [--runs 2] [--operation build|check] [--offline] [--json]");
    println!("  cargo crust impact --package PKG [--metadata metadata.json | --manifest Cargo.toml] [--json] [--top N]");
    println!("  cargo crust trace --manifest Cargo.toml --output NEW_DIR [--runs 2] [--operation build|check|test-no-run] [--offline] [--reuse] [--json]");
    println!("  cargo crust trial --output NEW_DIR [--operation check|build] [--json]");
    println!("  cargo crust matrix --output NEW_DIR [--operation check|build] [--scenarios all|private-equivalent,private-value,inline-value,public-const,public-addition] [--json]");
    println!("  cargo run -- scan --path /path/to/target --budget-gib 10");
    println!("Exit codes: 0 success, 1 error, 2 budget exceeded.");
    println!("No existing project or Cargo build files are modified or deleted.");
    println!("Snapshots are written ONLY when --snapshot is supplied and never overwritten.");
    println!("Experiment requires local zstd; its temporary files are created outside your build directory.");
    println!("Impact reports potential graph dependents, NOT actual rebuild requirements.");
    println!("Trace invokes Cargo and project build scripts; pass a trusted project only.");
    println!("Trial copies a bundled four-crate workspace into NEW_DIR and edits ONLY that copy.");
    println!("Matrix creates separate disposable workspaces for five change-sensitivity experiments.");
    println!("Matrix and trial now capture and compare real compiler artifacts byte-for-byte (up to 128 MiB per case).");
    println!("Fingerprint records are private Cargo cache metadata, NOT compiler-verified interface hashes.");
    println!("Interface manifests are UNAUTHENTICATED experimental inputs; matching hashes authorize NO reuse.");
    println!("Rebuild-log inspects unstable Cargo diagnostic text, with no build execution or raw-path exports.");
    println!("The api-probe command requires Cargo + nightly Rust and only changes a disposable fixture.");
    println!("Rustdoc JSON does NOT provide ABI proof or authorize downstream compilation reuse.");
    println!("No API/ABI compatibility proof or unsafe compilation skipping is attempted.");
}

fn next_arg(args: &[String], i: &mut usize, flag: &str) -> Result<String, String> {
    *i += 1;
    args.get(*i).cloned().ok_or_else(|| format!("{flag} requires a value"))
}
fn finite_nonnegative(raw: String, flag: &str) -> Result<f64, String> {
    let v: f64 = raw.parse().map_err(|_| format!("{flag} requires a number"))?;
    if !v.is_finite() || v < 0.0 { return Err(format!("{flag} requires a finite nonnegative number")); }
    Ok(v)
}
fn bounded_u(raw: String, flag: &str, max: usize) -> Result<usize, String> {
    let n: usize = raw.parse().map_err(|_| format!("{flag} requires an integer"))?;
    if n == 0 || n > max { return Err(format!("{flag} requires an integer from 1 to {max}")); }
    Ok(n)
}
fn mib_to_bytes(raw: String, flag: &str) -> Result<u64, String> {
    let n: u64 = raw.parse().map_err(|_| format!("{flag} requires a positive integer"))?;
    n.checked_mul(1024 * 1024).ok_or_else(|| format!("{flag} is too large"))
}
fn parse() -> Result<Command,String> {
    let mut args: Vec<_> = env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("crust") { args.remove(0); }
    if args.is_empty() || args.iter().any(|a| a == "--help" || a == "-h") { return Ok(Command::Help); }
    let command = args[0].as_str();
    match command {
        "momo" => {
            let home = env::var_os("HOME").map(PathBuf::from).unwrap_or_else(env::temp_dir);
            let (mut root, mut min_body, mut apply, mut top, mut json) = (PathBuf::from("."), 20usize, false, 15usize, false);
            let mut manifest = None;
            let mut backup = home.join(".cache/crust/momo-backup");
            let mut i = 1;
            while i < args.len() {
                match args[i].as_str() {
                    "--root" => root = PathBuf::from(next_arg(&args, &mut i, "--root")?),
                    "--manifest" => manifest = Some(PathBuf::from(next_arg(&args, &mut i, "--manifest")?)),
                    "--min-body" => min_body = bounded_u(next_arg(&args, &mut i, "--min-body")?, "--min-body", 100_000)?,
                    "--top" => top = bounded_u(next_arg(&args, &mut i, "--top")?, "--top", 1000)?,
                    "--backup" => backup = PathBuf::from(next_arg(&args, &mut i, "--backup")?),
                    "--apply" => apply = true,
                    "--json" => json = true,
                    other => return Err(format!("Unknown momo option: {other}")),
                }
                i += 1;
            }
            Ok(Command::Momo { root, manifest, min_body, apply, backup, top, json })
        }
        "gate-bins" => {
            let home = env::var_os("HOME").map(PathBuf::from).unwrap_or_else(env::temp_dir);
            let (mut manifest, mut krate, mut feature, mut apply, mut json) = (PathBuf::from("Cargo.toml"), None, "tools".to_string(), false, false);
            let mut backup = home.join(".cache/crust/gate-backup");
            let mut i = 1;
            while i < args.len() {
                match args[i].as_str() {
                    "--manifest" => manifest = PathBuf::from(next_arg(&args, &mut i, "--manifest")?),
                    "--crate" => krate = Some(next_arg(&args, &mut i, "--crate")?),
                    "--feature" => feature = next_arg(&args, &mut i, "--feature")?,
                    "--backup" => backup = PathBuf::from(next_arg(&args, &mut i, "--backup")?),
                    "--apply" => apply = true,
                    "--json" => json = true,
                    other => return Err(format!("Unknown gate-bins option: {other}")),
                }
                i += 1;
            }
            if !feature.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') || feature.is_empty() {
                return Err("--feature is a cargo feature name (letters, digits, - and _)".into());
            }
            Ok(Command::GateBins { manifest, krate, feature, apply, backup, json })
        }
        "merge-tests" => {
            let home = env::var_os("HOME").map(PathBuf::from).unwrap_or_else(env::temp_dir);
            let (mut manifest, mut krate, mut apply, mut json) = (PathBuf::from("Cargo.toml"), None, false, false);
            let mut backup = home.join(".cache/crust/merge-backup");
            let mut i = 1;
            while i < args.len() {
                match args[i].as_str() {
                    "--manifest" => manifest = PathBuf::from(next_arg(&args, &mut i, "--manifest")?),
                    "--crate" => krate = Some(next_arg(&args, &mut i, "--crate")?),
                    "--backup" => backup = PathBuf::from(next_arg(&args, &mut i, "--backup")?),
                    "--apply" => apply = true,
                    "--json" => json = true,
                    other => return Err(format!("Unknown merge-tests option: {other}")),
                }
                i += 1;
            }
            Ok(Command::MergeTests { manifest, krate, apply, backup, json })
        }
        "speed" => {
            let (mut root, mut top, mut json) = (PathBuf::from("."), 15usize, false);
            let mut i = 1;
            while i < args.len() {
                match args[i].as_str() {
                    "--root" => root = PathBuf::from(next_arg(&args, &mut i, "--root")?),
                    "--top" => top = bounded_u(next_arg(&args, &mut i, "--top")?, "--top", 500)?,
                    "--json" => json = true,
                    other => return Err(format!("Unknown speed option: {other}")),
                }
                i += 1;
            }
            Ok(Command::Speed { root, top, json })
        }
        "time" => {
            let (mut runs, mut json) = (3usize, false);
            let mut i = 1;
            while i < args.len() && args[i] != "--" {
                match args[i].as_str() {
                    "--runs" => runs = bounded_u(next_arg(&args, &mut i, "--runs")?, "--runs", 100)?,
                    "--json" => json = true,
                    other => return Err(format!("Unknown time option: {other} (the command goes after --)")),
                }
                i += 1;
            }
            let argv: Vec<String> = args.iter().skip(i + 1).cloned().collect();
            Ok(Command::Time { runs, argv, json })
        }
        "test-drift" => {
            let home = env::var_os("HOME").map(PathBuf::from).unwrap_or_else(env::temp_dir);
            let (mut messages, mut root, mut apply, mut json) = (None, PathBuf::from("."), false, false);
            let mut backup = home.join(".cache/crust/drift-backup");
            let mut i = 1;
            while i < args.len() {
                match args[i].as_str() {
                    "--messages" => messages = Some(PathBuf::from(next_arg(&args, &mut i, "--messages")?)),
                    "--root" => root = PathBuf::from(next_arg(&args, &mut i, "--root")?),
                    "--backup" => backup = PathBuf::from(next_arg(&args, &mut i, "--backup")?),
                    "--apply" => apply = true,
                    "--json" => json = true,
                    other => return Err(format!("Unknown test-drift option: {other}")),
                }
                i += 1;
            }
            let messages = messages.ok_or("test-drift needs --messages FILE (cargo check --tests --message-format=json)")?;
            Ok(Command::TestDrift { messages, root, apply, backup, json })
        }
        "rdr" => {
            let (mut manifest, mut commits, mut top, mut json) = (PathBuf::from("Cargo.toml"), 200usize, 15usize, false);
            let mut i = 1;
            while i < args.len() {
                match args[i].as_str() {
                    "--manifest" => manifest = PathBuf::from(next_arg(&args, &mut i, "--manifest")?),
                    "--commits" => commits = bounded_u(next_arg(&args, &mut i, "--commits")?, "--commits", 5000)?,
                    "--top" => top = bounded_u(next_arg(&args, &mut i, "--top")?, "--top", 500)?,
                    "--json" => json = true,
                    other => return Err(format!("Unknown rdr option: {other}")),
                }
                i += 1;
            }
            Ok(Command::Rdr { manifest, commits, top, json })
        }
        "partition" => {
            let (mut manifest, mut krate, mut top, mut json) = (PathBuf::from("Cargo.toml"), None, 15usize, false);
            let mut i = 1;
            while i < args.len() {
                match args[i].as_str() {
                    "--manifest" => manifest = PathBuf::from(next_arg(&args, &mut i, "--manifest")?),
                    "--crate" => krate = Some(next_arg(&args, &mut i, "--crate")?),
                    "--top" => top = bounded_u(next_arg(&args, &mut i, "--top")?, "--top", 500)?,
                    "--json" => json = true,
                    other => return Err(format!("Unknown partition option: {other}")),
                }
                i += 1;
            }
            Ok(Command::Partition { manifest, krate, top, json })
        }
        "weak-spots" => {
            let (mut manifest, mut top, mut sources, mut json) = (PathBuf::from("Cargo.toml"), 15usize, true, false);
            let mut patch = None;
            let mut remove_unused = false;
            let mut i = 1;
            while i < args.len() {
                match args[i].as_str() {
                    "--manifest" => manifest = PathBuf::from(next_arg(&args, &mut i, "--manifest")?),
                    "--top" => top = bounded_u(next_arg(&args, &mut i, "--top")?, "--top", 500)?,
                    "--no-sources" => sources = false,
                    "--patch" => patch = Some(PathBuf::from(next_arg(&args, &mut i, "--patch")?)),
                    "--remove-unused" => remove_unused = true,
                    "--json" => json = true,
                    other => return Err(format!("Unknown weak-spots option: {other}")),
                }
                i += 1;
            }
            Ok(Command::WeakSpots { manifest, top, sources, patch, remove_unused, json })
        }
        "ram-watch" => {
            let mut cfg = ram::WatchConfig { profile: ram::default_profile(), interval: std::time::Duration::from_millis(250),
                until_pid: None, seconds: None, json: false };
            let mut i = 1;
            while i < args.len() {
                match args[i].as_str() {
                    "--profile" => cfg.profile = PathBuf::from(next_arg(&args, &mut i, "--profile")?),
                    "--until-pid" => cfg.until_pid = Some(bounded_u(next_arg(&args, &mut i, "--until-pid")?, "--until-pid", u32::MAX as usize)? as u32),
                    "--seconds" => cfg.seconds = Some(bounded_u(next_arg(&args, &mut i, "--seconds")?, "--seconds", 86_400)? as u64),
                    "--interval-ms" => cfg.interval = std::time::Duration::from_millis(bounded_u(next_arg(&args, &mut i, "--interval-ms")?, "--interval-ms", 10_000)?.max(50) as u64),
                    "--json" => cfg.json = true,
                    other => return Err(format!("Unknown ram-watch option: {other}")),
                }
                i += 1;
            }
            Ok(Command::RamWatch(cfg))
        }
        "ram-plan" => {
            let (mut profile, mut profile_name, mut jobs, mut top, mut json) = (ram::default_profile(), "release".to_string(), None, 12usize, false);
            let mut i = 1;
            while i < args.len() {
                match args[i].as_str() {
                    "--profile" => profile = PathBuf::from(next_arg(&args, &mut i, "--profile")?),
                    "--profile-name" => profile_name = next_arg(&args, &mut i, "--profile-name")?,
                    "--jobs" => jobs = Some(bounded_u(next_arg(&args, &mut i, "--jobs")?, "--jobs", 1024)?),
                    "--top" => top = bounded_u(next_arg(&args, &mut i, "--top")?, "--top", 500)?,
                    "--json" => json = true,
                    other => return Err(format!("Unknown ram-plan option: {other}")),
                }
                i += 1;
            }
            Ok(Command::RamPlan { profile, profile_name, jobs, top, json })
        }
        "runs-usage" => {
            let (mut path, mut keep_hours, mut top, mut json) = (PathBuf::from("runs/testing/runs"), 24u64, 10usize, false);
            let mut i = 1;
            while i < args.len() {
                match args[i].as_str() {
                    "--path" => path = PathBuf::from(next_arg(&args, &mut i, "--path")?),
                    "--keep-hours" => keep_hours = bounded_u(next_arg(&args, &mut i, "--keep-hours")?, "--keep-hours", 24 * 365)? as u64,
                    "--top" => top = bounded_u(next_arg(&args, &mut i, "--top")?, "--top", 500)?,
                    "--json" => json = true,
                    other => return Err(format!("Unknown runs-usage option: {other}")),
                }
                i += 1;
            }
            Ok(Command::RunsUsage { path, keep_hours, top, json })
        }
        "target-usage" | "advise" | "build" | "problems" => {
            let action = command.to_string();
            let (mut manifest, mut target, mut html, mut map, mut stats, mut json) =
                (PathBuf::from("Cargo.toml"), None, None, None, None, false);
            let (mut receipts, mut plan) = (None, None);
            let mut rest = Vec::new();
            let mut i = 1;
            while i < args.len() {
                match args[i].as_str() {
                    "--" if action == "build" => { rest.extend(args[i + 1..].iter().cloned()); break; }
                    "--manifest" => manifest = PathBuf::from(next_arg(&args, &mut i, "--manifest")?),
                    "--target" => target = Some(PathBuf::from(next_arg(&args, &mut i, "--target")?)),
                    "--html" => html = Some(PathBuf::from(next_arg(&args, &mut i, "--html")?)),
                    "--map" => map = Some(PathBuf::from(next_arg(&args, &mut i, "--map")?)),
                    "--stats" => stats = Some(PathBuf::from(next_arg(&args, &mut i, "--stats")?)),
                    "--receipts" => receipts = Some(PathBuf::from(next_arg(&args, &mut i, "--receipts")?)),
                    "--apply-plan" if action == "advise" => plan = Some(PathBuf::from(next_arg(&args, &mut i, "--apply-plan")?)),
                    "--json" => json = true,
                    other => return Err(format!("Unknown {action} option: {other}")),
                }
                i += 1;
            }
            Ok(Command::Layer { action, manifest, target, html, map, stats, receipts, plan, rest, json })
        }
        "report-diff" => {
            let (mut paths, mut json) = (Vec::new(), false);
            for a in &args[1..] {
                if a == "--json" { json = true } else if a.starts_with("--") { return Err(format!("Unknown report-diff option: {a}")) } else { paths.push(PathBuf::from(a)) }
            }
            if paths.len() != 2 { return Err("report-diff needs two build reports: BEFORE.json AFTER.json".into()); }
            Ok(Command::ReportDiff { after: paths.pop().unwrap_or_default(), before: paths.pop().unwrap_or_default(), json })
        }
        "test-imports" => {
            let mut files = Vec::new(); let mut json = false; let mut i = 1;
            while i < args.len() {
                match args[i].as_str() {
                    "--files-from" => {
                        let list = PathBuf::from(next_arg(&args, &mut i, "--files-from")?);
                        let text = String::from_utf8_lossy(&engine::read_capped(&list)?).into_owned();
                        files.extend(text.lines().map(str::trim).filter(|l| !l.is_empty()).map(PathBuf::from));
                    }
                    "--json" => json = true,
                    other if !other.starts_with("--") => files.push(PathBuf::from(other)),
                    other => return Err(format!("Unknown test-imports option: {other}")),
                }
                i += 1;
            }
            if files.is_empty() { return Err("test-imports takes FILE.rs ... or --files-from LIST".into()); }
            Ok(Command::TestImports { files, json })
        }
        "setup" => {
            let mut manifest = PathBuf::from("Cargo.toml"); let mut json = false; let mut i = 1;
            while i < args.len() {
                match args[i].as_str() {
                    "--manifest" => manifest = PathBuf::from(next_arg(&args, &mut i, "--manifest")?),
                    "--json" => json = true,
                    other => return Err(format!("Unknown setup option: {other}")),
                }
                i += 1;
            }
            Ok(Command::Setup { manifest, json })
        }
        "cache-stats" => {
            let mut stats = None; let mut tool = String::from("sccache"); let mut json = false; let mut i = 1;
            while i < args.len() {
                match args[i].as_str() {
                    "--stats" => stats = Some(PathBuf::from(next_arg(&args, &mut i, "--stats")?)),
                    "--tool" => tool = next_arg(&args, &mut i, "--tool")?,
                    "--json" => json = true,
                    other => return Err(format!("Unknown cache-stats option: {other}")),
                }
                i += 1;
            }
            Ok(Command::CacheStats { stats, tool, json })
        }
        "timings" => {
            let mut html = None; let mut top = 15; let mut json = false; let mut i = 1;
            while i < args.len() {
                match args[i].as_str() {
                    "--html" => html = Some(PathBuf::from(next_arg(&args, &mut i, "--html")?)),
                    "--top" => top = bounded_u(next_arg(&args, &mut i, "--top")?, "--top", 500)?,
                    "--json" => json = true,
                    other => return Err(format!("Unknown timings option: {other}")),
                }
                i += 1;
            }
            Ok(Command::Timings { html: html.unwrap_or_else(|| PathBuf::from("target/cargo-timings/cargo-timing.html")), top, json })
        }
        "codegen-plan" => {
            let mut html = PathBuf::from("target/cargo-timings/cargo-timing.html");
            let mut manifest = PathBuf::from("Cargo.toml"); let mut profile = "release".to_string();
            let mut min = 60.0; let mut json = false; let mut i = 1;
            while i < args.len() {
                match args[i].as_str() {
                    "--html" => html = PathBuf::from(next_arg(&args, &mut i, "--html")?),
                    "--manifest" => manifest = PathBuf::from(next_arg(&args, &mut i, "--manifest")?),
                    "--profile" => profile = next_arg(&args, &mut i, "--profile")?,
                    "--min-seconds" => min = bounded_u(next_arg(&args, &mut i, "--min-seconds")?, "--min-seconds", 100_000)? as f64,
                    "--json" => json = true,
                    other => return Err(format!("Unknown codegen-plan option: {other}")),
                }
                i += 1;
            }
            Ok(Command::CodegenPlan { html, manifest, profile, min, json })
        }
        "backtest" => {
            let mut dir = PathBuf::from("target/cargo-timings"); let mut window = engine::TIMINGS_PER_CRATE; let mut last = 14;
            let mut json = false; let mut i = 1;
            while i < args.len() {
                match args[i].as_str() {
                    "--dir" => dir = PathBuf::from(next_arg(&args, &mut i, "--dir")?),
                    "--window" => window = bounded_u(next_arg(&args, &mut i, "--window")?, "--window", 50)?,
                    "--last" => last = bounded_u(next_arg(&args, &mut i, "--last")?, "--last", 500)?,
                    "--json" => json = true,
                    other => return Err(format!("Unknown backtest option: {other}")),
                }
                i += 1;
            }
            Ok(Command::Backtest { dir, window, last, json })
        }
        "ecosystem" => {
            let mut q = ecosystem::Query { topic: None, mit_only: false, top: 25, search: None };
            let mut json = false;
            let mut i = 1;
            while i < args.len() {
                match args[i].as_str() {
                    "--topic" => q.topic = Some(next_arg(&args, &mut i, "--topic")?),
                    "--search" => q.search = Some(next_arg(&args, &mut i, "--search")?),
                    "--top" => q.top = bounded_u(next_arg(&args, &mut i, "--top")?, "--top", 500)?,
                    "--mit-only" => q.mit_only = true,
                    "--json" => json = true,
                    other => return Err(format!("Unknown ecosystem option: {other}")),
                }
                i += 1;
            }
            Ok(Command::Ecosystem(q, json))
        }
        "peers" => {
            let mut manifest = PathBuf::from("Cargo.toml");
            let mut json = false;
            let mut i = 1;
            while i < args.len() {
                match args[i].as_str() {
                    "--manifest" => manifest = PathBuf::from(next_arg(&args, &mut i, "--manifest")?),
                    "--json" => json = true,
                    other => return Err(format!("Unknown peers option: {other}")),
                }
                i += 1;
            }
            Ok(Command::Peers { manifest, json })
        }
        "shape" => {
            let mut manifest = PathBuf::from("Cargo.toml");
            let mut metadata = None;
            let mut adds = Vec::new();
            let mut cuts = Vec::new();
            let mut json = false;
            let mut i = 1;
            while i < args.len() {
                match args[i].as_str() {
                    "--manifest" => manifest = PathBuf::from(next_arg(&args, &mut i, "--manifest")?),
                    "--metadata" => metadata = Some(PathBuf::from(next_arg(&args, &mut i, "--metadata")?)),
                    "--add" => {
                        let raw = next_arg(&args, &mut i, "--add")?;
                        let (a, b) = raw.split_once('=').ok_or("--add takes DEPENDENT=DEPENDENCY")?;
                        adds.push((a.trim().to_string(), b.trim().to_string()));
                    }
                    "--cut" => {
                        let raw = next_arg(&args, &mut i, "--cut")?;
                        let (a, b) = raw.split_once('=').ok_or("--cut takes DEPENDENT=DEPENDENCY")?;
                        cuts.push((a.trim().to_string(), b.trim().to_string()));
                    }
                    "--json" => json = true,
                    other => return Err(format!("Unknown shape option: {other}")),
                }
                i += 1;
            }
            Ok(Command::Shape { metadata, manifest, adds, cuts, json })
        }
        "bloat" => {
            let mut binary: Option<PathBuf> = None;
            let mut against: Option<PathBuf> = None;
            let mut top = 20;
            let mut json = false;
            let mut i = 1;
            while i < args.len() {
                match args[i].as_str() {
                    "--top" => top = bounded_u(next_arg(&args, &mut i, "--top")?, "--top", 500)?,
                    "--against" => against = Some(PathBuf::from(next_arg(&args, &mut i, "--against")?)),
                    "--json" => json = true,
                    other if other.starts_with("--") => return Err(format!("Unknown bloat option: {other}")),
                    other => binary = Some(PathBuf::from(other)),
                }
                i += 1;
            }
            Ok(Command::Bloat { binary: binary.ok_or("bloat needs a BINARY")?, against, top, json })
        }
        "engine-map" | "predict" | "why" => {
            let mut a = EngineArgs { metadata: None, manifest: PathBuf::from("Cargo.toml"),
                package: String::from("macrocrawler-testing"), json: false, top: 15, sections: Vec::new(),
                changed: Vec::new(), changed_from: None, log: None, graph: command != "why",
                tree: None, plain_tree: None, section_trees: Vec::new(), timings: Vec::new(), cold: false };
            let mut i = 1;
            while i < args.len() {
                match args[i].as_str() {
                    "--metadata" => { a.metadata = Some(PathBuf::from(next_arg(&args, &mut i, "--metadata")?)); a.graph = true; }
                    "--manifest" => { a.manifest = PathBuf::from(next_arg(&args, &mut i, "--manifest")?); a.graph = true; }
                    "--package" => a.package = next_arg(&args, &mut i, "--package")?,
                    "--top" => a.top = bounded_u(next_arg(&args, &mut i, "--top")?, "--top", 500)?,
                    "--sections" => a.sections = next_arg(&args, &mut i, "--sections")?.split(',')
                        .map(str::trim).filter(|s| !s.is_empty()).map(String::from).collect(),
                    "--changed" => {
                        // Every following argument up to the next flag is a changed file.
                        while args.get(i + 1).is_some_and(|n| !n.starts_with("--")) {
                            i += 1;
                            a.changed.push(PathBuf::from(&args[i]));
                        }
                    }
                    "--changed-from" => a.changed_from = Some(PathBuf::from(next_arg(&args, &mut i, "--changed-from")?)),
                    "--log" => a.log = Some(PathBuf::from(next_arg(&args, &mut i, "--log")?)),
                    // repeatable: each crate's seconds become the median over the reports that built it
                    "--timings" => a.timings.push(PathBuf::from(next_arg(&args, &mut i, "--timings")?)),
                    "--cold" => a.cold = true,
                    "--tree" => a.tree = Some(PathBuf::from(next_arg(&args, &mut i, "--tree")?)),
                    "--plain-tree" => a.plain_tree = Some(PathBuf::from(next_arg(&args, &mut i, "--plain-tree")?)),
                    "--section-tree" => {
                        let raw = next_arg(&args, &mut i, "--section-tree")?;
                        let (name, file) = raw.split_once('=').ok_or("--section-tree takes NAME=FILE")?;
                        a.section_trees.push((name.trim_start_matches("section-").to_string(), PathBuf::from(file)));
                    }
                    "--json" => a.json = true,
                    other => return Err(format!("Unknown {command} option: {other}")),
                }
                i += 1;
            }
            match command {
                "engine-map" => Ok(Command::EngineMap(a)),
                "predict" => {
                    if a.changed.is_empty() && a.changed_from.is_none() {
                        return Err("predict requires --changed FILE... or --changed-from LIST.txt".into());
                    }
                    Ok(Command::Predict(a))
                }
                _ => {
                    if a.log.is_none() { return Err("why requires --log BUILD.log".into()); }
                    Ok(Command::Why(a))
                }
            }
        }
        "rustdoc-diff" => {
            let mut before=None; let mut after=None; let mut json=false; let mut i=1;
            while i<args.len() {
                match args[i].as_str() {
                    "--before" => before=Some(PathBuf::from(next_arg(&args,&mut i,"--before")?)),
                    "--after" => after=Some(PathBuf::from(next_arg(&args,&mut i,"--after")?)),
                    "--json" => json=true,
                    other => return Err(format!("Unknown rustdoc-diff option: {other}")),
                }
                i+=1;
            }
            Ok(Command::RustdocDiff{before:before.ok_or("rustdoc-diff requires --before")?,
                after:after.ok_or("rustdoc-diff requires --after")?,json})
        }
        "api-probe" => {
            let mut output=None; let mut scenario=trial::Scenario::PrivateEquivalent;
            let mut json=false; let mut i=1;
            while i<args.len() {
                match args[i].as_str() {
                    "--output" => output=Some(PathBuf::from(next_arg(&args,&mut i,"--output")?)),
                    "--scenario" => {
                        let raw=next_arg(&args,&mut i,"--scenario")?;
                        scenario=trial::Scenario::parse(&raw).ok_or_else(|| format!("Unknown api-probe scenario: {raw}"))?;
                    }
                    "--json" => json=true,
                    other => return Err(format!("Unknown api-probe option: {other}")),
                }
                i+=1;
            }
            Ok(Command::ApiProbe{output:output.ok_or("api-probe requires --output NEW_DIR")?,scenario,json})
        }
        "interface" => {
            let mut before = None;
            let mut after = None;
            let mut json = false;
            let mut i = 1;
            while i < args.len() {
                match args[i].as_str() {
                    "--before" => before = Some(PathBuf::from(next_arg(&args, &mut i, "--before")?)),
                    "--after" => after = Some(PathBuf::from(next_arg(&args, &mut i, "--after")?)),
                    "--json" => json = true,
                    other => return Err(format!("Unknown interface option: {other}")),
                }
                i += 1;
            }
            Ok(Command::Interface {
                before: before.ok_or("interface requires --before")?,
                after: after.ok_or("interface requires --after")?, json,
            })
        }
        "rebuild-log" => {
            let mut log = None;
            let mut json = false;
            let mut i = 1;
            while i < args.len() {
                match args[i].as_str() {
                    "--log" => log = Some(PathBuf::from(next_arg(&args, &mut i, "--log")?)),
                    "--json" => json = true,
                    other => return Err(format!("Unknown rebuild-log option: {other}")),
                }
                i += 1;
            }
            Ok(Command::RebuildLog { log: log.ok_or("rebuild-log requires --log")?, json })
        }
        "fingerprints" => {
            let mut root = env::var_os("CARGO_BUILD_BUILD_DIR")
                .or_else(|| env::var_os("CARGO_TARGET_DIR"))
                .map(PathBuf::from).unwrap_or_else(|| PathBuf::from("target"));
            let mut json = false;
            let mut i = 1;
            while i < args.len() {
                match args[i].as_str() {
                    "--path" => root = PathBuf::from(next_arg(&args, &mut i, "--path")?),
                    "--json" => json = true,
                    other => return Err(format!("Unknown fingerprints option: {other}")),
                }
                i += 1;
            }
            Ok(Command::Fingerprints {root, json})
        }
        "scan" => {
            let root = env::var_os("CARGO_BUILD_BUILD_DIR")
                .or_else(|| env::var_os("CARGO_TARGET_DIR"))
                .map(PathBuf::from).unwrap_or_else(|| PathBuf::from("target"));
            let mut cfg = ScanConfig { root, json: false, budget_gib: None, snapshot: None,
                options: ScanOptions::default() };
            let mut i = 1;
            while i < args.len() {
                match args[i].as_str() {
                    "--path" => cfg.root = PathBuf::from(next_arg(&args, &mut i, "--path")?),
                    "--budget-gib" => cfg.budget_gib = Some(finite_nonnegative(next_arg(&args, &mut i, "--budget-gib")?, "--budget-gib")?),
                    "--snapshot" => cfg.snapshot = Some(PathBuf::from(next_arg(&args, &mut i, "--snapshot")?)),
                    "--duplicates" => cfg.options.detect_duplicates = true,
                    "--compare-read-mib" => cfg.options.compare_read_limit = mib_to_bytes(next_arg(&args, &mut i, "--compare-read-mib")?, "--compare-read-mib")?,
                    "--min-duplicate-mib" => cfg.options.minimum_duplicate_bytes = mib_to_bytes(next_arg(&args, &mut i, "--min-duplicate-mib")?, "--min-duplicate-mib")?,
                    "--top" => cfg.options.top_n = bounded_u(next_arg(&args, &mut i, "--top")?, "--top", 50)?,
                    "--json" => cfg.json = true,
                    v => return Err(format!("Unknown scan option: {v}")),
                }
                i += 1;
            }
            cfg.options.collect_files = cfg.snapshot.is_some();
            Ok(Command::Scan(cfg))
        }
        "plan" => {
            let mut cfg = PlanConfig {
                root: env::var_os("CARGO_BUILD_BUILD_DIR")
                    .or_else(|| env::var_os("CARGO_TARGET_DIR"))
                    .map(PathBuf::from).unwrap_or_else(|| PathBuf::from("target")),
                budget_gib: 10.0, json: false,
            };
            let mut i = 1;
            while i < args.len() {
                match args[i].as_str() {
                    "--path" => cfg.root = PathBuf::from(next_arg(&args, &mut i, "--path")?),
                    "--budget-gib" => cfg.budget_gib = finite_nonnegative(next_arg(&args, &mut i, "--budget-gib")?, "--budget-gib")?,
                    "--json" => cfg.json = true,
                    v => return Err(format!("Unknown plan option: {v}")),
                }
                i += 1;
            }
            Ok(Command::Plan(cfg))
        }
        "experiment" => {
            let mut source = None;
            let mut levels = vec![1u8,3,7];
            let mut max_bytes = 128u64 * 1024 * 1024;
            let mut json = false;
            let mut i = 1;
            while i < args.len() {
                match args[i].as_str() {
                    "--file" => source = Some(PathBuf::from(next_arg(&args, &mut i, "--file")?)),
                    "--levels" => {
                        let raw = next_arg(&args, &mut i, "--levels")?;
                        let mut parsed = Vec::new();
                        for entry in raw.split(',') {
                            let v: u8 = entry.parse().map_err(|_| "--levels must be comma-separated numbers from 1 to 19")?;
                            if !(1..=19).contains(&v) || parsed.contains(&v) { return Err("--levels must contain distinct values 1..19".into()); }
                            parsed.push(v);
                        }
                        if parsed.is_empty() || parsed.len() > 19 { return Err("--levels requires 1..19 distinct values".into()); }
                        levels = parsed;
                    }
                    "--max-mib" => max_bytes = mib_to_bytes(next_arg(&args, &mut i, "--max-mib")?, "--max-mib")?,
                    "--json" => json = true,
                    v => return Err(format!("Unknown experiment option: {v}")),
                }
                i += 1;
            }
            Ok(Command::Experiment(ExperimentConfig { source: source.ok_or("experiment requires --file")?, levels, max_bytes, json }))
        }
        "benchmark" => {
            let mut manifest = PathBuf::from("Cargo.toml");
            let mut output = None;
            let mut runs = 2;
            let mut operation = String::from("build");
            let mut offline = false;
            let mut json = false;
            let mut i = 1;
            while i < args.len() {
                match args[i].as_str() {
                    "--manifest" => manifest = PathBuf::from(next_arg(&args, &mut i, "--manifest")?),
                    "--output" => output = Some(PathBuf::from(next_arg(&args, &mut i, "--output")?)),
                    "--runs" => runs = bounded_u(next_arg(&args, &mut i, "--runs")?, "--runs", 10)?,
                    "--operation" => operation = next_arg(&args, &mut i, "--operation")?,
                    "--offline" => offline = true,
                    "--json" => json = true,
                    v => return Err(format!("Unknown benchmark option: {v}")),
                }
                i += 1;
            }
            Ok(Command::Benchmark(BenchmarkConfig { manifest, output: output.ok_or("benchmark requires --output NEW_DIR")?, runs, operation, offline, json }))
        }
        "impact" => {
            let mut cfg = impact::Config { metadata: None, manifest: PathBuf::from("Cargo.toml"),
                package: String::new(), json: false, top: 20 };
            let mut i = 1;
            while i < args.len() {
                match args[i].as_str() {
                    "--metadata" => cfg.metadata = Some(PathBuf::from(next_arg(&args, &mut i, "--metadata")?)),
                    "--manifest" => cfg.manifest = PathBuf::from(next_arg(&args, &mut i, "--manifest")?),
                    "--package" => cfg.package = next_arg(&args, &mut i, "--package")?,
                    "--top" => cfg.top = bounded_u(next_arg(&args, &mut i, "--top")?, "--top", 500)?,
                    "--json" => cfg.json = true,
                    v => return Err(format!("Unknown impact option: {v}")),
                }
                i += 1;
            }
            if cfg.package.is_empty() { return Err("impact requires --package NAME or full ID".into()); }
            Ok(Command::Impact(cfg))
        }
        "trace" => {
            let mut cfg = trace::Config { manifest: PathBuf::from("Cargo.toml"),
                output: PathBuf::new(), runs: 2, operation: "build".into(), offline: false, json: false, reuse: false };
            let mut has_output = false;
            let mut i = 1;
            while i < args.len() {
                match args[i].as_str() {
                    "--manifest" => cfg.manifest = PathBuf::from(next_arg(&args, &mut i, "--manifest")?),
                    "--output" => { cfg.output = PathBuf::from(next_arg(&args, &mut i, "--output")?); has_output = true; },
                    "--runs" => cfg.runs = bounded_u(next_arg(&args, &mut i, "--runs")?, "--runs", 5)?,
                    "--operation" => cfg.operation = next_arg(&args, &mut i, "--operation")?,
                    "--offline" => cfg.offline = true,
                    "--reuse" => cfg.reuse = true,
                    "--json" => cfg.json = true,
                    v => return Err(format!("Unknown trace option: {v}")),
                }
                i += 1;
            }
            if !has_output { return Err("trace requires --output NEW_DIR".into()); }
            Ok(Command::Trace(cfg))
        }
        "trial" => {
            let mut output = None;
            let mut operation = String::from("check");
            let mut json = false;
            let mut i = 1;
            while i < args.len() {
                match args[i].as_str() {
                    "--output" => output = Some(PathBuf::from(next_arg(&args, &mut i, "--output")?)),
                    "--operation" => operation = next_arg(&args, &mut i, "--operation")?,
                    "--json" => json = true,
                    v => return Err(format!("Unknown trial option: {v}")),
                }
                i += 1;
            }
            Ok(Command::Trial(trial::Config {
                output: output.ok_or("trial requires --output NEW_DIR")?, operation, json,
            }))
        }
        "matrix" => {
            let mut output = None;
            let mut operation = String::from("check");
            let mut scenarios = trial::Scenario::ALL.to_vec();
            let mut json = false;
            let mut i = 1;
            while i < args.len() {
                match args[i].as_str() {
                    "--output" => output = Some(PathBuf::from(next_arg(&args, &mut i, "--output")?)),
                    "--operation" => operation = next_arg(&args, &mut i, "--operation")?,
                    "--scenarios" => scenarios = matrix::parse_scenarios(&next_arg(&args, &mut i, "--scenarios")?)?,
                    "--json" => json = true,
                    v => return Err(format!("Unknown matrix option: {v}")),
                }
                i += 1;
            }
            Ok(Command::Matrix(matrix::Config {
                output: output.ok_or("matrix requires --output NEW_DIR")?,
                operation, scenarios, json,
            }))
        }
        "diff" => {
            let mut before = None;
            let mut after = None;
            let mut json = false;
            let mut top = 15;
            let mut i = 1;
            while i < args.len() {
                match args[i].as_str() {
                    "--before" => before = Some(PathBuf::from(next_arg(&args, &mut i, "--before")?)),
                    "--after" => after = Some(PathBuf::from(next_arg(&args, &mut i, "--after")?)),
                    "--top" => top = bounded_u(next_arg(&args, &mut i, "--top")?, "--top", 50)?,
                    "--json" => json = true,
                    v => return Err(format!("Unknown diff option: {v}")),
                }
                i += 1;
            }
            Ok(Command::Diff(DiffConfig {
                before: before.ok_or("diff requires --before")?,
                after: after.ok_or("diff requires --after")?, json, top,
            }))
        }
        _ => Err(format!("Unknown command: {command}")),
    }
}

fn json_map(values: &BTreeMap<String,u64>) -> String {
    let entries: Vec<_> = values.iter().map(|(key,value)| format!("\"{}\":{}", json_escape(key), value)).collect();
    format!("{{{}}}", entries.join(","))
}
fn render_scan_json(r: &Report, budget: Option<f64>, exceeded: bool) {
    let largest: Vec<_> = r.largest.iter().map(|x| format!("{{\"path\":\"{}\",\"bytes\":{}}}", json_escape(&x.path),x.bytes)).collect();
    let groups: Vec<_> = r.duplicate_groups.iter().map(|x| {
        let paths: Vec<_> = x.files.iter().map(|p| format!("\"{}\"", json_escape(p))).collect();
        format!("{{\"bytes_per_file\":{},\"files\":[{}]}}", x.bytes_per_file, paths.join(","))
    }).collect();
    let allocated = r.allocated_bytes.map_or_else(|| "null".into(), |v| v.to_string());
    let budget_str = budget.map_or_else(|| "null".into(), |v| v.to_string());
    println!(
        "{{\"schema_version\":5,\"root\":\"{}\",\"logical_bytes\":{},\"allocated_bytes\":{},\"files\":{},\"directories\":{},\"symlinks_skipped\":{},\"unreadable_entries\":{},\"budget_gib\":{},\"budget_exceeded\":{},\"by_top_directory\":{},\"by_category\":{},\"by_extension\":{},\"largest_files\":[{}],\"duplicates_scanned\":{},\"duplicate_savings_bytes\":{},\"duplicate_compared_bytes\":{},\"duplicate_incomplete\":{},\"duplicate_groups\":[{}]}}",
        json_escape(&r.root), r.logical_bytes, allocated, r.file_count, r.directory_count,
        r.symlinks_skipped, r.unreadable_entries, budget_str, exceeded,
        json_map(&r.by_top), json_map(&r.by_type), json_map(&r.by_extension),
        largest.join(","), r.duplicates_scanned, r.duplicate_savings_bytes,
        r.duplicate_compared_bytes, r.duplicate_incomplete, groups.join(",")
    );
}
fn top_categories(map: &BTreeMap<String,u64>, n: usize) {
    let mut categories: Vec<_> = map.iter().collect();
    categories.sort_unstable_by(|a,b| b.1.cmp(a.1));
    for (name, bytes) in categories.into_iter().take(n) {
        println!("  {:>10}   {}", format_size(*bytes), name);
    }
}
fn render_scan_text(r: &Report, budget: Option<f64>, exceeded: bool) {
    println!("CRust 11.0 — Cargo Storage Observatory\nRoot: {}", r.root);
    println!("Logical size: {} | {} files | {} directories", format_size(r.logical_bytes), r.file_count, r.directory_count);
    if let Some(bytes) = r.allocated_bytes { println!("Allocated blocks (Unix estimate): {}", format_size(bytes)); }
    if let Some(gib) = budget { println!("Budget: {:.2} GiB — {}", gib, if exceeded {"EXCEEDED"} else {"within limit"}); }
    println!("\nBy build-artifact category (heuristic):");
    top_categories(&r.by_type, 12);
    println!("\nBy top-level directory:");
    top_categories(&r.by_top, 12);
    println!("\nLargest files:");
    for file in &r.largest { println!("  {:>10}   {}", format_size(file.bytes), file.path); }
    if r.duplicates_scanned {
        println!("\nVerified duplicate-content potential: {}", format_size(r.duplicate_savings_bytes));
        println!("Comparison I/O budget charged: {}", format_size(r.duplicate_compared_bytes));
        for group in r.duplicate_groups.iter().take(6) {
            println!("  {} x {} bytes: {}", group.files.len(), group.bytes_per_file, group.files.join(" | "));
        }
        if r.duplicate_incomplete { println!("Warning: duplicate scan incomplete; raise --compare-read-mib for more coverage."); }
        println!("This is potential logical duplication, NOT guaranteed safe reclaimable disk space.");
    }
    if r.symlinks_skipped > 0 { println!("Skipped symbolic links: {}", r.symlinks_skipped); }
    if r.unreadable_entries > 0 { println!("Warning: {} unreadable entries; accounting may be incomplete.", r.unreadable_entries); }
    println!("Read-only: no Cargo files were changed.");
}

fn render_diff_text(d: &snapshot::Difference) {
    println!("CRust 11.0 — Build growth comparison");
    println!("Before: {} | After: {}", format_size(d.before_bytes), format_size(d.after_bytes));
    let delta = d.after_bytes as i128 - d.before_bytes as i128;
    println!("Net change: {:+} bytes ({:+.2} MiB)", delta, delta as f64 / (1024.0*1024.0));
    println!("Added: {} | Removed: {} | Modified: {} | Unchanged: {}", d.added,d.removed,d.modified,d.unchanged);
    if d.before_root != d.after_root { println!("Note: different source roots; paths are compared relative to each root."); }
    println!("Largest individual size changes:");
    for c in &d.largest_changes {
        let delta = c.after.unwrap_or(0) as i128 - c.before.unwrap_or(0) as i128;
        println!("  {:+12} bytes  {}", delta, c.path);
    }
    println!("Snapshot comparisons use file sizes; equal size does not prove equal contents.");
}
fn render_diff_json(d: &snapshot::Difference) {
    let changes: Vec<_> = d.largest_changes.iter().map(|c| {
        let before = c.before.map_or_else(|| "null".into(), |v| v.to_string());
        let after = c.after.map_or_else(|| "null".into(), |v| v.to_string());
        format!("{{\"path\":\"{}\",\"before_bytes\":{},\"after_bytes\":{}}}", json_escape(&c.path),before,after)
    }).collect();
    let delta = d.after_bytes as i128 - d.before_bytes as i128;
    println!("{{\"schema_version\":5,\"before_root\":\"{}\",\"after_root\":\"{}\",\"before_bytes\":{},\"after_bytes\":{},\"delta_bytes\":{},\"added\":{},\"removed\":{},\"modified\":{},\"unchanged\":{},\"largest_changes\":[{}]}}",
        json_escape(&d.before_root), json_escape(&d.after_root), d.before_bytes, d.after_bytes, delta,
        d.added,d.removed,d.modified,d.unchanged,changes.join(","));
}

/// One build's crate set: a saved `cargo tree` output, or `cargo tree -p PACKAGE --features …` now.
fn engine_build(graph: &engine::Graph, a: &EngineArgs, name: &str, saved: Option<&std::path::Path>,
                features: &[String]) -> Result<engine::Build, String> {
    let tree = engine::load_tree(saved, &a.manifest, &a.package, features)?;
    let crates = engine::tree_set(graph, &tree);
    if crates.is_empty() { return Err(format!("the {name} build lists no known crates (wrong --package or tree?)")); }
    Ok(engine::Build { name: name.to_string(), crates })
}

/// Every section's build: from `--section-tree NAME=FILE` when given, else one `cargo tree` per section.
fn section_builds(graph: &engine::Graph, a: &EngineArgs, names: &[String]) -> Result<Vec<engine::Build>, String> {
    if !a.section_trees.is_empty() {
        return a.section_trees.iter().map(|(n, f)| engine_build(graph, a, n, Some(f), &[])).collect();
    }
    names.iter().map(|n| engine_build(graph, a, n.trim_start_matches("section-"), None, std::slice::from_ref(n))).collect()
}

fn render_engine_map(report: &serde_json::Value) {
    println!("CRust 12.0 — Engine map (read-only)");
    println!("Workspace: {} crates of {} packages | plain build (no sections): {} crates",
        report["workspace_members"], report["packages"], report["plain_build"]);
    if let Some(sections) = report["sections"].as_object() {
        for (name, s) in sections {
            println!("  section {:<22} {:>4} crates (+{} on top of the plain build)", name, s["crates"], s["added_to_plain"]);
        }
    }
    println!("Hub crates (an edit here rebuilds the most workspace crates):");
    for hub in report["hub_crates"].as_array().into_iter().flatten() {
        let sections: Vec<&str> = hub["sections"].as_array().into_iter().flatten().filter_map(|v| v.as_str()).collect();
        println!("  {:<44} {:>4} dependents  [{}]", hub["crate"].as_str().unwrap_or("?"), hub["workspace_dependents"], sections.join(", "));
    }
    let dups: Vec<String> = report["duplicate_versions"].as_array().into_iter().flatten()
        .map(|d| format!("{} ({})", d["crate"].as_str().unwrap_or("?"),
            d["versions"].as_array().into_iter().flatten().filter_map(|v| v.as_str()).collect::<Vec<_>>().join(", ")))
        .collect();
    if !dups.is_empty() {
        println!("Crates in more than one version (each compiles and links again): {}", dups.join("; "));
    }
    println!("CAUTION: closures are upper bounds; Cargo/rustc decide what really rebuilds.");
}

fn run() -> Result<i32, String> {
    match parse()? {
        Command::Momo { root, manifest, min_body, apply, backup, top, json } => {
            let members: Option<Vec<PathBuf>> = match &manifest {
                Some(m) => Some(weak_spots::metadata(m)?["packages"].as_array().into_iter().flatten()
                    .filter_map(|p| p["manifest_path"].as_str().and_then(|s| std::path::Path::new(s).parent().map(|d| d.to_path_buf())))
                    .collect()),
                None => None,
            };
            let v = momo::run(&root, min_body, apply, &backup, top, members.as_deref())?;
            if json { println!("{v}"); } else { momo::render(&v); }
            Ok(0)
        }
        Command::GateBins { manifest, krate, feature, apply, backup, json } => {
            let v = bin_gate::run(&weak_spots::metadata(&manifest)?, krate.as_deref(), &feature, apply, &backup, 3)?;
            if json { println!("{v}"); } else { bin_gate::render(&v); }
            Ok(0)
        }
        Command::MergeTests { manifest, krate, apply, backup, json } => {
            let v = test_merge::run(&weak_spots::metadata(&manifest)?, krate.as_deref(), apply, &backup)?;
            if json { println!("{v}"); } else { test_merge::render(&v); }
            Ok(0)
        }
        Command::Speed { root, top, json } => {
            let v = speed::analyze(&root, top);
            if json { println!("{v}"); } else { speed::render(&v); }
            Ok(0)
        }
        Command::Time { runs, argv, json } => {
            let v = speed::time(&argv, runs)?;
            if json { println!("{v}"); } else {
                println!("CRust 12.7 — {}: median {} ms (fastest {}, slowest {}) over {} runs{}", v["command"].as_str().unwrap_or(""),
                    v["median_ms"], v["min_ms"], v["max_ms"], v["runs"], if v["all_ok"] == true { "" } else { " · a run failed" });
            }
            Ok(0)
        }
        Command::TestDrift { messages, root, apply, backup, json } => {
            let text = std::fs::read_to_string(&messages).map_err(|e| format!("{}: {e}", messages.display()))?;
            let v = test_drift::analyze(&text, &root, apply, &backup)?;
            if json { println!("{v}"); } else { test_drift::render(&v); }
            Ok(0)
        }
        Command::Rdr { manifest, commits, top, json } => {
            let v = rdr::analyze(&weak_spots::metadata(&manifest)?, commits, top)?;
            if json { println!("{v}"); } else { rdr::render(&v); }
            Ok(0)
        }
        Command::Partition { manifest, krate, top, json } => {
            let v = partition::analyze(&weak_spots::metadata(&manifest)?, krate.as_deref(), top)?;
            if json { println!("{v}"); } else { partition::render(&v); }
            Ok(0)
        }
        Command::WeakSpots { manifest, top, sources, patch, remove_unused, json } => {
            let v = weak_spots::analyze(&weak_spots::metadata(&manifest)?, sources, top);
            if json { println!("{v}"); } else { weak_spots::render(&v); }
            if let Some(out) = patch {
                let (diff, count) = weak_spots::patch(&v)?;
                std::fs::write(&out, &diff).map_err(|e| format!("{}: {e}", out.display()))?;
                eprintln!("patch: {count} high-confidence unused dependencies → {} (review, then `git apply`; nothing changed)", out.display());
            }
            if remove_unused {
                let home = env::var_os("HOME").map(PathBuf::from).unwrap_or_else(env::temp_dir);
                let backup = home.join(".cache/crust/unused-backup");
                let (files, entries) = weak_spots::remove_unused(&v, &backup)?;
                eprintln!("removed {entries} high-confidence unused dependencies from {files} manifests (originals in {}); \
                    then `cargo update --workspace --offline` and a `cargo check --all-targets` of those crates", backup.display());
            }
            Ok(0)
        }
        Command::RamWatch(cfg) => {
            let v = ram::watch(&cfg)?;
            if cfg.json { println!("{v}"); } else { ram::render_watch(&v); }
            Ok(0)
        }
        Command::RamPlan { profile, profile_name, jobs, top, json } => {
            let v = ram::plan(&profile, &profile_name, jobs, top)?;
            if json { println!("{v}"); } else { ram::render_plan(&v); }
            Ok(0)
        }
        Command::RunsUsage { path, keep_hours, top, json } => {
            let v = runs::analyze(&path, keep_hours, top)?;
            if json { println!("{v}"); } else { runs::render(&v); }
            Ok(0)
        }
        Command::Layer { action, manifest, target, html, map, stats, receipts, plan, rest, json } => {
            let dir = manifest.parent().filter(|p| !p.as_os_str().is_empty()).map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
            let target = target.unwrap_or_else(|| layer::target_of(&dir));
            match action.as_str() {
                "target-usage" => {
                    let u = layer::target_usage(&target)?;
                    if json { println!("{u}"); } else {
                        println!("CRust 12.0 — Target folder {} ({:.1} GiB on disk)", u["target"].as_str().unwrap_or("?"),
                            u["bytes"].as_u64().unwrap_or(0) as f64 / 1073741824.0);
                        for (p, v) in u["profiles"].as_object().into_iter().flatten() {
                            let parts: Vec<String> = v["parts"].as_object().into_iter().flatten()
                                .map(|(k, b)| format!("{k} {:.1}", b.as_u64().unwrap_or(0) as f64 / 1073741824.0)).collect();
                            println!("  {:<12} {:>6.1} GiB  ({} GiB)", p, v["bytes"].as_u64().unwrap_or(0) as f64 / 1073741824.0, parts.join(", "));
                        }
                    }
                    Ok(0)
                }
                "advise" => {
                    let setup = setup::gather(&manifest).ok().map(|i| setup::check(&i));
                    let cache = cache_stats::load(stats.as_deref(), "sccache").ok().map(|d| cache_stats::analyze(&d));
                    let usage = layer::target_usage(&target).ok();
                    let timings = html.as_deref().or(Some(&target.join("cargo-timings/cargo-timing.html")))
                        .and_then(|h| std::fs::read_to_string(h).ok())
                        .and_then(|t| timings::unit_data(&t).ok()).map(|u| timings::analyze(&u, 10));
                    let map = map.and_then(|m| engine::read_capped(&m).ok()).and_then(|b| serde_json::from_slice(&b).ok());
                    let v = layer::advise(setup.as_ref(), cache.as_ref(), usage.as_ref(), timings.as_ref(), map.as_ref());
                    if let Some(plan) = plan {
                        // a proposal file only: the manifest and .cargo/config.toml stay as they are
                        std::fs::write(&plan, layer::apply_plan(&v, &manifest)).map_err(|e| format!("{}: {e}", plan.display()))?;
                        eprintln!("proposal written: {} (nothing applied)", plan.display());
                    }
                    if json { println!("{v}"); } else { layer::render_advice(&v); }
                    Ok(0)
                }
                "problems" => {
                    let live = manifest.is_file().then(|| {
                        let usage = layer::target_usage(&target).ok();
                        let deps = ["release", "debug"].iter()
                            .map(|p| (p.to_string(), problems::deps_kinds(&target.join(p).join("deps")))).collect();
                        let reports = std::fs::read_dir(target.join("crust")).map(|d| d.flatten()
                            .filter(|e| e.file_name().to_string_lossy().ends_with(".json")).count()).unwrap_or(0);
                        problems::Evidence {
                            usage,
                            cache: cache_stats::load(stats.as_deref(), "sccache").ok().map(|d| cache_stats::analyze(&d)),
                            setup: setup::gather(&manifest).ok().map(|i| setup::check(&i)),
                            engine_map: map.as_ref().and_then(|m| engine::read_capped(m).ok()).and_then(|b| serde_json::from_slice(&b).ok()),
                            deps, build_reports: reports,
                            build_seconds: receipts.as_ref().and_then(|r| engine::read_capped(r).ok())
                                .map(|b| problems::receipt_seconds(&String::from_utf8_lossy(&b), "")).unwrap_or_default(),
                            timings: std::fs::read_to_string(target.join("cargo-timings/cargo-timing.html")).ok()
                                .and_then(|h| timings::unit_data(&h).ok()).map(|u| timings::analyze(&u, 5)),
                            weak_spots: weak_spots::metadata(&manifest).ok().map(|m| weak_spots::analyze(&m, true, 5)),
                        }
                    });
                    let v = problems::report(&problems::map()?, live.as_ref());
                    if json { println!("{v}"); } else { problems::render(&v); }
                    Ok(0)
                }
                _ => layer::build(&dir, &target, &rest, json),
            }
        }
        Command::TestImports { files, json } => test_imports::run(&files, json),
        Command::ReportDiff { before, after, json } => {
            let read = |p: &PathBuf| -> Result<serde_json::Value, String> {
                serde_json::from_slice(&engine::read_capped(p)?).map_err(|e| format!("{}: {e}", p.display()))
            };
            let d = layer::report_diff(&read(&before)?, &read(&after)?);
            if json { println!("{d}"); } else { layer::render_report_diff(&d); }
            Ok(0)
        }
        Command::Setup { manifest, json } => { setup::run(&manifest, json)?; Ok(0) }
        Command::CacheStats { stats, tool, json } => { cache_stats::run(stats.as_deref(), &tool, json)?; Ok(0) }
        Command::Timings { html, top, json } => { timings::run(&html, top, json)?; Ok(0) }
        Command::Backtest { dir, window, last, json } => { backtest::run(&dir, window, last, json)?; Ok(0) }
        Command::CodegenPlan { html, manifest, profile, min, json } => {
            timings::run_codegen_plan(&html, &manifest, &profile, min, json)?; Ok(0)
        }
        Command::Ecosystem(q, json) => {
            let report = ecosystem::query(&ecosystem::index()?, &q);
            if json { println!("{report}"); } else { ecosystem::render(&report); }
            Ok(0)
        }
        Command::Bloat { binary, against: Some(before), top, json } => {
            let report = bloat::compare(&before, &binary, top)?;
            if json { println!("{report}"); } else { bloat::render_compare(&report); }
            Ok(0)
        }
        Command::Bloat { binary, against: None, top, json } => {
            let report = bloat::analyse(&binary, top)?;
            if json { println!("{report}"); } else { bloat::render(&report); }
            Ok(0)
        }
        Command::Shape { metadata, manifest, adds, cuts, json } => {
            let graph = engine::Graph::from_metadata(engine::load(metadata.as_deref(), &manifest)?)?;
            if !adds.is_empty() || !cuts.is_empty() {
                let report = shape::what_if(&graph, &adds, &cuts)?;
                if json { println!("{report}"); } else { shape::render_what_if(&report); }
                return Ok(0);
            }
            let report = shape::compare(&graph, &shape::data()?);
            if json { println!("{report}"); } else { shape::render(&report); }
            Ok(0)
        }
        Command::Peers { manifest, json } => {
            let report = peers::compare(&manifest, &peers::data()?)?;
            if json { println!("{report}"); } else { peers::render(&report); }
            Ok(0)
        }
        Command::EngineMap(a) => {
            let doc = engine::load(a.metadata.as_deref(), &a.manifest)?;
            let names = engine::section_features(&doc, &a.package);
            let graph = engine::Graph::from_metadata(doc)?;
            let plain = engine_build(&graph, &a, "(none)", a.plain_tree.as_deref(), &[])?;
            let sections = section_builds(&graph, &a, &names)?;
            let report = engine::engine_map(&graph, &plain, &sections, a.top);
            if a.json { println!("{report}"); } else { render_engine_map(&report); }
            Ok(0)
        }
        Command::Predict(mut a) => {
            if let Some(list) = a.changed_from.take() {
                let text = String::from_utf8_lossy(&engine::read_capped(&list)?).into_owned();
                a.changed.extend(text.lines().map(str::trim).filter(|l| !l.is_empty()).map(PathBuf::from));
            }
            let doc = engine::load(a.metadata.as_deref(), &a.manifest)?;
            let names = engine::section_features(&doc, &a.package);
            let graph = engine::Graph::from_metadata(doc)?;
            let features: Vec<String> = a.sections.iter()
                .map(|s| if s.starts_with("section-") { s.clone() } else { format!("section-{s}") }).collect();
            let label = if a.sections.is_empty() { "(none)".to_string() } else { a.sections.join("+") };
            let chosen = engine_build(&graph, &a, &label, a.tree.as_deref(), &features)?;
            let sections = section_builds(&graph, &a, &names)?;
            let mut report = engine::predict(&graph, &chosen, &sections, &a.changed);
            if !a.timings.is_empty() {
                // earlier `cargo build --timings` reports: what each crate took, for a time estimate
                let mut reports = Vec::new();
                for html in &a.timings {
                    let text = String::from_utf8_lossy(&engine::read_capped(html)?).into_owned();
                    reports.push(timings::unit_data(&text)?);
                }
                // a cold rebuild (a profile, lock or toolchain change): each crate's slowest timing on record
                let units = if a.cold { engine::slowest_units(&reports) }
                    else { engine::median_units_per_crate(&reports, engine::TIMINGS_PER_CRATE) };
                report["estimate"] = engine::rebuild_estimate(&graph, &chosen, &a.changed, &units);
                report["estimate"]["timings_reports"] = serde_json::json!(a.timings.len());
            }
            if a.json { println!("{report}"); }
            else {
                println!("CRust 12.0 — Rebuild prediction (read-only, upper bound)");
                println!("{}", engine::summary_line(&report));
            }
            Ok(0)
        }
        Command::Why(a) => {
            let log = a.log.as_ref().ok_or("why requires --log")?;
            let meta = std::fs::metadata(log).map_err(|e| format!("Cannot read {}: {e}", log.display()))?;
            if !meta.is_file() || meta.len() > 256 * 1024 * 1024 { return Err("--log must be a file <= 256 MiB".into()); }
            let text = String::from_utf8_lossy(&std::fs::read(log).map_err(|e| format!("Cannot read {}: {e}", log.display()))?).into_owned();
            let graph = if a.graph { Some(engine::Graph::from_metadata(engine::load(a.metadata.as_deref(), &a.manifest)?)?) } else { None };
            let report = engine::why(&text, graph.as_ref());
            if a.json { println!("{report}"); }
            else {
                println!("CRust 12.0 — Why this build took what it took (read-only)");
                println!("{}", engine::summary_line(&report));
                for hint in report["hints"].as_array().into_iter().flatten().filter_map(|h| h.as_str()) {
                    println!("  hint: {hint}");
                }
            }
            Ok(0)
        }
        Command::RustdocDiff {before,after,json} => {
            let report=rustdoc_api::compare_files(&before,&after)?;
            rustdoc_api::render(&report,json); Ok(0)
        }
        Command::ApiProbe {output,scenario,json} => {
            let report=rustdoc_api::probe(&output,scenario)?;
            if json { println!("{report}"); }
            else {
                println!("CRust 11.0 — Compiler-produced rustdoc evidence");
                println!("Scenario: {}",report["scenario"]);
                rustdoc_api::render(&report["public_surface_evidence"],false);
                println!("Reports: {}",output.display());
            }
            Ok(0)
        }
        Command::Interface {before, after, json} => {
            interface::run(&before, &after, json)?;
            Ok(0)
        }
        Command::RebuildLog {log, json} => {
            rebuild_log::run(&log, json)?;
            Ok(0)
        }
        Command::Fingerprints {root, json} => {
            let report = fingerprint::inspect_json(&root)?;
            if json { println!("{report}"); }
            else {
                println!("CRust 11.0 — Cargo Fingerprint Inventory\nTarget: {}",root.display());
                println!("Records: {} | Logical bytes: {}",report["records"],report["logical_bytes"]);
                if let Some(kinds) = report["by_kind"].as_object() {
                    for (kind, stats) in kinds {
                        println!("  {:<26} {:>5} records | {} bytes",kind,stats["records"],stats["bytes"]);
                    }
                }
                println!("CAUTION: private Cargo cache records, not public API or ABI proofs.");
            }
            Ok(0)
        }
        Command::Help => { usage(); Ok(0) }
        Command::Scan(cfg) => {
            let report = scan::scan_tree(&cfg.root, cfg.options)?;
            // Refuse to overwrite snapshots. A snapshot contains ONLY relative
            // path names and logical sizes and is created outside build files
            // if the user chooses an external destination.
            if let Some(path) = cfg.snapshot.as_ref() { snapshot::save(path, &report)?; }
            let exceeded = cfg.budget_gib.map(|gib| report.logical_bytes as f64 > gib * GIB).unwrap_or(false);
            if cfg.json { render_scan_json(&report, cfg.budget_gib, exceeded); }
            else { render_scan_text(&report, cfg.budget_gib, exceeded); }
            Ok(if exceeded {2} else {0})
        }
        Command::Plan(cfg) => {
            let report = scan::scan_tree(&cfg.root, ScanOptions::default())?;
            let plan = advisor::plan(&report, cfg.budget_gib);
            if cfg.json { advisor::render_json(&plan); } else { advisor::render_text(&plan); }
            Ok(if plan.overage_bytes > 0 {2} else {0})
        }
        Command::Experiment(cfg) => {
            let result = compression::run(&compression::Experiment {
                source: cfg.source.clone(), levels: cfg.levels, maximum_bytes: cfg.max_bytes,
            })?;
            if cfg.json { compression::render_json(&cfg.source, &result); }
            else { compression::render_text(&cfg.source, &result); }
            Ok(0)
        }
        Command::Benchmark(cfg) => {
            let samples = benchmark::execute(&benchmark::Benchmark {
                manifest: cfg.manifest, output: cfg.output.clone(), runs: cfg.runs,
                operation: cfg.operation, offline: cfg.offline,
            })?;
            if cfg.json { benchmark::render_json(&cfg.output, &samples); }
            else { benchmark::render_text(&cfg.output, &samples); }
            Ok(0)
        }
        Command::Impact(cfg) => {
            let metadata = impact::load(&cfg)?;
            let report = impact::analyze(&metadata, &cfg.package)?;
            impact::render(&report, cfg.json, cfg.top);
            Ok(0)
        }
        Command::Trace(cfg) => {
            let samples = trace::execute(&cfg)?;
            trace::render(&cfg, &samples);
            Ok(0)
        }
        Command::Trial(cfg) => {
            let result = trial::execute(&cfg)?;
            trial::render(&result, cfg.json);
            Ok(0)
        }
        Command::Matrix(cfg) => {
            let report = matrix::execute(&cfg)?;
            matrix::render(&report, cfg.json);
            Ok(0)
        }
        Command::Diff(cfg) => {
            let before = snapshot::load(&cfg.before)?;
            let after = snapshot::load(&cfg.after)?;
            let compared = snapshot::compare(&before, &after, cfg.top);
            if cfg.json { render_diff_json(&compared); } else { render_diff_text(&compared); }
            Ok(0)
        }
    }
}
fn main() {
    // A reader that stops early (`cargo crust --help | head -1`) closes stdout: println! then panics with "failed
    // printing to stdout: Broken pipe". Like any Unix tool, end quietly (exit 141, as SIGPIPE would); every other
    // panic is reported as before.
    let report = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let message = info.payload().downcast_ref::<String>().map(String::as_str)
            .or_else(|| info.payload().downcast_ref::<&str>().copied()).unwrap_or("");
        if message.contains("Broken pipe") && message.contains("failed printing to stdout") {
            process::exit(141);
        }
        report(info);
    }));
    // under the name crust-ram-gate (a link to this binary) it is a RUSTC_WRAPPER, nothing else
    let called = env::args().next().map(|a| std::path::Path::new(&a).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default());
    if called.as_deref() == Some(ram::GATE_NAME) {
        let rest: Vec<String> = env::args().skip(1).collect();
        process::exit(ram::gate(&rest));
    }
    match run() {
        Ok(code) => process::exit(code),
        Err(error) => { eprintln!("CRust error: {error}"); process::exit(1); },
    }
}
