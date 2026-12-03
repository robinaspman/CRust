//! Non-destructive build-storage planning. Estimates are NOT safe deletion candidates.
use crate::scan::Report;
use crate::util::{format_size, json_escape, GIB};

#[derive(Debug, Clone)]
pub struct Advice {
    pub name: &'static str,
    pub affected_bytes: u64,
    pub explanation: &'static str,
    pub caveat: &'static str,
}

pub struct Plan {
    pub budget_gib: f64,
    pub total_bytes: u64,
    pub overage_bytes: u64,
    pub unreadable_entries: u64,
    pub advice: Vec<Advice>,
}

/// Returns independent diagnostic categories. Never sum them as recoverable savings.
pub fn plan(report: &Report, budget_gib: f64) -> Plan {
    let target_bytes = budget_gib * GIB;
    let overage_bytes = if report.logical_bytes as f64 > target_bytes {
        (report.logical_bytes as f64 - target_bytes).ceil().min(u64::MAX as f64) as u64
    } else { 0 };
    let mut advice = Vec::new();
    let recommendations = [
        ("incremental", "Incremental compilation cache", "Inspect incremental build storage; disabling incremental compilation can reduce space but may slow rebuilds."),
        ("dependency_artifacts", "Dependency build outputs", "Investigate repeated configurations, features, toolchains and profiles before changing caches."),
        ("build_scripts", "Build-script artifacts", "Large generated outputs or repeated build-script results may merit deeper profiling."),
        ("documentation", "Generated documentation", "Documentation may be disposable if you explicitly regenerate it later using Cargo."),
        ("fingerprints", "Fingerprint bookkeeping", "Fingerprints are essential to correct invalidation; never delete individual fingerprint files manually."),
        ("other", "Unclassified artifacts", "Inspect largest files; the Cargo layout changes and path-based classification is heuristic."),
    ];
    for (key, name, explanation) in recommendations {
        let bytes = report.by_type.get(key).copied().unwrap_or(0);
        if bytes == 0 { continue; }
        advice.push(Advice { name, affected_bytes: bytes, explanation,
            caveat: "Affected bytes are NOT proven reclaimable. No deletion, linking or compression is performed." });
    }
    advice.sort_by(|a,b| b.affected_bytes.cmp(&a.affected_bytes).then(a.name.cmp(b.name)));
    Plan { budget_gib, total_bytes: report.logical_bytes, overage_bytes,
        unreadable_entries: report.unreadable_entries, advice }
}

pub fn render_text(p: &Plan) {
    println!("CRust 4.0 — Storage Budget Advisor (read-only)");
    println!("Measured logical bytes: {} | Budget: {:.2} GiB", format_size(p.total_bytes), p.budget_gib);
    if p.overage_bytes > 0 { println!("Over budget by approximately {}", format_size(p.overage_bytes)); }
    else { println!("Within budget; this does not establish whether the next build will fit."); }
    println!("\nStorage hot spots and possible investigations:");
    for a in &p.advice {
        println!("  {} — {}\n    {}\n    caveat: {}", format_size(a.affected_bytes), a.name, a.explanation, a.caveat);
    }
    if p.advice.is_empty() { println!("  No categorized artifacts found."); }
    if p.unreadable_entries > 0 { println!("WARNING: {} unreadable entries: numbers may be underestimated.", p.unreadable_entries); }
    println!("IMPORTANT: These categories are diagnostic. Do not add them up as safe reclaimed space.");
    println!("To remove build caches, follow Cargo-supported cleanup procedures when the build is idle.");
}

pub fn render_json(p: &Plan) {
    let items = p.advice.iter().map(|a| format!(
        "{{\"name\":\"{}\",\"affected_bytes\":{},\"explanation\":\"{}\",\"caveat\":\"{}\",\"reclaimable_bytes_verified\":null}}",
        json_escape(a.name), a.affected_bytes, json_escape(a.explanation), json_escape(a.caveat)
    )).collect::<Vec<_>>().join(",");
    println!("{{\"schema_version\":4,\"type\":\"plan\",\"budget_gib\":{},\"total_bytes\":{},\"overage_bytes\":{},\"unreadable_entries\":{},\"non_destructive\":true,\"advice\":[{}]}}",
        p.budget_gib, p.total_bytes, p.overage_bytes, p.unreadable_entries, items);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scan::{scan_tree, ScanOptions};
    use std::{env,fs};
    use std::time::{SystemTime,UNIX_EPOCH};

    #[test]
    fn plan_reports_affected_not_reclaimable_bytes() {
        let name = format!("crust-advisor-{}-{}", std::process::id(), SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos());
        let dir = env::temp_dir().join(name);
        fs::create_dir_all(dir.join("debug/incremental")).unwrap();
        fs::write(dir.join("debug/incremental/a"), [1u8; 100]).unwrap();
        fs::create_dir_all(dir.join("debug/deps")).unwrap();
        fs::write(dir.join("debug/deps/b"), [2u8; 50]).unwrap();
        let report = scan_tree(&dir, ScanOptions::default()).unwrap();
        let p = plan(&report, 0.0);
        assert_eq!(p.total_bytes, 150);
        assert_eq!(p.overage_bytes, 150);
        assert_eq!(p.advice.len(), 2);
        assert_eq!(p.advice[0].name, "Incremental compilation cache");
        assert_eq!(p.advice[0].affected_bytes, 100);
        assert_eq!(plan(&report, 1.0).overage_bytes, 0);
        fs::remove_dir_all(dir).unwrap();
    }
}
