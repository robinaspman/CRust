//! Isolated Cargo build benchmark: uses a new, dedicated output directory.
//! No deletion or changes to any pre-existing Cargo cache are performed.
use std::fs;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::Instant;
use crate::scan::{scan_tree, ScanOptions};
use crate::util::{format_size, json_escape};

pub struct Benchmark {
    pub manifest: PathBuf,
    pub output: PathBuf,
    pub runs: usize,
    pub operation: String,
    pub offline: bool,
}

pub struct Sample {
    pub iteration: usize,
    pub elapsed_ms: u128,
    pub logical_bytes: u64,
    pub allocated_bytes: Option<u64>,
}

pub fn execute(cfg: &Benchmark) -> Result<Vec<Sample>, String> {
    if !(1..=10).contains(&cfg.runs) { return Err("--runs must be between 1 and 10".into()); }
    if cfg.operation != "build" && cfg.operation != "check" { return Err("--operation must be build or check".into()); }
    let manifest = cfg.manifest.canonicalize().map_err(|e| format!("Cannot find manifest: {e}"))?;
    if !manifest.is_file() || manifest.file_name().and_then(|n| n.to_str()) != Some("Cargo.toml") {
        return Err("--manifest must point to an existing Cargo.toml".into());
    }
    // Reject existing paths, including symlinks; never repurpose or clean an old build tree.
    fs::create_dir(&cfg.output).map_err(|e| format!("Output directory must NOT already exist: {e}"))?;
    let isolated = cfg.output.canonicalize().map_err(|e| e.to_string())?;
    let mut samples = Vec::new();
    for iteration in 1..=cfg.runs {
        let mut cargo = Command::new("cargo");
        cargo.arg(&cfg.operation).arg("--manifest-path").arg(&manifest);
        if cfg.offline { cargo.arg("--offline"); }
        // Force both Cargo layouts into this new directory, including Rust 1.100+.
        cargo.env("CARGO_TARGET_DIR", &isolated)
            .env("CARGO_BUILD_BUILD_DIR", &isolated)
            .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::inherit());
        let started = Instant::now();
        let status = cargo.status().map_err(|e| format!("Cannot launch cargo (install Rust toolchain): {e}"))?;
        let elapsed_ms = started.elapsed().as_millis();
        if !status.success() {
            return Err(format!("cargo {} failed on run {} with status {}; isolated output retained at {}",
                cfg.operation, iteration, status, isolated.display()));
        }
        let report = scan_tree(&isolated, ScanOptions::default())?;
        if report.unreadable_entries > 0 {
            return Err(format!("Bench measurements incomplete: {} unreadable entries", report.unreadable_entries));
        }
        samples.push(Sample { iteration, elapsed_ms,
            logical_bytes: report.logical_bytes, allocated_bytes: report.allocated_bytes });
    }
    Ok(samples)
}

pub fn render_text(output: &std::path::Path, samples: &[Sample]) {
    println!("CRust 4.0 — Isolated Cargo Benchmark");
    println!("Output directory: {} (retained for inspection)", output.display());
    for s in samples {
        println!("  Run {}: {} ms | logical {} | allocated estimate {}",
            s.iteration, s.elapsed_ms, format_size(s.logical_bytes),
            s.allocated_bytes.map(format_size).unwrap_or_else(|| "unavailable".into()));
    }
    println!("Run 1 uses a new build directory; subsequent runs reuse its results. This does not measure peak temporary storage or CPU/RAM.");
    println!("No existing target directory was deleted or altered by CRust; Cargo build scripts may execute user-project code.");
}

pub fn render_json(output: &std::path::Path, samples: &[Sample]) {
    let entries = samples.iter().map(|s| format!(
        "{{\"iteration\":{},\"elapsed_ms\":{},\"logical_bytes\":{},\"allocated_bytes\":{}}}",
        s.iteration, s.elapsed_ms, s.logical_bytes,
        s.allocated_bytes.map_or_else(|| "null".into(), |n| n.to_string())
    )).collect::<Vec<_>>().join(",");
    println!("{{\"schema_version\":4,\"type\":\"cargo_benchmark\",\"output\":\"{}\",\"existing_cache_reused\":false,\"samples\":[{}]}}",
        json_escape(&output.display().to_string()), entries);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn refuse_missing_manifest_without_creating_output() {
        let output = std::env::temp_dir().join(format!("crust-should-not-create-{}", std::process::id()));
        let manifest = PathBuf::from("this-should-not-exist/Cargo.toml");
        assert!(execute(&Benchmark {manifest,output:output.clone(),runs:2,operation:"build".into(),offline:true}).is_err());
        assert!(!output.exists());
    }
    #[test]
    fn validates_operation_and_run_count() {
        let cfg = Benchmark { manifest: PathBuf::from("Cargo.toml"),output:PathBuf::from("target"),runs:0,operation:"build".into(),offline:true };
        assert!(execute(&cfg).is_err());
    }
}
