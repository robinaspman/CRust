//! CRust 12.0 — the compile layer: CRust on top of a workspace's Rust compiling, so a person and an AI agent can see
//! where build time and disk go and what to change.
//!
//! * `target-usage`: what a target folder holds, per profile and kind (deps, incremental, build scripts,
//!   fingerprints, final artifacts), on disk.
//! * `advise`: ranked measures to cut compile time and disk, each with its evidence, trade-off and the exact config
//!   lines. Built from `setup`, `cache-stats`, `target-usage`, and (when given) a timing report and an engine map.
//!   The measures come from Cargo's and rustc's own documentation and the repositories in docs/ECOSYSTEM_LESSONS.md
//!   (§8 for this layer); CRust never applies them.
//! * `build`: a `cargo build` wrapped: target size before and after, `--timings` added, Cargo's output kept, then
//!   `why` + `timings` + the size change written to `<target>/crust/build-<time>.json` and `.md` beside a short
//!   summary. Cargo decides everything about the build; the layer only measures and writes.
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

#[cfg(unix)]
fn on_disk(md: &fs::Metadata) -> (u64, Option<(u64, u64)>) {
    use std::os::unix::fs::MetadataExt;
    (md.blocks().saturating_mul(512), Some((md.dev(), md.ino())))
}
#[cfg(not(unix))]
fn on_disk(md: &fs::Metadata) -> (u64, Option<(u64, u64)>) { (md.len(), None) }

/// Bytes on disk under `dir` (hard links once, symlinks not followed).
pub fn disk_bytes(dir: &Path, seen: &mut std::collections::HashSet<(u64, u64)>) -> u64 {
    disk_bytes_except(dir, &[], seen)
}

/// Bytes on disk under `dir`, leaving out its top-level folders named in `skip` (already measured). The entry's
/// file type comes with `read_dir` on Linux, so folders and symlinks cost no `stat`; only files are stat'ed, once.
/// (12.17: target-usage walked each profile folder twice, its parts and then the whole folder again: over a minute
/// on the engine's USB target.)
pub fn disk_bytes_except(dir: &Path, skip: &[&str], seen: &mut std::collections::HashSet<(u64, u64)>) -> u64 {
    let mut total = 0u64;
    let mut stack = vec![(dir.to_path_buf(), true)];
    while let Some((d, top)) = stack.pop() {
        let Ok(entries) = fs::read_dir(&d) else { continue };
        for e in entries.flatten() {
            let Ok(kind) = e.file_type() else { continue };
            if kind.is_symlink() { continue; }
            if kind.is_dir() {
                if !(top && skip.iter().any(|s| e.file_name() == *s)) { stack.push((e.path(), false)); }
                continue;
            }
            let Ok(md) = e.metadata() else { continue };
            let (bytes, id) = on_disk(&md);
            if id.map(|i| seen.insert(i)).unwrap_or(true) { total = total.saturating_add(bytes); }
        }
    }
    total
}

/// A target folder: per profile folder (`release`, `debug`, custom profiles, `<triple>/…`), its parts' sizes.
pub fn target_usage(target: &Path) -> Result<Value, String> {
    let target = fs::canonicalize(target).map_err(|e| format!("Cannot open {}: {e}", target.display()))?;
    let mut seen = std::collections::HashSet::new();
    let mut profiles = Map::new();
    let mut total = 0u64;
    let mut kinds_total = BTreeMap::<String, u64>::new();
    let entries = fs::read_dir(&target).map_err(|e| format!("Cannot read {}: {e}", target.display()))?;
    for e in entries.flatten() {
        let path = e.path();
        if !path.is_dir() || path.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.')) { continue; }
        let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let mut parts = Map::new();
        let mut profile_total = 0u64;
        let mut known = 0u64;
        const PARTS: [&str; 5] = ["deps", "incremental", "build", ".fingerprint", "examples"];
        for part in PARTS {
            let p = path.join(part);
            if p.is_dir() {
                let b = disk_bytes(&p, &mut seen);
                known += b;
                *kinds_total.entry(part.trim_start_matches('.').to_string()).or_default() += b;
                parts.insert(part.trim_start_matches('.').to_string(), json!(b));
            }
        }
        // what is left: final artifacts, timings, CRust's own reports … (the parts above are not walked again)
        let rest = disk_bytes_except(&path, &PARTS, &mut seen);
        profile_total += known + rest;
        parts.insert("artifacts_and_other".into(), json!(rest));
        *kinds_total.entry("artifacts_and_other".into()).or_default() += rest;
        let sessions = fs::read_dir(path.join("incremental")).map(|d| d.flatten().count()).unwrap_or(0);
        total += profile_total;
        profiles.insert(name, json!({"bytes": profile_total, "parts": parts, "incremental_crate_dirs": sessions}));
    }
    Ok(json!({"schema_version": 12, "kind": "target_usage", "target": target.display().to_string(),
              "bytes": total, "by_kind": kinds_total, "profiles": profiles}))
}

fn gib(b: u64) -> f64 { (b as f64 / 1073741824.0 * 10.0).round() / 10.0 }

fn measure(id: &str, title: &str, time: &str, disk_bytes: u64, tradeoff: &str, how: &str, evidence: String) -> Value {
    json!({"id": id, "title": title, "saves_time": time, "saves_disk_bytes": disk_bytes, "saves_disk_gib": gib(disk_bytes),
           "tradeoff": tradeoff, "how": how, "evidence": evidence})
}

/// Ranked measures from the evidence. Each input is optional; a measure appears only when its evidence is there.
pub fn advise(setup: Option<&Value>, cache: Option<&Value>, usage: Option<&Value>, timings: Option<&Value>,
              map: Option<&Value>) -> Value {
    let mut out: Vec<Value> = Vec::new();
    let find = |area: &str| setup.and_then(|s| s["findings"].as_array())
        .and_then(|f| f.iter().find(|x| x["area"] == area).cloned());
    let part = |profile: &str, kind: &str| usage.and_then(|u| u["profiles"][profile]["parts"][kind].as_u64()).unwrap_or(0);

    // 1. Release incremental: disk + the shared cache can't store those crates.
    let inc = part("release", "incremental");
    let uncached_inc = cache.and_then(|c| c["not_cached"]["incremental"].as_u64()).unwrap_or(0);
    if find("cache").is_some_and(|f| f["status"] == "hint" && f["text"].as_str().unwrap_or("").contains("incremental")) || inc > 0 {
        out.push(measure("release-incremental-off",
            "Turn incremental off in the release profile",
            "workspace crates come from the shared compile cache when unchanged (they never can while incremental)",
            inc,
            "an edited crate recompiles whole instead of reusing its unchanged parts: the edit-rebuild loop of one deep crate gets slower; switching sections, a fresh target or another checkout gets faster",
            "[profile.release]\nincremental = false\n# or keep it and try per build: CARGO_INCREMENTAL=0 cargo build --release",
            format!("release/incremental holds {:.1} GiB; the cache skipped {uncached_inc} compiles as incremental", gib(inc))));
    }
    // 2. Intermediate artifacts on a local disk (build-dir), finished binaries where they are.
    if let Some(t) = find("target").filter(|f| f["status"] == "risk") {
        out.push(measure("build-dir-ext4",
            "Keep intermediate artifacts on an ext4 filesystem (build.build-dir)",
            "no build-script races (\"Text file busy\"), Unix timestamps and permissions for Cargo's freshness",
            0,
            "an ext4 partition on the build drive (formatting erases it: move its data first), or the laptop disk once \
             it has room — the owner keeps build folders off the laptop until its disk grows",
            "[build]\nbuild-dir = \"/media/<drive-ext4>/cargo-build/{workspace-path-hash}\"\n# stable since Cargo 1.91 (check `cargo --version`)",
            t["text"].as_str().unwrap_or("").to_string()));
    }
    // 3. Test/dev builds: incremental data and debug info are most of a debug target.
    let debug = usage.and_then(|u| u["profiles"]["debug"]["bytes"].as_u64()).unwrap_or(0);
    let debug_inc = part("debug", "incremental");
    if debug > 2 * 1073741824 {
        let saves = debug_inc + (debug.saturating_sub(debug_inc)) / 4;
        out.push(measure("test-builds-lighter",
            "Lighter test and dev builds: no incremental data for one-off test runs, less debug info",
            "smaller objects link faster; nothing to write for incremental reuse",
            saves,
            "repeated edit-test loops on one crate lose incremental reuse; backtraces keep file:line but a debugger loses local variables",
            "# one-off test runs (verifying fixes):\nCARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=line-tables-only cargo test …\n# or for good:\n[profile.dev]\ndebug = \"line-tables-only\"",
            format!("the debug folder holds {:.1} GiB, {:.1} GiB of it incremental data (a quarter of the rest is a rough share for debug info)",
                    gib(debug), gib(debug_inc))));
    }
    // 4. The shared cache is full.
    if let Some(c) = cache {
        let (size, max) = (c["cache_size_bytes"].as_u64().unwrap_or(0), c["max_cache_size_bytes"].as_u64().unwrap_or(0));
        if max > 0 && size * 100 >= max * 95 {
            out.push(measure("cache-room",
                "Give the compile cache room (or a second, larger level)",
                "fewer misses after evictions",
                0,
                "the cache uses more disk (on the USB drive if it is the second level)",
                "SCCACHE_CACHE_SIZE=\"10G\"   # and restart: sccache --stop-server\n# or a multi-level cache with a local level and a larger one elsewhere",
                format!("{:.1} of {:.1} GiB used", gib(size), gib(max))));
        }
    }
    // 5. Duplicate versions the workspace can align.
    if let Some(m) = map {
        let dups = m["duplicate_versions"].as_array().cloned().unwrap_or_default();
        let ours: Vec<String> = dups.iter().filter(|d| !d["action"].as_str().unwrap_or("").starts_with("outside"))
            .filter_map(|d| d["crate"].as_str().map(String::from)).collect();
        if !ours.is_empty() {
            out.push(measure("align-versions",
                "Align the crate versions the workspace itself asks for twice",
                "each removed copy compiles and links once less",
                0,
                "a version bump can need small code changes; test the crates that use it",
                "[workspace.dependencies] one range per crate; `api-p crust engine` names who asks for which",
                format!("{} crates in several versions; the workspace asks for one of: {}", dups.len(), ours.join(", "))));
        }
    }
    // 6. The serial tail of a build.
    if let Some(t) = timings {
        if let Some(last) = t["last_unit"].as_object() {
            let secs = last.get("seconds").and_then(Value::as_f64).unwrap_or(0.0);
            let wall = t["wall_seconds"].as_f64().unwrap_or(0.0);
            if wall > 0.0 && secs / wall > 0.1 {
                out.push(measure("serial-tail",
                    "Shorten the serial tail (the last unit compiles alone)",
                    &format!("up to {:.0} s per build", secs),
                    0,
                    "splitting a big final crate is real work; a faster linker or codegen-units help without it",
                    "split the binary's largest modules into crates; keep codegen-units high for it; a fast linker",
                    format!("{} took {:.0} s of a {:.0} s build", last.get("crate").and_then(Value::as_str).unwrap_or("?"), secs, wall)));
            }
        }
    }
    // 7. Many section combinations each compile their own copies (features are part of a unit's identity).
    if let Some(m) = map {
        let sections = m["sections"].as_object().map_or(0, |s| s.len());
        if sections > 1 {
            out.push(measure("one-section-set",
                "Build one section set most of the time",
                "switching sets rebuilds the crates whose features differ",
                0,
                "a section left out is tested less often",
                "keep one everyday set (e.g. front-door,crawl,level2) and the others for releases",
                format!("{sections} sections; Cargo keeps a separate copy of every crate whose features differ per set")));
        }
    }
    // Ranked: disk saved first, then the ones that save time without disk.
    out.sort_by(|a, b| b["saves_disk_bytes"].as_u64().cmp(&a["saves_disk_bytes"].as_u64()));
    let total: u64 = out.iter().filter_map(|m| m["saves_disk_bytes"].as_u64()).sum();
    json!({"schema_version": 12, "kind": "compile_advice", "measures": out, "estimated_disk_bytes": total,
           "estimated_disk_gib": gib(total),
           "note": "Advice only: CRust changes no setting. Disk figures are measured folder sizes or marked estimates."})
}

/// Where a measure's lines go: Cargo.toml's profiles, .cargo/config.toml's [build], or the environment.
fn plan_file(how: &str) -> &'static str {
    if how.contains("[profile.") || how.contains("[workspace.dependencies]") {
        "Cargo.toml (workspace root)"
    } else if how.contains("[build]") {
        ".cargo/config.toml"
    } else if how.contains("SCCACHE_") || how.contains("CARGO_") {
        "environment (the build command or ~/.profile)"
    } else {
        "by hand (no config line)"
    }
}

/// A proposal from the advice, as Markdown: per measure the file, the exact lines, the trade-off, how to undo it
/// and how to measure it (one `cargo crust build` before, one after, same commit). CRust never applies it.
pub fn apply_plan(advice: &Value, manifest: &Path) -> String {
    let current = fs::read_to_string(manifest).unwrap_or_default();
    let mut out = String::from("# CRust proposal: compile faster and smaller\n\n");
    out.push_str(&format!(
        "Advice only. CRust changed nothing; apply a measure by hand, one at a time, and measure it. \
         Workspace: `{}`. Disk in reach: ~{} GiB.\n\n",
        manifest.display(), advice["estimated_disk_gib"]));
    for (n, m) in advice["measures"].as_array().into_iter().flatten().enumerate() {
        let how = m["how"].as_str().unwrap_or("");
        let file = plan_file(how);
        out.push_str(&format!("## {}. {} (`{}`)\n\n", n + 1, m["title"].as_str().unwrap_or("?"), m["id"].as_str().unwrap_or("?")));
        out.push_str(&format!("- **Where:** {file}\n- **Saves:** {} · ~{} GiB\n- **Trade-off:** {}\n- **Evidence:** {}\n",
            m["saves_time"].as_str().unwrap_or(""), m["saves_disk_gib"], m["tradeoff"].as_str().unwrap_or(""),
            m["evidence"].as_str().unwrap_or("")));
        // A profile section the workspace already has: say so, so the line goes into it rather than beside it.
        for section in how.lines().filter(|l| l.starts_with('[') && l.ends_with(']')) {
            if file.starts_with("Cargo.toml") && current.lines().any(|l| l.trim() == section) {
                out.push_str(&format!("- **Note:** `{section}` already exists in the manifest: add the keys to it\n"));
            }
        }
        out.push_str(&format!("\n```toml\n{how}\n```\n\n"));
        out.push_str("- **Undo:** remove the lines above (or unset the variable); nothing else changed.\n");
        out.push_str("- **Measure:** `cargo crust build -- <your usual build args>` once before and once after, on \
                      the same commit; compare the two reports' minutes and GB.\n\n");
    }
    out
}

pub fn render_advice(v: &Value) {
    println!("CRust 12.0 — How to compile faster and smaller (advice only; ~{} GiB of disk in reach)", v["estimated_disk_gib"]);
    for (i, m) in v["measures"].as_array().into_iter().flatten().enumerate() {
        println!("\n{}. {}  [{}]", i + 1, m["title"].as_str().unwrap_or("?"), m["id"].as_str().unwrap_or("?"));
        if m["saves_disk_bytes"].as_u64().unwrap_or(0) > 0 { println!("   disk: ~{} GiB", m["saves_disk_gib"]); }
        println!("   time: {}", m["saves_time"].as_str().unwrap_or(""));
        println!("   evidence: {}", m["evidence"].as_str().unwrap_or(""));
        println!("   trade-off: {}", m["tradeoff"].as_str().unwrap_or(""));
        for line in m["how"].as_str().unwrap_or("").lines() { println!("   | {line}"); }
    }
}

/// `cargo build ARGS --timings`, measured. Returns the process exit code.
pub fn build(manifest_dir: &Path, target: &Path, args: &[String], json_mode: bool) -> Result<i32, String> {
    let before = if target.is_dir() { disk_bytes(target, &mut Default::default()) } else { 0 };
    let mut cmd_args = vec!["build".to_string()];
    cmd_args.extend(args.iter().cloned());
    if !cmd_args.iter().any(|a| a.starts_with("--timings")) { cmd_args.push("--timings".into()); }
    let started = Instant::now();
    let stamp = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let reports = target.join("crust");
    fs::create_dir_all(&reports).map_err(|e| format!("Cannot create {}: {e}", reports.display()))?;
    let log_path = reports.join(format!("build-{stamp}.log"));
    let mut log = fs::File::create(&log_path).map_err(|e| format!("Cannot write {}: {e}", log_path.display()))?;
    let mut child = Command::new("cargo").args(&cmd_args).current_dir(manifest_dir)
        .stdout(Stdio::inherit()).stderr(Stdio::piped()).spawn()
        .map_err(|e| format!("Unable to run cargo: {e}"))?;
    if let Some(err) = child.stderr.take() {
        for line in BufReader::new(err).lines().map_while(Result::ok) {
            eprintln!("{line}");
            let _ = writeln!(log, "{line}");
        }
    }
    let status = child.wait().map_err(|e| format!("cargo did not finish: {e}"))?;
    let seconds = started.elapsed().as_secs_f64();
    let after = if target.is_dir() { disk_bytes(target, &mut Default::default()) } else { 0 };
    let text = fs::read_to_string(&log_path).unwrap_or_default();
    let why = crate::engine::why(&text, None);
    let html = target.join("cargo-timings").join("cargo-timing.html");
    let timings = fs::read_to_string(&html).ok().and_then(|h| crate::timings::unit_data(&h).ok())
        .map(|u| crate::timings::analyze(&u, 10));
    let report = json!({
        "schema_version": 12, "kind": "crust_build", "command": format!("cargo {}", cmd_args.join(" ")),
        "exit_code": status.code(), "seconds": (seconds * 10.0).round() / 10.0,
        "target_bytes_before": before, "target_bytes_after": after,
        "target_growth_bytes": after as i64 - before as i64,
        "why": why, "timings": timings, "log": log_path.display().to_string(),
    });
    let json_path = reports.join(format!("build-{stamp}.json"));
    fs::write(&json_path, format!("{report}\n")).map_err(|e| format!("Cannot write {}: {e}", json_path.display()))?;
    let md = report_markdown(&report);
    let md_path = reports.join(format!("build-{stamp}.md"));
    fs::write(&md_path, &md).map_err(|e| format!("Cannot write {}: {e}", md_path.display()))?;
    if json_mode { println!("{report}"); } else { eprintln!("\n{md}\nCRust report: {}", json_path.display()); }
    Ok(status.code().unwrap_or(1))
}

/// Two build reports side by side: did a measure help? Time, target growth, crates compiled, parallelism and
/// the slowest crates' seconds before → after. Build both on the same commit for a fair answer; `same_command`
/// says whether the two builds asked Cargo for the same thing.
pub fn report_diff(before: &Value, after: &Value) -> Value {
    let num = |v: &Value, path: &[&str]| path.iter().fold(v, |v, k| &v[*k]).as_f64();
    let delta = |path: &[&str]| match (num(before, path), num(after, path)) {
        (Some(b), Some(a)) => json!({"before": b, "after": a, "change": ((a - b) * 10.0).round() / 10.0,
                                     "percent": if b != 0.0 { ((a - b) / b * 1000.0).round() / 10.0 } else { 0.0 }}),
        _ => Value::Null,
    };
    let crates = |v: &Value| -> BTreeMap<String, f64> {
        v["timings"]["slowest_crates"].as_array().into_iter().flatten()
            .filter_map(|c| Some((c["crate"].as_str()?.to_string(), c["seconds"].as_f64()?))).collect()
    };
    let (cb, ca) = (crates(before), crates(after));
    let mut names: Vec<&String> = cb.keys().chain(ca.keys()).collect();
    names.sort();
    names.dedup();
    let mut slowest: Vec<Value> = names.iter().map(|n| {
        let (b, a) = (cb.get(*n).copied(), ca.get(*n).copied());
        json!({"crate": n, "before": b, "after": a,
               "change": match (b, a) { (Some(b), Some(a)) => json!(((a - b) * 10.0).round() / 10.0), _ => Value::Null }})
    }).collect();
    slowest.sort_by(|x, y| {
        let key = |v: &Value| v["before"].as_f64().unwrap_or(0.0).max(v["after"].as_f64().unwrap_or(0.0));
        key(y).total_cmp(&key(x))
    });
    let seconds = delta(&["seconds"]);
    let growth = delta(&["target_growth_bytes"]);
    let mut verdict = Vec::new();
    if let Some(c) = seconds["change"].as_f64() {
        verdict.push(if c < 0.0 { format!("faster by {:.1} s ({}%)", -c, -seconds["percent"].as_f64().unwrap_or(0.0)) }
                     else if c > 0.0 { format!("slower by {c:.1} s (+{}%)", seconds["percent"]) } else { "same time".into() });
    }
    if let Some(c) = growth["change"].as_f64() {
        let g = c / 1073741824.0;
        verdict.push(if g < -0.05 { format!("{:.2} GiB less written", -g) }
                     else if g > 0.05 { format!("{g:.2} GiB more written") } else { "same disk growth".into() });
    }
    let same_command = before["command"] == after["command"];
    if !same_command { verdict.push("different build commands: compare with care".into()); }
    json!({"schema_version": 12, "kind": "crust_build_diff", "same_command": same_command,
           "seconds": seconds, "target_growth_bytes": growth,
           "compiled": delta(&["why", "compiled"]), "parallelism": delta(&["timings", "parallelism"]),
           "slowest_crates": slowest.into_iter().take(10).collect::<Vec<_>>(),
           "verdict": verdict.join("; ")})
}

pub fn render_report_diff(d: &Value) {
    println!("CRust — build before → after: {}", d["verdict"].as_str().unwrap_or(""));
    for (label, key) in [("time (s)", "seconds"), ("crates compiled", "compiled"), ("parallelism", "parallelism")] {
        if d[key].is_object() {
            println!("  {label:<16} {} → {} ({:+})", d[key]["before"], d[key]["after"], d[key]["change"].as_f64().unwrap_or(0.0));
        }
    }
    if d["target_growth_bytes"].is_object() {
        let g = |k: &str| d["target_growth_bytes"][k].as_f64().unwrap_or(0.0) / 1073741824.0;
        println!("  {:<16} {:.2} → {:.2} GiB", "target growth", g("before"), g("after"));
    }
    for c in d["slowest_crates"].as_array().into_iter().flatten() {
        println!("  {:<40} {:>7} → {:>7}", c["crate"].as_str().unwrap_or("?"), c["before"], c["after"]);
    }
}

pub fn report_markdown(r: &Value) -> String {
    let mut s = format!("# CRust build report\n\n`{}` — exit {} in {} s\n\n", r["command"].as_str().unwrap_or(""),
        r["exit_code"], r["seconds"]);
    let growth = r["target_growth_bytes"].as_i64().unwrap_or(0);
    s += &format!("- target folder: {:.1} GiB → {:.1} GiB ({}{:.2} GiB)\n",
        gib(r["target_bytes_before"].as_u64().unwrap_or(0)), gib(r["target_bytes_after"].as_u64().unwrap_or(0)),
        if growth >= 0 { "+" } else { "-" }, growth.unsigned_abs() as f64 / 1073741824.0);
    s += &format!("- {}\n", crate::engine::summary_line(&r["why"]).replace("compiled null crates (null workspace, null external)", &format!("compiled {} crates", r["why"]["compiled"])));
    for hint in r["why"]["hints"].as_array().into_iter().flatten().filter_map(Value::as_str) { s += &format!("- hint: {hint}\n"); }
    if let Some(t) = r["timings"].as_object() {
        s += &format!("- {} units, parallelism {}; slowest:\n", t.get("units").cloned().unwrap_or_default(), t.get("parallelism").cloned().unwrap_or_default());
        for c in t.get("slowest_crates").and_then(Value::as_array).into_iter().flatten().take(5) {
            s += &format!("  - {} {} s\n", c["crate"].as_str().unwrap_or("?"), c["seconds"]);
        }
    }
    s
}

/// Where Cargo writes for this workspace: `[build] target-dir` from the workspace's config, else `target`.
pub fn target_of(manifest_dir: &Path) -> PathBuf {
    let cfg = fs::read_to_string(manifest_dir.join(".cargo/config.toml")).unwrap_or_default();
    let dir = crate::setup::read_toml_lines(&cfg).get("build").and_then(|b| b.get("target-dir"))
        .map(|v| v.trim().trim_matches('"').to_string()).unwrap_or_else(|| "target".into());
    std::env::var("CARGO_TARGET_DIR").map(PathBuf::from).unwrap_or_else(|_| manifest_dir.join(dir))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn report_diff_says_faster_and_smaller() {
        let before = json!({"command": "cargo build --release", "seconds": 400.0, "target_growth_bytes": 3_221_225_472u64,
            "why": {"compiled": 120}, "timings": {"parallelism": 3.0,
            "slowest_crates": [{"crate": "public-data-discovery", "seconds": 180.0}, {"crate": "serde", "seconds": 9.0}]}});
        let after = json!({"command": "cargo build --release", "seconds": 300.0, "target_growth_bytes": 1_073_741_824u64,
            "why": {"compiled": 90}, "timings": {"parallelism": 3.5,
            "slowest_crates": [{"crate": "public-data-discovery", "seconds": 150.0}]}});
        let d = report_diff(&before, &after);
        assert_eq!(d["seconds"]["change"], -100.0);
        assert_eq!(d["seconds"]["percent"], -25.0);
        assert_eq!(d["compiled"]["change"], -30.0);
        assert!(d["same_command"].as_bool().unwrap());
        let verdict = d["verdict"].as_str().unwrap();
        assert!(verdict.contains("faster by 100.0 s (25%)"), "{verdict}");
        assert!(verdict.contains("2.00 GiB less written"), "{verdict}");
        assert_eq!(d["slowest_crates"][0]["crate"], "public-data-discovery");
        assert_eq!(d["slowest_crates"][0]["change"], -30.0);
        assert!(d["slowest_crates"][1]["after"].is_null(), "serde left the slowest list");
        let other = json!({"command": "cargo build", "seconds": 300.0});
        assert!(report_diff(&before, &other)["verdict"].as_str().unwrap().contains("different build commands"));
    }

    #[test]
    fn apply_plan_names_the_file_and_never_applies() {
        let t = tmp();
        let manifest = t.join("Cargo.toml");
        fs::write(&manifest, "[workspace]\n[profile.release]\nlto = false\n").unwrap();
        let advice = json!({"estimated_disk_gib": 12.6, "measures": [
            measure("release-incremental-off", "Turn incremental off", "cache", 13_528_000_000, "slower loop",
                    "[profile.release]\nincremental = false", "12.6 GiB".into()),
            measure("build-dir-ext4", "build-dir", "no races", 0, "ext4", "[build]\nbuild-dir = \"/x\"", "exFAT".into()),
            measure("cache-room", "cache", "fewer misses", 0, "disk", "SCCACHE_CACHE_SIZE=\"10G\"", "full".into())]});
        let before = fs::read_to_string(&manifest).unwrap();
        let plan = apply_plan(&advice, &manifest);
        assert_eq!(fs::read_to_string(&manifest).unwrap(), before, "the manifest is never touched");
        assert!(plan.contains("**Where:** Cargo.toml"));
        assert!(plan.contains("`[profile.release]` already exists"));
        assert!(plan.contains("**Where:** .cargo/config.toml"));
        assert!(plan.contains("**Where:** environment"));
        assert!(plan.contains("cargo crust build"));
    }

    fn tmp() -> PathBuf {
        let n = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let d = std::env::temp_dir().join(format!("crust-layer-{}-{n}", std::process::id()));
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn a_measured_part_is_skipped_at_the_top_only() {
        let t = tmp();
        for p in ["deps/a", "app", "nested/deps/b"] {
            let f = t.join(p);
            fs::create_dir_all(f.parent().unwrap()).unwrap();
            fs::write(&f, vec![1u8; 10_000]).unwrap();
        }
        let all = disk_bytes(&t, &mut std::collections::HashSet::new());
        let rest = disk_bytes_except(&t, &["deps"], &mut std::collections::HashSet::new());
        let one = disk_bytes(&t.join("app"), &mut std::collections::HashSet::new()).max(
            fs::metadata(t.join("app")).map(|m| on_disk(&m).0).unwrap_or(0));
        assert_eq!(rest, all - one, "top-level deps/ left out, nested/deps/ still counted");
        fs::remove_dir_all(&t).unwrap();
    }

    #[test]
    fn target_usage_splits_profiles_and_parts() {
        let t = tmp();
        for (p, bytes) in [("release/deps/a.rlib", 9000), ("release/incremental/a-1/x", 20000), ("release/app", 5000), ("debug/deps/b", 4000)] {
            let f = t.join(p);
            fs::create_dir_all(f.parent().unwrap()).unwrap();
            fs::write(&f, vec![1u8; bytes]).unwrap();
        }
        let u = target_usage(&t).unwrap();
        assert!(u["profiles"]["release"]["parts"]["incremental"].as_u64().unwrap() >= 20000);
        assert!(u["profiles"]["release"]["parts"]["deps"].as_u64().unwrap() >= 9000);
        assert!(u["profiles"]["release"]["parts"]["artifacts_and_other"].as_u64().unwrap() >= 5000);
        assert_eq!(u["profiles"]["release"]["incremental_crate_dirs"], 1);
        assert!(u["profiles"]["debug"]["bytes"].as_u64().unwrap() >= 4000);
        fs::remove_dir_all(&t).unwrap();
    }

    #[test]
    fn advice_follows_the_evidence_and_ranks_disk_first() {
        let setup = json!({"findings": [
            {"area": "cache", "status": "hint", "text": "… incremental = true …"},
            {"area": "target", "status": "risk", "text": "on exfat"}]});
        let cache = json!({"not_cached": {"incremental": 295}, "cache_size_bytes": 99, "max_cache_size_bytes": 100});
        let usage = json!({"profiles": {"release": {"parts": {"incremental": 13u64 << 30}},
                                        "debug": {"bytes": 27u64 << 30}}});
        let map = json!({"sections": {"a": {}, "b": {}}, "duplicate_versions": [
            {"crate": "quick-xml", "action": "the workspace asks only for 0.36.2; …"},
            {"crate": "phf", "action": "outside crates only: …"}]});
        let timings = json!({"wall_seconds": 100.0, "last_unit": {"crate": "app", "seconds": 30.0}});
        let v = advise(Some(&setup), Some(&cache), Some(&usage), Some(&timings), Some(&map));
        let ids: Vec<&str> = v["measures"].as_array().unwrap().iter().filter_map(|m| m["id"].as_str()).collect();
        assert_eq!(ids[0], "release-incremental-off"); // 13 GiB
        assert_eq!(ids[1], "test-builds-lighter"); // 27/4 GiB estimate
        for id in ["build-dir-ext4", "cache-room", "align-versions", "serial-tail", "one-section-set"] {
            assert!(ids.contains(&id), "{id}");
        }
        assert!(v["measures"][0]["evidence"].as_str().unwrap().contains("295"));
        assert!(v.to_string().contains("quick-xml") && !v["measures"].to_string().contains("phf,"));
    }

    #[test]
    fn no_evidence_no_advice() {
        let v = advise(None, None, None, None, None);
        assert_eq!(v["measures"], json!([]));
    }

    #[test]
    fn the_markdown_report_reads_the_measurements() {
        let r = json!({"command": "cargo build --release --timings", "exit_code": 0, "seconds": 12.5,
                       "target_bytes_before": 1u64 << 30, "target_bytes_after": 3u64 << 30, "target_growth_bytes": 2i64 << 30,
                       "why": why_sample(), "timings": {"units": 3, "parallelism": 2.5,
                       "slowest_crates": [{"crate": "app", "seconds": 6.0}]}});
        let md = report_markdown(&r);
        assert!(md.contains("1.0 GiB → 3.0 GiB (+2.00 GiB)"));
        assert!(md.contains("app 6"));
    }

    fn why_sample() -> Value {
        crate::engine::why("   Compiling app v0.1.0\n    Finished `release` profile in 12.50s\n", None)
    }
}
