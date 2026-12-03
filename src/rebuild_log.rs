//! Read-only, best-effort interpretation of Cargo fingerprint diagnostic logs.
//! NOT a stable public Cargo API and NOT a recompilation proof.
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

const MAX_LOG_BYTES: u64 = 32 * 1024 * 1024;

fn category(line: &str) -> &'static str {
    if line.contains("rustc") || line.contains("toolchain") || line.contains("compiler") { "toolchain_or_compiler" }
    else if line.contains("build script") || line.contains("build-script") || line.contains("build_script") { "build_script" }
    else if line.contains("feature") || line.contains("cfg") { "features_or_cfg" }
    else if line.contains("rustflags") || line.contains("-c ") || line.contains("codegen") { "compiler_flags" }
    else if line.contains("env") { "environment" }
    else if line.contains("dep") { "dependency" }
    else if line.contains("profile") { "profile" }
    else if line.contains("mtime") || line.contains("source") || line.contains("file") { "source_or_file" }
    else { "unclassified" }
}

pub fn analyze(bytes: &[u8]) -> Value {
    // Do not export the original log lines; they can contain sensitive local paths.
    let source = String::from_utf8_lossy(bytes);
    let mut total_lines = 0u64;
    let mut fingerprint_lines = 0u64;
    let mut dirty_lines = 0u64;
    let mut fresh_lines = 0u64;
    let mut kinds: BTreeMap<String, u64> = BTreeMap::new();
    for line in source.lines() {
        total_lines += 1;
        let lower = line.to_ascii_lowercase();
        if !lower.contains("fingerprint") { continue; }
        fingerprint_lines += 1;
        let dirty = lower.contains("dirty") || lower.contains("stale") || lower.contains("mismatch");
        if dirty {
            dirty_lines += 1;
            // Only inspect text AFTER the word fingerprint; Cargo's own module
            // path often contains "compiler" and would otherwise bias every row.
            let reason = lower.split_once("fingerprint").map(|(_, rest)| rest).unwrap_or("");
            *kinds.entry(category(reason).to_string()).or_default() += 1;
        } else if lower.contains("fresh") || lower.contains("up-to-date") {
            fresh_lines += 1;
        }
    }
    json!({
        "schema_version": 10,
        "kind": "crust_cargo_rebuild_diagnostic_log",
        "total_lines": total_lines,
        "fingerprint_related_lines": fingerprint_lines,
        "possible_dirty_lines": dirty_lines,
        "possible_fresh_lines": fresh_lines,
        "dirty_line_categories": kinds,
        "raw_logs_exported": false,
        "note": "Best-effort heuristics over unstable diagnostic text; counts are log lines, NOT exact crate rebuild counts.",
        "suggested_command": "CARGO_LOG=cargo::compiler::fingerprint=info cargo build",
        "reuse_authorized": false
    })
}

pub fn run(path: &Path, as_json: bool) -> Result<(), String> {
    let meta = fs::metadata(path).map_err(|e| format!("Opening {}: {e}", path.display()))?;
    if !meta.is_file() || meta.len() > MAX_LOG_BYTES {
        return Err(format!("{} must be a regular log file not exceeding 32 MiB", path.display()));
    }
    let log = fs::read(path).map_err(|e| format!("Reading {}: {e}", path.display()))?;
    let report = analyze(&log);
    if as_json {
        println!("{}", serde_json::to_string_pretty(&report)
            .map_err(|e| format!("Serializing rebuild report: {e}"))?);
    } else {
        println!("CRust 10.0 — Cargo Rebuild Diagnostics");
        println!("Fingerprint log lines: {} | possible dirty lines: {} | possible fresh lines: {}",
            report["fingerprint_related_lines"], report["possible_dirty_lines"], report["possible_fresh_lines"]);
        if let Some(map) = report["dirty_line_categories"].as_object() {
            for (name, count) in map { println!("  {name}: {count}"); }
        }
        println!("Note: heuristic log-line counts; not verified crate rebuilds or safe reuse evidence.");
        println!("Raw log paths and messages are intentionally not included in this report.");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn categorizes_dependency_and_source() {
        let log = b"INFO cargo::compiler::fingerprint dirty: dependency changed\n\
                    INFO cargo::compiler::fingerprint dirty: source mtime\n\
                    INFO cargo::compiler::fingerprint fresh: already available\n";
        let r = analyze(log);
        assert_eq!(r["fingerprint_related_lines"], 3);
        assert_eq!(r["possible_dirty_lines"], 2);
        assert_eq!(r["possible_fresh_lines"], 1);
        assert_eq!(r["dirty_line_categories"]["dependency"], 1);
        assert!(r["dirty_line_categories"].get("toolchain_or_compiler").is_none());
    }
    #[test]
    fn ignores_regular_log_messages() {
        let r = analyze(b"INFO build complete\nERROR rustc warning\n");
        assert_eq!(r["fingerprint_related_lines"], 0);
        assert_eq!(r["possible_dirty_lines"], 0);
    }
    #[test]
    fn does_not_echo_log_paths() {
        let r = analyze(b"INFO fingerprint dirty: /home/alice/private/secret.rs source\n");
        assert!(!r.to_string().contains("/home/alice"));
        assert_eq!(r["raw_logs_exported"], false);
    }
    #[test]
    fn reports_unknown_patterns_conservatively() {
        let r = analyze(b"TRACE fingerprint unusual event\n");
        assert_eq!(r["possible_dirty_lines"], 0);
        assert_eq!(r["fingerprint_related_lines"], 1);
    }
}
