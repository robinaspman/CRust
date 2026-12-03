//! `cargo crust backtest`: how far `predict --timings` would have been off on builds that already ran.
//!
//! Each `cargo build --timings` report in a folder is replayed in order: its own crates, timed from the medians of
//! every report before it, each crate from its own newest timings (`engine::median_units_per_crate`, as `predict`), placed by the same rules
//! (`engine::crate_times`: a pipelined dependent waits for the crate's metadata, any other for its finish), against
//! the build's real wall time. The edges come from the report itself: Cargo writes, per unit, the units it unblocked
//! (`unblocked_units`) and the ones it unblocked early through pipelining (`unblocked_rmeta_units`), so the replay
//! needs no `cargo metadata` and works on any report folder. The old model (whole crates along the longest chain) is
//! measured beside it, so every change to the timing model can be judged on real builds (CRust 23.7: engine median
//! error 54% → 24% over 14 builds).

use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use crate::{engine, timings};

/// Reports shorter than this are skipped: a few-second build says nothing about the model.
const MIN_REAL_SECONDS: f64 = 30.0;

struct Edges {
    deps: BTreeMap<String, BTreeSet<String>>,
    pipelined: BTreeSet<(String, String)>, // (dependency, dependent) through the dependency's metadata
}

fn edges(units: &[Value]) -> Edges {
    let name_of: BTreeMap<u64, String> = units.iter()
        .filter_map(|u| Some((u["i"].as_u64()?, u["name"].as_str()?.to_string())))
        .collect();
    let mut deps: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut pipelined = BTreeSet::new();
    for unit in units {
        let Some(from) = unit["name"].as_str() else { continue };
        for (key, early) in [("unblocked_units", false), ("unblocked_rmeta_units", true)] {
            for j in unit[key].as_array().into_iter().flatten().filter_map(Value::as_u64) {
                let Some(to) = name_of.get(&j) else { continue };
                if to == from { continue; }
                deps.entry(to.clone()).or_default().insert(from.to_string());
                if early { pipelined.insert((from.to_string(), to.clone())); }
            }
        }
    }
    Edges { deps, pipelined }
}

/// (pipelined estimate, old whole-crate estimate) for one build's crates with the given times.
fn estimate(names: &BTreeSet<String>, e: &Edges, times: &BTreeMap<String, (f64, f64)>) -> (f64, f64) {
    let full = |n: &str| times.get(n).map_or(0.0, |t| t.0);
    let meta = |n: &str| times.get(n).map_or(0.0, |t| t.1);
    // iterative depth-first placement (a report's edges form a DAG; a malformed cycle counts as no wait)
    let mut placed: BTreeMap<String, (f64, f64)> = BTreeMap::new();
    let mut whole: BTreeMap<String, f64> = BTreeMap::new();
    for root in names {
        let mut stack: Vec<(String, bool)> = vec![(root.clone(), false)];
        let mut open: BTreeSet<String> = BTreeSet::new();
        while let Some((n, ready)) = stack.pop() {
            if placed.contains_key(&n) { continue; }
            let deps: Vec<String> = e.deps.get(&n).into_iter().flatten().filter(|d| names.contains(*d)).cloned().collect();
            if !ready {
                open.insert(n.clone());
                stack.push((n.clone(), true));
                for d in &deps {
                    if !placed.contains_key(d) && !open.contains(d) { stack.push((d.clone(), false)); }
                }
                continue;
            }
            let mut start: f64 = 0.0;
            let mut chain: f64 = 0.0;
            for d in &deps {
                let (ds, df) = placed.get(d).copied().unwrap_or((0.0, 0.0));
                let at = if e.pipelined.contains(&(d.clone(), n.clone())) { ds + meta(d) } else { df };
                start = start.max(at);
                chain = chain.max(whole.get(d).copied().unwrap_or(0.0));
            }
            placed.insert(n.clone(), (start, start + full(&n)));
            whole.insert(n.clone(), chain + full(&n));
        }
    }
    let new = placed.values().map(|p| p.1).fold(0.0, f64::max);
    let old = whole.values().copied().fold(0.0, f64::max);
    (new, old)
}

/// Replays `reports` (oldest first, each `(label, units)`) with a median window of `window` earlier reports.
pub fn replay(reports: &[(String, Vec<Value>)], window: usize) -> Value {
    let mut rows = Vec::new();
    for (i, (label, units)) in reports.iter().enumerate() {
        if i == 0 { continue; }
        let real = units.iter()
            .filter_map(|u| Some(u["start"].as_f64()? + u["duration"].as_f64()?))
            .fold(0.0, f64::max);
        if real < MIN_REAL_SECONDS { continue; }
        // every earlier report, each crate timed from its own newest `window` timings (as predict does)
        let before: Vec<Vec<Value>> = reports[..i].iter().map(|r| r.1.clone()).collect();
        let times = engine::crate_times(&engine::median_units_per_crate(&before, window));
        let names: BTreeSet<String> = units.iter().filter_map(|u| u["name"].as_str().map(str::to_string)).collect();
        let (new, old) = estimate(&names, &edges(units), &times);
        let err = |x: f64| ((x - real) / real * 1000.0).round() / 1000.0;
        rows.push(json!({
            "build": label, "crates": names.len(), "real_seconds": (real * 10.0).round() / 10.0,
            "pipelined_seconds": (new * 10.0).round() / 10.0, "pipelined_error": err(new),
            "unpipelined_seconds": (old * 10.0).round() / 10.0, "unpipelined_error": err(old),
        }));
    }
    let median_abs = |key: &str| {
        let mut v: Vec<f64> = rows.iter().filter_map(|r| r[key].as_f64()).map(f64::abs).collect();
        v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        match v.len() {
            0 => Value::Null,
            n if n % 2 == 1 => json!(v[n / 2]),
            n => json!((v[n / 2 - 1] + v[n / 2]) / 2.0),
        }
    };
    json!({
        "window": window,
        "builds": rows.len(),
        "median_abs_error": {"pipelined": median_abs("pipelined_error"), "unpipelined": median_abs("unpipelined_error")},
        "rows": rows,
    })
}

pub fn run(dir: &Path, window: usize, last: usize, json_mode: bool) -> Result<(), String> {
    let mut files: Vec<_> = std::fs::read_dir(dir)
        .map_err(|e| format!("{}: {e}", dir.display()))?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.file_name().and_then(|n| n.to_str())
            .is_some_and(|n| n.starts_with("cargo-timing-") && n.ends_with(".html")))
        .collect();
    files.sort(); // Cargo names them by UTC time: name order is time order
    let mut reports = Vec::new();
    for path in &files {
        let text = String::from_utf8_lossy(&engine::read_capped(path)?).into_owned();
        if let Ok(units) = timings::unit_data(&text) {
            let label: String = path.file_stem().and_then(|s| s.to_str()).unwrap_or("?").trim_start_matches("cargo-timing-").chars().take(15).collect();
            reports.push((label, units));
        }
    }
    if reports.len() < 2 {
        return Err(format!("{}: fewer than two timing reports (cargo build --timings writes them)", dir.display()));
    }
    let mut out = replay(&reports, window.max(1));
    if let Some(rows) = out["rows"].as_array_mut() {
        let skip = rows.len().saturating_sub(last);
        rows.drain(..skip);
    }
    if json_mode {
        println!("{}", serde_json::to_string_pretty(&out).map_err(|e| e.to_string())?);
        return Ok(());
    }
    let pct = |v: &Value| v.as_f64().map_or("?".to_string(), |x| format!("{:+.0}%", x * 100.0));
    println!("Rebuild-time backtest: {} build(s) in {}, medians of the {} report(s) before each",
             out["builds"], dir.display(), out["window"]);
    println!("  {:<24} {:>6} {:>8} {:>18} {:>18}", "build", "crates", "real", "pipelined", "unpipelined (old)");
    for r in out["rows"].as_array().into_iter().flatten() {
        let m = |k: &str| r[k].as_f64().map_or("?".to_string(), |s| format!("{:.1}m", s / 60.0));
        println!("  {:<24} {:>6} {:>8} {:>10} ({:>5}) {:>10} ({:>5})", r["build"].as_str().unwrap_or("?"), r["crates"],
                 m("real_seconds"), m("pipelined_seconds"), pct(&r["pipelined_error"]),
                 m("unpipelined_seconds"), pct(&r["unpipelined_error"]));
    }
    let abs = |v: &Value| v.as_f64().map_or("?".to_string(), |x| format!("{:.0}%", x * 100.0));
    println!("  median |error| over all {} builds: pipelined {}, unpipelined {}", out["builds"],
             abs(&out["median_abs_error"]["pipelined"]), abs(&out["median_abs_error"]["unpipelined"]));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn report(lib1: f64) -> Vec<Value> {
        // lib1 (metadata at 40%) unblocks lib2 early and app late; lib2 unblocks app
        vec![
            json!({"i": 0, "name": "lib1", "mode": "todo", "target": "", "start": 0.0, "duration": lib1,
                   "rmeta_time": lib1 * 0.4, "unblocked_units": [2], "unblocked_rmeta_units": [1]}),
            json!({"i": 1, "name": "lib2", "mode": "todo", "target": "", "start": lib1 * 0.4, "duration": 50.0,
                   "rmeta_time": 20.0, "unblocked_units": [2], "unblocked_rmeta_units": []}),
            json!({"i": 2, "name": "app", "mode": "todo", "target": " bin \"app\"", "start": lib1,
                   "duration": 10.0, "unblocked_units": [], "unblocked_rmeta_units": []}),
        ]
    }

    #[test]
    fn a_replay_places_crates_as_cargo_did() {
        let reports = vec![("a".to_string(), report(100.0)), ("b".to_string(), report(100.0))];
        let out = replay(&reports, 5);
        assert_eq!(out["builds"], 1, "the first report has nothing before it");
        let row = &out["rows"][0];
        assert_eq!(row["real_seconds"], 110.0);
        assert_eq!(row["pipelined_seconds"], 110.0, "lib2 starts at lib1's metadata; app links after both");
        assert_eq!(row["pipelined_error"], 0.0);
        assert_eq!(row["unpipelined_seconds"], 160.0, "lib1 + lib2 + app whole");
    }

    #[test]
    fn short_builds_and_unknown_crates_do_not_break_it() {
        let tiny = vec![json!({"i": 0, "name": "x", "mode": "todo", "target": "", "start": 0.0, "duration": 2.0})];
        let reports = vec![("a".to_string(), report(100.0)), ("b".to_string(), tiny)];
        assert_eq!(replay(&reports, 5)["builds"], 0, "a 2-second build is skipped");
        let cyc = vec![
            json!({"i": 0, "name": "p", "mode": "todo", "target": "", "start": 0.0, "duration": 40.0, "unblocked_units": [1]}),
            json!({"i": 1, "name": "q", "mode": "todo", "target": "", "start": 40.0, "duration": 40.0, "unblocked_units": [0]}),
        ];
        let reports = vec![("a".to_string(), report(100.0)), ("b".to_string(), cyc)];
        let row = &replay(&reports, 5)["rows"][0];
        assert_eq!(row["pipelined_seconds"], 0.0, "crates no earlier report timed count as 0, a cycle ends");
    }
}
