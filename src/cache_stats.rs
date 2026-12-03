//! CRust 12.0 — `cache-stats`: how well the shared compile cache (a `rustc-wrapper`) serves the builds, from its
//! own JSON statistics (`--show-stats --stats-format json`). Read-only. The reasons a compile is not cached
//! come from that cache's documentation (docs/ECOSYSTEM_LESSONS.md §2): incremental crates, crates the system
//! linker finishes (bin, dylib, cdylib, proc-macro), and odd argument shapes.
use serde_json::{json, Value};
use std::path::Path;
use std::process::Command;

pub fn load(saved: Option<&Path>, tool: &str) -> Result<Value, String> {
    let bytes = match saved {
        Some(path) => crate::engine::read_capped(path)?,
        None => {
            let out = Command::new(tool).args(["--show-stats", "--stats-format", "json"]).output()
                .map_err(|e| format!("Unable to run {tool}: {e}"))?;
            if !out.status.success() {
                return Err(format!("{tool} --show-stats failed: {}", String::from_utf8_lossy(&out.stderr)));
            }
            out.stdout
        }
    };
    serde_json::from_slice(&bytes).map_err(|e| format!("cache statistics are not JSON: {e}"))
}

fn sum(v: &Value) -> u64 {
    v.as_object().map_or(0, |o| o.values().filter_map(Value::as_u64).sum())
}

pub fn analyze(doc: &Value) -> Value {
    let s = &doc["stats"];
    let hits = sum(&s["cache_hits"]["counts"]);
    let misses = sum(&s["cache_misses"]["counts"]);
    let rust_hits = s["cache_hits"]["counts"]["Rust"].as_u64().unwrap_or(0);
    let rust_misses = s["cache_misses"]["counts"]["Rust"].as_u64().unwrap_or(0);
    let not_cached = s["not_cached"].as_object().cloned().unwrap_or_default();
    let not_cached_total: u64 = not_cached.values().filter_map(Value::as_u64).sum();
    let size = doc["cache_size"].as_u64().unwrap_or(0);
    let max = doc["max_cache_size"].as_u64().unwrap_or(0);
    let mut hints = Vec::<String>::new();
    let incremental = not_cached.get("incremental").and_then(Value::as_u64).unwrap_or(0);
    if incremental > 0 {
        hints.push(format!("{incremental} compiles were incremental, which the cache never stores: a profile with \
            `incremental = true` (the engine's release profile) keeps its workspace crates out of the cache. Turning \
            it off makes them cacheable; keeping it keeps rustc's own reuse. Newer cache versions can also store \
            them on request (SCCACHE_ALLOW_INCREMENTAL=cache)."));
    }
    let crate_type = not_cached.get("crate-type").and_then(Value::as_u64).unwrap_or(0);
    if crate_type > 0 {
        hints.push(format!("{crate_type} compiles were binaries, dylibs or proc-macros: the system linker finishes \
            them, so no cache can serve them. A faster linker is what shortens these."));
    }
    if max > 0 && size * 100 >= max * 95 {
        hints.push(format!("The cache is {}% full ({:.1} of {:.1} GiB): old entries are being evicted, so later \
            builds miss what earlier ones stored. A larger cap or a second, larger level helps.",
            size * 100 / max, size as f64 / 1073741824.0, max as f64 / 1073741824.0));
    }
    let rate = |h: u64, m: u64| if h + m > 0 { ((h as f64) * 1000.0 / ((h + m) as f64)).round() / 10.0 } else { 0.0 };
    json!({
        "schema_version": 12, "kind": "cache_stats",
        "location": doc["cache_location"], "version": doc["version"],
        "compile_requests": s["compile_requests"], "hits": hits, "misses": misses,
        "hit_rate_percent": rate(hits, misses),
        "rust_hits": rust_hits, "rust_misses": rust_misses, "rust_hit_rate_percent": rate(rust_hits, rust_misses),
        "not_cached_total": not_cached_total, "not_cached": not_cached,
        "cache_size_bytes": size, "max_cache_size_bytes": max,
        "hints": hints,
    })
}

pub fn run(saved: Option<&Path>, tool: &str, json_mode: bool) -> Result<(), String> {
    let v = analyze(&load(saved, tool)?);
    if json_mode { println!("{v}"); return Ok(()); }
    println!("CRust 12.0 — Compile cache ({}), read-only", v["location"].as_str().unwrap_or("?"));
    println!("Rust: {} hits, {} misses ({}% hit) · all languages {}% · not cached: {}",
        v["rust_hits"], v["rust_misses"], v["rust_hit_rate_percent"], v["hit_rate_percent"], v["not_cached_total"]);
    for (reason, n) in v["not_cached"].as_object().into_iter().flatten() {
        println!("  not cached, {reason}: {n}");
    }
    for hint in v["hints"].as_array().into_iter().flatten().filter_map(Value::as_str) {
        println!("  hint: {hint}");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc() -> Value {
        json!({"stats": {"compile_requests": 100,
            "cache_hits": {"counts": {"Rust": 60, "C/C++": 20}}, "cache_misses": {"counts": {"Rust": 20}},
            "not_cached": {"incremental": 7, "crate-type": 3}},
            "cache_location": "Local disk", "cache_size": 990, "max_cache_size": 1000, "version": "x"})
    }

    #[test]
    fn rates_reasons_and_hints() {
        let v = analyze(&doc());
        assert_eq!(v["rust_hit_rate_percent"], 75.0);
        assert_eq!(v["hit_rate_percent"], 80.0);
        assert_eq!(v["not_cached_total"], 10);
        let hints: Vec<&str> = v["hints"].as_array().unwrap().iter().filter_map(Value::as_str).collect();
        assert_eq!(hints.len(), 3);
        assert!(hints[0].contains("incremental") && hints[1].contains("linker") && hints[2].contains("99% full"));
    }

    #[test]
    fn an_empty_cache_gives_no_hints_and_no_division_by_zero() {
        let v = analyze(&json!({"stats": {}, "cache_size": 0, "max_cache_size": 0}));
        assert_eq!(v["hit_rate_percent"], 0.0);
        assert_eq!(v["hints"], json!([]));
    }
}
