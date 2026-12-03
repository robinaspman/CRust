//! CRust 8.0 — controlled change-sensitivity matrix.
//!
//! Each scenario is built in a separate, freshly created, CRust-owned workspace
//! and Cargo output directory. This is observational: rustc/Cargo retain full
//! authority over correctness and invalidation; no artifacts are hot-swapped.
use crate::trial::{self, Scenario};
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::fmt::Write as FmtWrite;
use std::fs::{self, OpenOptions};
use std::io::Write as IoWrite;
use std::path::{Path, PathBuf};
use std::process::Command;

pub struct Config {
    pub output: PathBuf,
    pub operation: String,
    pub scenarios: Vec<Scenario>,
    pub json: bool,
}

pub fn parse_scenarios(raw: &str) -> Result<Vec<Scenario>, String> {
    if raw == "all" { return Ok(Scenario::ALL.to_vec()); }
    let mut selected = Vec::new();
    let mut seen = BTreeSet::new();
    for id in raw.split(',') {
        let scenario = Scenario::parse(id).ok_or_else(|| format!(
            "Unknown scenario '{id}'. Expected all or a comma-separated subset of: {}",
            Scenario::ALL.iter().map(|s| s.id()).collect::<Vec<_>>().join(",")
        ))?;
        if !seen.insert(id) { return Err(format!("Duplicate scenario '{id}'")); }
        selected.push(scenario);
    }
    if selected.is_empty() { return Err("Select at least one scenario".into()); }
    Ok(selected)
}

fn save_new(path: &Path, data: &[u8]) -> Result<(), String> {
    let mut file = OpenOptions::new().write(true).create_new(true).open(path)
        .map_err(|e| format!("Refusing to overwrite {}: {e}", path.display()))?;
    file.write_all(data).map_err(|e| format!("Writing {}: {e}", path.display()))?;
    file.sync_all().map_err(|e| format!("Syncing {}: {e}", path.display()))
}

fn tool_version(command: &str, verbose: bool) -> String {
    let mut process = Command::new(command);
    process.arg(if verbose { "-Vv" } else { "--version" });
    match process.output() {
        Ok(result) if result.status.success() =>
            String::from_utf8_lossy(&result.stdout).trim().to_string(),
        Ok(result) => format!("{} exited with {}", command, result.status),
        Err(err) => format!("{} unavailable: {}", command, err),
    }
}

pub fn execute(cfg: &Config) -> Result<Value, String> {
    // Validate BEFORE creating the output directory so bad input is side-effect-free.
    if cfg.operation != "build" && cfg.operation != "check" {
        return Err("matrix --operation must be build or check".into());
    }
    if cfg.scenarios.is_empty() || cfg.scenarios.len() > Scenario::ALL.len() {
        return Err("matrix requires 1..5 scenarios".into());
    }
    let mut unique = BTreeSet::new();
    for scenario in &cfg.scenarios {
        if !unique.insert(scenario.id()) { return Err("matrix scenarios must be unique".into()); }
    }
    // Refuse existing directory, file and symlink; never use rm -rf or cargo clean.
    fs::create_dir(&cfg.output).map_err(|e| format!("matrix --output must be a NEW directory: {e}"))?;
    let root = fs::canonicalize(&cfg.output)
        .map_err(|e| format!("Canonicalizing matrix directory: {e}"))?;
    let rustc_version = tool_version("rustc", true);
    let cargo_version = tool_version("cargo", false);
    let mut results = Vec::new();
    for scenario in &cfg.scenarios {
        let case_cfg = trial::Config {
            output: root.join(scenario.id()),
            operation: cfg.operation.clone(),
            json: true,
        };
        // If Cargo fails, preserve the experiment outputs for inspection.
        // Do not generate a misleading 'success' report.
        let result = trial::execute_case(&case_cfg, *scenario)
            .map_err(|e| format!("Scenario '{}' failed: {e}. Partial results retained at {}",
                scenario.id(), root.display()))?;
        results.push(result);
    }
    let mut markdown = String::new();
    writeln!(&mut markdown, "# CRust 9.0 — Compilation Compatibility Experiment").unwrap();
    writeln!(&mut markdown, "\nOperation: `{}` (Cargo decides all rebuilds, offline and locked).", cfg.operation).unwrap();
    writeln!(&mut markdown, "\nToolchain: `cargo {}`; Rust compiler: `rustc {}`", cargo_version, rustc_version.replace('\n', "; ")).unwrap();
    writeln!(&mut markdown, "\n| Controlled edit | Cold ms | Warm ms | Edited ms | Rebuilt artifacts after edit | Cache MiB after edit |\n|---|---:|---:|---:|---:|---:|").unwrap();
    for result in &results {
        let [cold, warm, edited] = result.phases.as_slice() else {
            return Err("Internal error: scenario did not yield three build phases".into());
        };
        writeln!(&mut markdown, "| `{}` | {} | {} | {} | {} | {:.2} |",
            result.scenario.id(), cold.elapsed_ms, warm.elapsed_ms, edited.elapsed_ms,
            edited.rebuilt_artifacts, edited.logical_bytes as f64 / (1024.0 * 1024.0)).unwrap();
    }
    writeln!(&mut markdown, "\n## What each case measures\n").unwrap();
    for result in &results {
        writeln!(&mut markdown, "- **{}:** {}. Dependency candidates: {}. Rebuilt within closure: {}; outside closure: {}.",
            result.scenario.id(), result.scenario.edit_description(),
            result.graph.potentially_affected.len(),
            if result.rebuilt_in_closure.is_empty() {"(none)".into()} else {result.rebuilt_in_closure.join(", ")},
            if result.rebuilt_outside_closure.is_empty() {"(none)".into()} else {result.rebuilt_outside_closure.join(", ")}
        ).unwrap();
    }
    markdown.push_str("\n## New in 8.0 — Compiler artifact changes (exact byte comparisons)\n\n");
    markdown.push_str("| Scenario | Byte-identical files | Modified | Added | Removed | Not verified |\n|---|---:|---:|---:|---:|---:|\n");
    for result in &results {
        let e = &result.artifact_evidence;
        writeln!(&mut markdown, "| `{}` | {} | {} | {} | {} | {} |", result.scenario.id(),
            e.identical, e.modified, e.added, e.removed, e.unverified).unwrap();
    }
    markdown.push_str("\nOnly compiler artifacts with recognized extensions (.rmeta/.rlib/.o/.obj/.bc/.a/.so/.dylib/.dll/.exe/.wasm) are compared. Baselines are copied into bounded, CRust-owned evidence directories.\n");
    markdown.push_str("\n## New in 9.0 — Cargo's internal fingerprint records\n\n");
    markdown.push_str("| Scenario | Identical fingerprints | Modified | Added | Removed | Unverified |\n|---|---:|---:|---:|---:|---:|\n");
    for result in &results {
        let f = &result.fingerprint_evidence;
        writeln!(&mut markdown,"| `{}` | {} | {} | {} | {} | {} |",
            result.scenario.id(),f.identical,f.modified,f.added,f.removed,f.unverified).unwrap();
    }
    markdown.push_str("\nPer-scenario `fingerprint-evidence/report.json` and `report.md` identify changed internal cache records and, when parseable, the top-level JSON fields that changed. These do not identify Rust API changes or prove safe reuse.\n");
    markdown.push_str("\n## Interpretation and limitations\n\n");
    markdown.push_str("- This is a **rebuild sensitivity experiment**, not an API/ABI compatibility verifier.\n");
    markdown.push_str("- A byte-identical compiler artifact does NOT prove that its public interface or ABI can be reused safely; Cargo/rustc retain all authority.\n");
    markdown.push_str("- Snapshot capture uses a 128 MiB limit per scenario, and reports files not captured as unverified.\n");
    markdown.push_str("- Compiler-generated artifacts are opaque and can embed unrelated version/build data; differences do not necessarily imply semantic changes.\n");
    markdown.push_str("- A matching public signature does **not** imply safe binary reuse (inline code, generics, constants, linkage, compiler options and code generation may matter).\n");
    markdown.push_str("- Every scenario uses a separately created fixture and Cargo target directory. Cargo chooses every rebuild.\n");
    markdown.push_str("- Cold/warm builds measure wall time and cache size. They are **not** compile speedups from CRust.\n");
    markdown.push_str("- Rebuilt artifact counts come from Cargo JSON events; a package may produce multiple artifacts.\n");
    markdown.push_str("- Single-run timings are noisy; repeat experiments, pin the toolchain and control system load before drawing performance conclusions.\n");
    markdown.push_str("- Cargo fingerprint records are internal and change across compiler/Cargo versions. Top-level JSON field deltas are diagnostic hints, NOT compiler-derived public-interface hashes.\n");
    markdown.push_str("- CRust has not changed rustc, Cargo fingerprints, metadata, or binaries. No cleanup is performed.\n");
    let values: Vec<Value> = results.iter().map(trial::as_json).collect();
    let report = json!({
        "schema_version":9,
        "kind":"crust_rebuild_compatibility_experiment",
        "operation":cfg.operation,
        "output":root.display().to_string(),
        "toolchain":{"cargo":cargo_version,"rustc_verbose":rustc_version},
        "scenarios":values,
        "validation":"Cargo controls rebuild correctness. Observed rebuilds are not proven redundant.",
        "warning":"Research only; exact compiler-artifact byte comparisons are not compiler public-interface hashes or a correctness guarantee. No binary compatibility certification, compiler patching, or recompilation skipping.",
    });
    let bytes = serde_json::to_vec_pretty(&report)
        .map_err(|e| format!("Serializing matrix result: {e}"))?;
    save_new(&root.join("report.json"), &bytes)?;
    save_new(&root.join("report.md"), markdown.as_bytes())?;
    Ok(report)
}

pub fn render(result: &Value, json_mode: bool) {
    if json_mode {
        println!("{result}");
    } else {
        println!("CRust 9.0 — Compiler Artifact + Fingerprint Matrix");
        println!("Saved JSON and Markdown reports in {}", result["output"].as_str().unwrap_or("(unknown)"));
        if let Some(cases) = result["scenarios"].as_array() {
            for case in cases {
                let scenario = case["scenario"].as_str().unwrap_or("unknown");
                let edited = &case["phases"][2];
                let ev = &case["artifact_evidence"];
                println!("  {:<22} | rebuilt {:>3} | byte-identical {:>3} | changed {:>3} | {}ms",
                    scenario, edited["rebuilt_artifacts"].as_u64().unwrap_or(0),
                    ev["byte_identical_files"].as_u64().unwrap_or(0),
                    ev["modified_files"].as_u64().unwrap_or(0),
                    edited["elapsed_ms"].as_str().unwrap_or("?"));
            }
        }
        println!("CAUTION: This only measures Cargo. It does NOT prove that any downstream compilation can safely be skipped.");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scenario_selection_is_complete_and_unique() {
        assert_eq!(parse_scenarios("all").unwrap().len(), 5);
        assert_eq!(parse_scenarios("public-const,private-equivalent").unwrap().len(), 2);
        assert!(parse_scenarios("public-const,public-const").is_err());
        assert!(parse_scenarios("").is_err());
        assert!(parse_scenarios("missing").is_err());
    }

    #[test]
    fn no_output_created_for_invalid_operation() {
        let path = std::env::temp_dir().join(format!("crust-v7-bad-input-{}", std::process::id()));
        let cfg = Config { output:path.clone(), operation:"run".into(), scenarios:Scenario::ALL.to_vec(), json:true };
        assert!(execute(&cfg).is_err());
        assert!(!path.exists());
    }

    #[test]
    fn existing_output_is_never_overwritten() {
        let path = std::env::temp_dir().join(format!("crust-v7-existing-{}", std::process::id()));
        fs::create_dir(&path).unwrap();
        fs::write(path.join("important.txt"), "preserve me").unwrap();
        let cfg = Config { output:path.clone(), operation:"check".into(), scenarios:vec![Scenario::PrivateEquivalent],json:true };
        assert!(execute(&cfg).is_err());
        assert_eq!(fs::read_to_string(path.join("important.txt")).unwrap(), "preserve me");
        fs::remove_dir_all(&path).unwrap();
    }
}
