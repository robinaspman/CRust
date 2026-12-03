//! CRust 12.0 — `problems`: the overall map of Rust's build problems (RUST_ECOSYSTEM_ATLAS.md §13, §5.1, restated in
//! data/rust_problems.json) with, for each, the CRust commands that measure it and — given a workspace — the live
//! evidence: measured, covered (CRust can measure it, no evidence yet) or open (nothing in CRust measures it yet).
//! Read-only, like every CRust command.
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

const MAP: &str = include_str!("../data/rust_problems.json");

pub fn map() -> Result<Value, String> {
    serde_json::from_str(MAP).map_err(|e| format!("built-in problem map is invalid: {e}"))
}

/// Bytes per file kind in a profile's `deps` folder (rmeta, rlib, so, d, o …), hard links once.
pub fn deps_kinds(deps: &Path) -> BTreeMap<String, u64> {
    let mut out = BTreeMap::new();
    let mut seen = std::collections::HashSet::new();
    let Ok(entries) = fs::read_dir(deps) else { return out };
    for e in entries.flatten() {
        let Ok(md) = fs::symlink_metadata(e.path()) else { continue };
        if !md.is_file() { continue; }
        #[cfg(unix)]
        let (bytes, id) = { use std::os::unix::fs::MetadataExt; (md.blocks() * 512, (md.dev(), md.ino())) };
        #[cfg(not(unix))]
        let (bytes, id) = (md.len(), (0u64, 0u64));
        if !seen.insert(id) && id != (0, 0) { continue; }
        let kind = e.path().extension().and_then(|x| x.to_str()).unwrap_or("(none)").to_string();
        *out.entry(kind).or_default() += bytes;
    }
    out
}

fn gib(b: u64) -> f64 { (b as f64 / 1073741824.0 * 10.0).round() / 10.0 }

pub struct Evidence {
    pub usage: Option<Value>,
    pub cache: Option<Value>,
    pub setup: Option<Value>,
    pub engine_map: Option<Value>,
    pub deps: BTreeMap<String, BTreeMap<String, u64>>, // profile -> kind -> bytes
    pub build_reports: usize,
    /// Build seconds of earlier successful builds (APIPlanner's receipts.jsonl, `--receipts`), oldest first.
    pub build_seconds: Vec<f64>,
    /// Cargo's timing report, analysed (`timings`), when the target holds one.
    pub timings: Option<Value>,
    /// `weak-spots` on the workspace (where rustc and cargo are weak, measured).
    pub weak_spots: Option<Value>,
}

/// Seconds of successful builds named `name` (or every build when empty) from a receipts JSON-lines file.
pub fn receipt_seconds(text: &str, name: &str) -> Vec<f64> {
    text.lines().filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .filter(|r| r["ok"] == true && (name.is_empty() || r["build"] == name))
        .filter_map(|r| r["seconds"].as_f64()).collect()
}

fn spread(xs: &[f64]) -> Option<String> {
    if xs.is_empty() { return None; }
    let mut s = xs.to_vec();
    s.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let median = s[s.len() / 2];
    Some(format!("{} successful builds: median {:.1} min, fastest {:.1}, slowest {:.1} (a spread of {:.0}×)",
        s.len(), median / 60.0, s[0] / 60.0, s[s.len() - 1] / 60.0, s[s.len() - 1] / s[0].max(1.0)))
}

fn evidence_for(key: &str, e: &Evidence) -> Option<String> {
    match key {
        "target" => e.usage.as_ref().map(|u| {
            let kinds: Vec<String> = u["by_kind"].as_object().into_iter().flatten()
                .map(|(k, b)| format!("{k} {:.1}", gib(b.as_u64().unwrap_or(0)))).collect();
            format!("{:.1} GiB on disk ({} GiB)", gib(u["bytes"].as_u64().unwrap_or(0)), kinds.join(", "))
        }),
        "builds" => {
            // the atlas asks for repeated builds and their dispersion, not one number
            let mut parts = Vec::new();
            if let Some(s) = spread(&e.build_seconds) { parts.push(s); }
            if e.build_reports > 0 { parts.push(format!("{} measured build report(s) under <target>/crust/", e.build_reports)); }
            (!parts.is_empty()).then(|| parts.join("; "))
        }
        weak if weak.starts_with("weak:") => e.weak_spots.as_ref().and_then(|w| {
            let id = &weak["weak:".len()..];
            let spot = w["spots"].as_array()?.iter().find(|s| s["id"] == id)?;
            let found = spot["found"].as_u64().unwrap_or(0);
            let first = spot["items"].as_array().and_then(|i| i.first()).map(|i| {
                i.as_object().into_iter().flatten().filter(|(k, _)| *k != "asked")
                    .map(|(k, x)| format!("{k} {}", x.as_str().map(str::to_string).unwrap_or_else(|| x.to_string())))
                    .collect::<Vec<_>>().join(", ")
            });
            Some(match first {
                Some(f) if found > 0 => format!("{found} found (first: {f}) · fix: {}", spot["fix"].as_str().unwrap_or("")),
                _ => format!("{found} found"),
            })
        }),
        "generics" => e.timings.as_ref().map(|t| {
            let slow: Vec<String> = t["slowest_crates"].as_array().into_iter().flatten().take(3)
                .map(|c| format!("{} {} s", c["crate"].as_str().unwrap_or("?"), c["seconds"])).collect();
            format!("slowest crates in the last timing report: {} (where instantiation weight usually sits)", slow.join(", "))
        }),
        "cache" => e.cache.as_ref().map(|c| format!("Rust {}% hit; {:.1} of {:.1} GiB used",
            c["rust_hit_rate_percent"], gib(c["cache_size_bytes"].as_u64().unwrap_or(0)),
            gib(c["max_cache_size_bytes"].as_u64().unwrap_or(0)))),
        "metadata" => {
            let rows: Vec<String> = e.deps.iter().filter_map(|(p, k)| {
                let (rmeta, rlib) = (k.get("rmeta").copied().unwrap_or(0), k.get("rlib").copied().unwrap_or(0));
                (rmeta + rlib > 0).then(|| format!("{p}: .rmeta {:.1} GiB beside .rlib {:.1} GiB ({}% of the pair)",
                    gib(rmeta), gib(rlib), rmeta * 100 / (rmeta + rlib).max(1)))
            }).collect();
            (!rows.is_empty()).then(|| rows.join("; "))
        }
        "duplicates" => e.engine_map.as_ref().and_then(|m| m["duplicate_versions"].as_array()).map(|d| {
            let ours = d.iter().filter(|x| !x["action"].as_str().unwrap_or("").starts_with("outside")).count();
            format!("{} crates in several versions, {ours} of them the workspace's own to align", d.len())
        }),
        "linker" => e.setup.as_ref().and_then(|s| s["findings"].as_array())
            .and_then(|f| f.iter().find(|x| x["area"] == "linker")).and_then(|f| f["text"].as_str().map(String::from)),
        "incremental" => e.usage.as_ref().map(|u| {
            let parts: Vec<String> = u["profiles"].as_object().into_iter().flatten()
                .filter_map(|(p, v)| v["parts"]["incremental"].as_u64().filter(|b| *b > 0).map(|b| format!("{p} {:.1} GiB", gib(b))))
                .collect();
            let uncached = e.cache.as_ref().and_then(|c| c["not_cached"]["incremental"].as_u64()).unwrap_or(0);
            format!("incremental data: {}; {uncached} compiles kept out of the compile cache as incremental", parts.join(", "))
        }),
        "debug" => e.usage.as_ref().and_then(|u| u["profiles"]["debug"]["bytes"].as_u64())
            .map(|b| format!("the debug/test profile holds {:.1} GiB", gib(b))),
        _ => None,
    }
}

pub fn report(map: &Value, e: Option<&Evidence>) -> Value {
    let mut rows = Vec::new();
    let mut counts = BTreeMap::<String, usize>::new();
    for p in map["problems"].as_array().into_iter().flatten() {
        let commands = p["crust"].as_array().cloned().unwrap_or_default();
        let live = e.and_then(|ev| p["evidence_key"].as_str().and_then(|k| evidence_for(k, ev)));
        let state = if live.is_some() { "measured" } else if commands.is_empty() { "open" } else { "covered" };
        *counts.entry(state.to_string()).or_default() += 1;
        let mut row: Map<String, Value> = p.as_object().cloned().unwrap_or_default();
        row.insert("state".into(), json!(state));
        row.insert("evidence".into(), json!(live));
        rows.push(Value::Object(row));
    }
    json!({"schema_version": 12, "kind": "rust_problem_map", "source": map["source"], "counts": counts,
           "problems": rows, "levers": map["levers"]})
}

pub fn render(v: &Value) {
    let c = &v["counts"];
    println!("CRust 12.0 — Rust build problems, mapped ({} measured, {} covered, {} open)",
        c["measured"].as_u64().unwrap_or(0), c["covered"].as_u64().unwrap_or(0), c["open"].as_u64().unwrap_or(0));
    for p in v["problems"].as_array().into_iter().flatten() {
        let cmds: Vec<&str> = p["crust"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
        println!("\n[{}] {} — {}  ({})", p["priority"].as_str().unwrap_or("?"), p["layer"].as_str().unwrap_or("?"),
            p["state"].as_str().unwrap_or("?"), if cmds.is_empty() { "no CRust command yet".to_string() } else { cmds.join(", ") });
        println!("   problem: {}", p["problem"].as_str().unwrap_or(""));
        if let Some(ev) = p["evidence"].as_str() { println!("   evidence: {ev}"); }
        println!("   next: {}  ·  risk: {}", p["first_experiment"].as_str().unwrap_or(""), p["risk"].as_str().unwrap_or(""));
    }
    println!("\nLevers (Cargo/rustc built-ins):");
    for l in v["levers"].as_array().into_iter().flatten() {
        println!("  {:<36} {}  [{}]", l["lever"].as_str().unwrap_or("?"), l["measures"].as_str().unwrap_or(""),
            l["crust"].as_str().unwrap_or("not in CRust"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_built_in_map_covers_the_atlas_priorities() {
        let m = map().unwrap();
        let ids: Vec<&str> = m["problems"].as_array().unwrap().iter().filter_map(|p| p["id"].as_str()).collect();
        assert_eq!(ids.len(), 23);
        for id in ["measurement", "incremental-cache", "metadata-duplication", "dependency-graph", "codegen-linker",
                   "unused-deps", "test-binaries", "doctest-binaries", "feature-churn", "build-order"] {
            assert!(ids.contains(&id), "{id}");
        }
        assert!(m["levers"].as_array().unwrap().len() >= 10);
    }

    #[test]
    fn without_evidence_problems_are_covered_or_open() {
        let v = report(&map().unwrap(), None);
        assert_eq!(v["counts"]["measured"], Value::Null);
        assert_eq!(v["counts"]["open"], 1); // bootstrap; the query engine has weak-spots' nightly levers now
        assert_eq!(v["counts"]["covered"], 22);
    }

    #[test]
    fn live_evidence_marks_problems_measured() {
        let mut deps = BTreeMap::new();
        deps.insert("release".to_string(), BTreeMap::from([("rmeta".to_string(), 1u64 << 30), ("rlib".to_string(), 3u64 << 30)]));
        let e = Evidence {
            usage: Some(json!({"bytes": 47u64 << 30, "by_kind": {"incremental": 30u64 << 30},
                "profiles": {"release": {"parts": {"incremental": 12u64 << 30}}, "debug": {"bytes": 26u64 << 30, "parts": {}}}})),
            cache: Some(json!({"rust_hit_rate_percent": 95.3, "cache_size_bytes": 3u64 << 30, "max_cache_size_bytes": 3u64 << 30,
                "not_cached": {"incremental": 500}})),
            setup: Some(json!({"findings": [{"area": "linker", "status": "ok", "text": "Links with mold"}]})),
            engine_map: Some(json!({"duplicate_versions": [{"action": "outside crates only"}, {"action": "align: …"}]})),
            deps, build_reports: 0,
            build_seconds: vec![360.0, 2869.0, 420.0],
            timings: Some(json!({"slowest_crates": [{"crate": "servo-script", "seconds": 410.0}]})),
            weak_spots: Some(json!({"spots": [
                {"id": "test-binaries", "found": 41, "fix": "one tests/it/main.rs",
                 "items": [{"crate": "macrocrawler-cli", "test_binaries": 12}]},
                {"id": "nightly-only", "found": 0, "fix": "nightly", "items": []}]})),
        };
        let v = report(&map().unwrap(), Some(&e));
        let by = |id: &str| v["problems"].as_array().unwrap().iter().find(|p| p["id"] == id).unwrap().clone();
        assert_eq!(by("incremental-cache")["state"], "measured");
        assert!(by("incremental-cache")["evidence"].as_str().unwrap().contains("500 compiles"));
        assert!(by("metadata-duplication")["evidence"].as_str().unwrap().contains("25% of the pair"));
        assert!(by("dependency-graph")["evidence"].as_str().unwrap().contains("1 of them"));
        assert!(by("baseline")["evidence"].as_str().unwrap().contains("3 successful builds: median 7.0 min"));
        assert!(by("generics-llvm")["evidence"].as_str().unwrap().contains("servo-script"));
        assert_eq!(by("query-engine")["state"], "measured");
        let tests = by("test-binaries")["evidence"].as_str().unwrap().to_string();
        assert!(tests.contains("41 found") && tests.contains("crate macrocrawler-cli") && tests.contains("tests/it/main.rs"), "{tests}");
    }
}
