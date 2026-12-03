//! CRust 12.0 — `timings`: per-crate seconds from Cargo's own timing report (`cargo build --timings`, stable).
//! The report is an HTML page that embeds its data as `const UNIT_DATA = [...];` (Cargo's
//! src/compiler/timings/report.rs): one object per unit with name, version, mode, target, start, duration and
//! (newer Cargo) peak_memory. Read-only; the report's format is Cargo's and may change, so unknown fields are
//! ignored and a missing block is an error, never a guess.
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::Path;

pub fn unit_data(html: &str) -> Result<Vec<Value>, String> {
    let start = html.find("const UNIT_DATA = ").ok_or("no `const UNIT_DATA` block: not a cargo timing report")?
        + "const UNIT_DATA = ".len();
    let rest = &html[start..];
    let end = rest.find("];").ok_or("the UNIT_DATA block is not closed")? + 1;
    let units: Value = serde_json::from_str(&rest[..end]).map_err(|e| format!("UNIT_DATA is not JSON: {e}"))?;
    units.as_array().cloned().ok_or_else(|| "UNIT_DATA is not a list".to_string())
}

pub fn analyze(units: &[Value], top: usize) -> Value {
    let mut rows: Vec<(f64, &Value)> = units.iter().map(|u| (u["duration"].as_f64().unwrap_or(0.0), u)).collect();
    rows.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
    let wall = units.iter().map(|u| u["start"].as_f64().unwrap_or(0.0) + u["duration"].as_f64().unwrap_or(0.0))
        .fold(0.0_f64, f64::max);
    let busy: f64 = rows.iter().map(|(d, _)| d).sum();
    let mut by_mode = BTreeMap::<String, (usize, f64)>::new();
    let mut by_crate = BTreeMap::<String, f64>::new();
    for (d, u) in &rows {
        let mode = u["mode"].as_str().unwrap_or("?").to_string();
        let e = by_mode.entry(mode).or_default();
        e.0 += 1;
        e.1 += d;
        *by_crate.entry(u["name"].as_str().unwrap_or("?").to_string()).or_default() += d;
    }
    let peak = units.iter().filter_map(|u| u["peak_memory"].as_u64()).max();
    let slowest: Vec<Value> = rows.iter().take(top).map(|(d, u)| json!({
        "crate": u["name"], "version": u["version"], "mode": u["mode"], "target": u["target"],
        "seconds": (d * 10.0).round() / 10.0, "start": u["start"],
        "peak_memory": u["peak_memory"],
    })).collect();
    let mut crates: Vec<(String, f64)> = by_crate.into_iter().collect();
    crates.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
    // The last unit to finish is usually the final binary: its share is the serial tail no parallelism helps.
    let last = units.iter().max_by(|a, b| {
        let ea = a["start"].as_f64().unwrap_or(0.0) + a["duration"].as_f64().unwrap_or(0.0);
        let eb = b["start"].as_f64().unwrap_or(0.0) + b["duration"].as_f64().unwrap_or(0.0);
        ea.partial_cmp(&eb).unwrap_or(std::cmp::Ordering::Equal)
    });
    let split = front_and_back(units, top);
    json!({
        "schema_version": 12, "kind": "cargo_timings",
        "units": units.len(), "wall_seconds": (wall * 10.0).round() / 10.0,
        "busy_seconds": (busy * 10.0).round() / 10.0,
        "parallelism": if wall > 0.0 { (busy / wall * 100.0).round() / 100.0 } else { 0.0 },
        "by_mode": by_mode.into_iter().map(|(m, (n, s))| (m, json!({"units": n, "seconds": (s * 10.0).round() / 10.0})))
            .collect::<serde_json::Map<_, _>>(),
        "slowest_units": slowest,
        "slowest_crates": crates.iter().take(top).map(|(c, s)| json!({"crate": c, "seconds": (s * 10.0).round() / 10.0}))
            .collect::<Vec<_>>(),
        "last_unit": last.map(|u| json!({"crate": u["name"], "mode": u["mode"], "seconds": u["duration"]})),
        "peak_memory_bytes": peak,
        "front_and_back": split,
    })
}

/// Where each slow library's time goes: the front end (parsing, macro expansion, name resolution, type checking: up
/// to its `.rmeta`, `rmeta_time`) or codegen (after it: LLVM, the part pipelining overlaps with the dependents).
/// The two take different levers: a front-end-bound crate is macro/derive/generic weight or plain size (syn and
/// serde_derive expansion, rustc_monomorphize's collector in the 116-repo read), and no codegen setting helps it;
/// a codegen-bound crate answers to codegen-units / opt-level per package and to fewer monomorphised copies
/// (rustc_monomorphize/src/partitioning.rs; `cargo crust bloat`). Units whose metadata came at their very end
/// (nothing pipelined on them) can't be split and are counted apart.
pub fn front_and_back(units: &[Value], top: usize) -> Value {
    const MIN_SECONDS: f64 = 30.0;
    let mut rows: Vec<(f64, f64, &Value)> = Vec::new();
    let mut unsplit = 0usize;
    for u in units {
        let target = u["target"].as_str().unwrap_or("").trim();
        if !(target.is_empty() || target.starts_with("lib")) || u["mode"].as_str() == Some("run-custom-build") {
            continue;
        }
        let (Some(d), Some(m)) = (u["duration"].as_f64(), u["rmeta_time"].as_f64()) else { continue };
        if d < MIN_SECONDS { continue; }
        if m <= 0.0 || m >= d * 0.995 { unsplit += 1; continue; }
        rows.push((d, m, u));
    }
    rows.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
    let (mut front, mut back) = (0.0, 0.0);
    for (d, m, _) in &rows { front += m; back += d - m; }
    let list: Vec<Value> = rows.iter().take(top).map(|(d, m, u)| {
        let share = (d - m) / d;
        let bound = if share >= 0.6 { "codegen" } else if share <= 0.3 { "front-end" } else { "mixed" };
        json!({
            "crate": u["name"], "seconds": (d * 10.0).round() / 10.0,
            "front_end_seconds": (m * 10.0).round() / 10.0, "codegen_seconds": ((d - m) * 10.0).round() / 10.0,
            "codegen_share": (share * 100.0).round() / 100.0, "bound": bound,
        })
    }).collect();
    json!({
        "crates": rows.len(), "unsplit": unsplit,
        "front_end_seconds": (front * 10.0).round() / 10.0, "codegen_seconds": (back * 10.0).round() / 10.0,
        "slowest": list,
        "levers": {
            "front-end": "macro expansion and type checking: trim derives (cargo crust weak: derive weight), generic \
                          layers, or split the crate (cargo crust partition); codegen-units and opt-level won't help",
            "codegen": "LLVM time: [profile.<p>.package.<crate>] codegen-units / opt-level for crates not hot at run \
                        time, and fewer monomorphised copies (cargo crust bloat)",
            "mixed": "both halves count: start with the larger one",
        },
    })
}

/// The value of `key` in the manifest's `[section]` table (plain text, first match; quotes dropped).
fn table_value(manifest: &str, section: &str, key: &str) -> Option<String> {
    let header = format!("[{section}]");
    let mut inside = false;
    for line in manifest.lines() {
        let t = line.trim();
        if t.starts_with('[') {
            inside = t == header;
            continue;
        }
        if !inside || t.starts_with('#') { continue; }
        if let Some((k, v)) = t.split_once('=') {
            if k.trim() == key {
                return Some(v.split('#').next().unwrap_or("").trim().trim_matches('"').to_string());
            }
        }
    }
    None
}

fn has_table(manifest: &str, section: &str) -> bool {
    manifest.lines().any(|l| l.trim() == format!("[{section}]"))
}

/// `cargo crust codegen-plan`: the codegen-bound libraries of a timings report (front_and_back) that the manifest's
/// profile still builds at full optimisation, each with the `[profile.<p>.package.<crate>]` table that lowers it and
/// how to measure it. Proposals only: a crate on the program's hot path keeps its opt-level, which no report can
/// tell (the MacroCrawler engine's own overrides each say why the crate's speed doesn't show: startup, once per
/// run, waiting on the network). Crates with an override already, and profiles at opt-level 0/1, are left out.
pub fn codegen_plan(units: &[Value], manifest: &str, profile: &str, min_codegen: f64) -> Value {
    let split = front_and_back(units, usize::MAX);
    let profile_opt = table_value(manifest, &format!("profile.{profile}"), "opt-level")
        .or_else(|| (profile == "release" || profile == "bench").then(|| "3".to_string()))
        .unwrap_or_else(|| "0".to_string());
    let low = matches!(profile_opt.as_str(), "0" | "1");
    let mut proposals = Vec::new();
    let mut kept = Vec::new();
    for c in split["slowest"].as_array().into_iter().flatten() {
        if c["bound"] != "codegen" || c["codegen_seconds"].as_f64().unwrap_or(0.0) < min_codegen { continue; }
        let name = c["crate"].as_str().unwrap_or("?");
        let section = format!("profile.{profile}.package.{name}");
        if has_table(manifest, &section) || has_table(manifest, &format!("profile.{profile}.package.\"{name}\"")) {
            kept.push(json!({"crate": name, "why": format!("[{section}] is set already"),
                             "opt_level": table_value(manifest, &section, "opt-level")}));
            continue;
        }
        if low { continue; }
        proposals.push(json!({
            "crate": name, "seconds": c["seconds"], "codegen_seconds": c["codegen_seconds"],
            "codegen_share": c["codegen_share"],
            "toml": format!("[{section}]\nopt-level = 1"),
        }));
    }
    json!({
        "kind": "codegen_plan", "profile": profile, "profile_opt_level": profile_opt,
        "profile_already_low": low, "min_codegen_seconds": min_codegen,
        "proposals": proposals, "already_overridden": kept,
        "check_first": "only crates whose speed doesn't show at run time (startup, once per run, I/O-bound): \
                        say why beside each table, as a comment",
        "measure": ["cargo build --timings (before: keep its report)", "add the tables, build again with --timings",
                    "cargo crust timings --html NEW (the crates' codegen seconds)", "cargo crust backtest"],
    })
}

pub fn run_codegen_plan(html: &Path, manifest: &Path, profile: &str, min_codegen: f64, json_mode: bool)
    -> Result<(), String> {
    let text = String::from_utf8_lossy(&crate::engine::read_capped(html)?).into_owned();
    let toml = std::fs::read_to_string(manifest).map_err(|e| format!("{}: {e}", manifest.display()))?;
    let plan = codegen_plan(&unit_data(&text)?, &toml, profile, min_codegen);
    if json_mode { println!("{plan}"); return Ok(()); }
    println!("Codegen plan for [profile.{profile}] (opt-level {}), from {}:", plan["profile_opt_level"].as_str()
        .unwrap_or("?"), html.display());
    if plan["profile_already_low"] == true {
        println!("  the profile already builds at opt-level {}: nothing to lower", plan["profile_opt_level"]);
    }
    for p in plan["proposals"].as_array().into_iter().flatten() {
        println!("\n# {} s, {} s of it codegen ({:.0}%): {}", p["seconds"], p["codegen_seconds"],
            p["codegen_share"].as_f64().unwrap_or(0.0) * 100.0, plan["check_first"].as_str().unwrap_or(""));
        println!("{}", p["toml"].as_str().unwrap_or(""));
    }
    for k in plan["already_overridden"].as_array().into_iter().flatten() {
        println!("  kept: {} ({}, opt-level {})", k["crate"].as_str().unwrap_or("?"), k["why"].as_str().unwrap_or(""),
            k["opt_level"].as_str().unwrap_or("?"));
    }
    if plan["proposals"].as_array().is_some_and(Vec::is_empty) {
        println!("  no codegen-bound crate left to lower (≥ {} s of codegen)", plan["min_codegen_seconds"]);
    } else {
        println!("\nMeasure: {}", plan["measure"].as_array().into_iter().flatten()
            .filter_map(Value::as_str).collect::<Vec<_>>().join(" → "));
    }
    Ok(())
}

pub fn run(html: &Path, top: usize, json_mode: bool) -> Result<(), String> {
    let text = String::from_utf8_lossy(&crate::engine::read_capped(html)?).into_owned();
    let report = analyze(&unit_data(&text)?, top);
    if json_mode { println!("{report}"); return Ok(()); }
    println!("CRust 12.0 — Cargo timing report (read-only): {}", html.display());
    println!("{} units · {} s wall · {} s of compiler work · parallelism {}",
        report["units"], report["wall_seconds"], report["busy_seconds"], report["parallelism"]);
    for (mode, s) in report["by_mode"].as_object().into_iter().flatten() {
        println!("  {:<18} {:>5} units {:>9} s", mode, s["units"], s["seconds"]);
    }
    println!("Slowest crates:");
    for c in report["slowest_crates"].as_array().into_iter().flatten() {
        println!("  {:<44} {:>8} s", c["crate"].as_str().unwrap_or("?"), c["seconds"]);
    }
    let split = &report["front_and_back"];
    if split["crates"].as_u64().unwrap_or(0) > 0 {
        println!("Front end vs codegen ({} slow libraries: {} s before their metadata, {} s of codegen; {} not split):",
            split["crates"], split["front_end_seconds"], split["codegen_seconds"], split["unsplit"]);
        for c in split["slowest"].as_array().into_iter().flatten() {
            println!("  {:<44} {:>7} s = {:>6} front-end + {:>6} codegen  {}", c["crate"].as_str().unwrap_or("?"),
                c["seconds"], c["front_end_seconds"], c["codegen_seconds"], c["bound"].as_str().unwrap_or("?"));
        }
        for (bound, lever) in split["levers"].as_object().into_iter().flatten() {
            println!("  {bound}: {}", lever.as_str().unwrap_or(""));
        }
    }
    if let Some(last) = report["last_unit"].as_object() {
        println!("Last to finish (the serial tail): {} ({}), {} s",
            last["crate"].as_str().unwrap_or("?"), last["mode"].as_str().unwrap_or("?"), last["seconds"]);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_codegen_plan_lowers_only_what_is_still_at_full_optimisation() {
        use serde_json::json;
        let units = vec![
            json!({"name": "cli", "mode": "todo", "target": "", "duration": 260.0, "rmeta_time": 50.0}),
            json!({"name": "ops", "mode": "todo", "target": "", "duration": 250.0, "rmeta_time": 80.0}),
            json!({"name": "parse", "mode": "todo", "target": "", "duration": 300.0, "rmeta_time": 250.0}),
        ];
        let manifest = "[profile.release]\nopt-level = 2 # fast\n\n[profile.release.package.cli]\nopt-level = 1\n";
        let plan = super::codegen_plan(&units, manifest, "release", 60.0);
        assert_eq!(plan["profile_opt_level"], "2");
        let names: Vec<&str> = plan["proposals"].as_array().unwrap().iter().filter_map(|p| p["crate"].as_str()).collect();
        assert_eq!(names, ["ops"], "cli has its table, parse is front-end bound");
        assert_eq!(plan["proposals"][0]["toml"], "[profile.release.package.ops]\nopt-level = 1");
        assert_eq!(plan["already_overridden"][0]["opt_level"], "1");
        let low = super::codegen_plan(&units, "[profile.release]\nopt-level = 1\n", "release", 60.0);
        assert!(low["proposals"].as_array().unwrap().is_empty() && low["profile_already_low"] == true);
        let default = super::codegen_plan(&units, "", "release", 60.0);
        assert_eq!(default["profile_opt_level"], "3", "release's default");
    }

    #[test]
    fn slow_libraries_split_into_front_end_and_codegen() {
        use serde_json::json;
        let units = vec![
            json!({"name": "heavy-derive", "mode": "todo", "target": "", "duration": 100.0, "rmeta_time": 90.0}),
            json!({"name": "llvm-heavy", "mode": "todo", "target": "", "duration": 200.0, "rmeta_time": 50.0}),
            json!({"name": "whole", "mode": "todo", "target": "", "duration": 80.0, "rmeta_time": 80.0}),
            json!({"name": "tiny", "mode": "todo", "target": "", "duration": 5.0, "rmeta_time": 1.0}),
            json!({"name": "app", "mode": "todo", "target": " bin \"app\"", "duration": 90.0, "rmeta_time": 10.0}),
        ];
        let s = super::front_and_back(&units, 10);
        assert_eq!(s["crates"], 2);
        assert_eq!(s["unsplit"], 1, "metadata at the very end");
        assert_eq!(s["slowest"][0]["crate"], "llvm-heavy");
        assert_eq!(s["slowest"][0]["bound"], "codegen");
        assert_eq!(s["slowest"][1]["bound"], "front-end");
        assert_eq!(s["codegen_seconds"], 160.0);
    }

    use super::*;

    const HTML: &str = r#"<html><script>
const UNIT_DATA = [
  {"i": 0, "name": "serde", "version": "1.0.0", "mode": "todo", "target": "", "start": 0.0, "duration": 4.0,
   "unblocked_units": [], "unblocked_rmeta_units": []},
  {"i": 1, "name": "serde", "version": "1.0.0", "mode": "run-custom-build", "target": " build script", "start": 0.0,
   "duration": 1.0, "unblocked_units": [], "unblocked_rmeta_units": []},
  {"i": 2, "name": "app", "version": "0.1.0", "mode": "todo", "target": " bin \"app\"", "start": 4.0, "duration": 6.0,
   "peak_memory": 123456, "unblocked_units": [], "unblocked_rmeta_units": []}
];
const CONCURRENCY_DATA = [];
</script></html>"#;

    #[test]
    fn reads_units_and_finds_the_slow_ones() {
        let units = unit_data(HTML).unwrap();
        assert_eq!(units.len(), 3);
        let v = analyze(&units, 2);
        assert_eq!(v["wall_seconds"], 10.0);
        assert_eq!(v["busy_seconds"], 11.0);
        assert_eq!(v["slowest_units"][0]["crate"], "app");
        assert_eq!(v["slowest_crates"][1]["crate"], "serde");
        assert_eq!(v["slowest_crates"][1]["seconds"], 5.0);
        assert_eq!(v["by_mode"]["run-custom-build"]["units"], 1);
        assert_eq!(v["last_unit"]["crate"], "app");
        assert_eq!(v["peak_memory_bytes"], 123456);
    }

    #[test]
    fn a_page_without_the_block_is_an_error_not_a_guess() {
        assert!(unit_data("<html>nothing</html>").is_err());
        assert!(unit_data("const UNIT_DATA = [ {\"a\": 1}").is_err());
    }
}
