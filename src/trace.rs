//! Capture the Cargo JSON build stream to measure actual compilation reuse.
//! Uses an isolated, user-specified new target directory. No source modifications.
use crate::scan::{scan_tree, ScanOptions};
use crate::util::format_size;
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::fs::{self, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::Instant;

pub struct Config {
    pub manifest: PathBuf,
    pub output: PathBuf,
    pub runs: usize,
    pub operation: String,
    pub offline: bool,
    pub json: bool,
    pub reuse: bool,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Counts {
    pub rebuilt_artifacts: u64,
    pub reused_artifacts: u64,
    pub build_script_events: u64,
    pub compiler_diagnostics: u64,
    pub unrecognized_messages: u64,
    pub rebuilt_packages: BTreeSet<String>,
    pub reused_packages: BTreeSet<String>,
}

#[derive(Debug)]
pub struct Sample {
    pub run: usize,
    pub elapsed_ms: u128,
    pub logical_bytes: u64,
    pub counts: Counts,
}

pub fn consume_line(stats: &mut Counts, line: &str, replay_diagnostics: bool) -> Result<(), String> {
    let msg: Value = match serde_json::from_str(line) {
        Ok(v) => v,
        Err(_) => {
            stats.unrecognized_messages += 1;
            return Ok(());
        }
    };
    match msg.get("reason").and_then(Value::as_str) {
        Some("compiler-artifact") => {
            let id = msg.get("package_id").and_then(Value::as_str)
                .ok_or("compiler-artifact missing package_id")?;
            let fresh = msg.get("fresh").and_then(Value::as_bool)
                .ok_or("compiler-artifact missing fresh flag")?;
            if fresh {
                stats.reused_artifacts += 1;
                stats.reused_packages.insert(id.into());
            } else {
                stats.rebuilt_artifacts += 1;
                stats.rebuilt_packages.insert(id.into());
            }
        }
        Some("build-script-executed") => stats.build_script_events += 1,
        Some("compiler-message") => {
            stats.compiler_diagnostics += 1;
            if replay_diagnostics {
                if let Some(rendered) = msg.pointer("/message/rendered").and_then(Value::as_str) {
                    eprint!("{rendered}");
                    let _ = std::io::stderr().flush();
                }
            }
        }
        Some("build-finished") => {}
        _ => stats.unrecognized_messages += 1,
    }
    Ok(())
}

#[derive(Debug)]
struct TraceLock(PathBuf);
impl Drop for TraceLock {
    fn drop(&mut self) { let _ = fs::remove_file(&self.0); }
}

fn prepare_output(cfg: &Config, manifest: &std::path::Path) -> Result<(PathBuf, TraceLock), String> {
    const MARKER: &str = ".crust-v5-trace-owner";
    if cfg.reuse {
        let meta = fs::symlink_metadata(&cfg.output).map_err(|e| format!("--reuse requires an existing CRust trace directory: {e}"))?;
        if !meta.is_dir() || meta.file_type().is_symlink() {
            return Err("--reuse requires a real directory, not a symlink".into());
        }
    } else {
        fs::create_dir(&cfg.output).map_err(|e| format!("--output must be a NEW directory ({}): {e}", cfg.output.display()))?;
    }
    let target_dir = fs::canonicalize(&cfg.output).map_err(|e| format!("Canonicalizing isolated output: {e}"))?;
    let marker_path = target_dir.join(MARKER);
    let expected = format!("CRUST_TRACE_V5\n{}\n", manifest.display());
    if cfg.reuse {
        let existing = fs::read_to_string(&marker_path)
            .map_err(|e| format!("--reuse refused: missing trace ownership marker: {e}"))?;
        if existing != expected {
            return Err("--reuse refused: trace directory belongs to another Cargo manifest".into());
        }
    } else {
        let mut f = OpenOptions::new().write(true).create_new(true).open(&marker_path)
            .map_err(|e| format!("Creating trace ownership marker: {e}"))?;
        f.write_all(expected.as_bytes()).map_err(|e| format!("Writing trace ownership marker: {e}"))?;
    }
    let lock_path = target_dir.join(".crust-v5-trace-running");
    OpenOptions::new().write(true).create_new(true).open(&lock_path)
        .map_err(|e| format!("Trace directory already locked or cannot be locked: {e}"))?;
    Ok((target_dir, TraceLock(lock_path)))
}

pub fn execute(cfg: &Config) -> Result<Vec<Sample>, String> {
    if !(1..=5).contains(&cfg.runs) { return Err("--runs must be between 1 and 5".into()); }
    if cfg.operation != "build" && cfg.operation != "check" && cfg.operation != "test-no-run" {
        return Err("--operation must be build, check or test-no-run".into());
    }
    if !cfg.manifest.is_file() || cfg.manifest.file_name().and_then(|v| v.to_str()) != Some("Cargo.toml") {
        return Err("--manifest must identify an existing Cargo.toml file".into());
    }
    // Prevent accidental reuse of a build directory. This is not a sandbox;
    // building a project can execute arbitrary code through build scripts.
    let manifest = fs::canonicalize(&cfg.manifest).map_err(|e| format!("Canonicalizing manifest: {e}"))?;
    let (target_dir, _trace_lock) = prepare_output(cfg, &manifest)?;
    let mut samples = Vec::new();
    for run in 1..=cfg.runs {
        let mut cargo = Command::new("cargo");
        cargo.arg(if cfg.operation == "test-no-run" { "test" } else { cfg.operation.as_str() })
            .args(["--manifest-path"]).arg(&manifest)
            .args(["--target-dir"]).arg(&target_dir)
            .args(["--message-format=json", "--locked"]);
        if cfg.operation == "test-no-run" { cargo.arg("--no-run"); }
        if cfg.offline { cargo.arg("--offline"); }
        cargo.env("CARGO_TARGET_DIR", &target_dir)
            .env("CARGO_BUILD_BUILD_DIR", &target_dir)
            .stdout(Stdio::piped()).stderr(Stdio::inherit());
        let started = Instant::now();
        let mut child = cargo.spawn().map_err(|e| format!("Could not start Cargo: {e}"))?;
        let stdout = child.stdout.take().ok_or("Could not capture Cargo JSON stream")?;
        let mut counts = Counts::default();
        let mut parse_error: Option<String> = None;
        // Drain stdout even if there is a parse error to avoid blocking Cargo.
        for line in BufReader::new(stdout).lines() {
            match line {
                Ok(line) => {
                    if parse_error.is_none() {
                        if let Err(e) = consume_line(&mut counts, &line, true) { parse_error = Some(e); }
                    }
                }
                Err(e) => { if parse_error.is_none() {parse_error = Some(format!("Reading Cargo JSON messages: {e}"));} }
            }
        }
        let status = child.wait().map_err(|e| format!("Waiting for Cargo: {e}"))?;
        if !status.success() {
            return Err(format!("Cargo {} run {} failed with {}; build output remains at {}",
                cfg.operation, run, status, target_dir.display()));
        }
        if let Some(err) = parse_error { return Err(format!("Cargo telemetry could not be parsed: {err}")); }
        if counts.unrecognized_messages > 0 {
            eprintln!("CRust warning: {} unexpected/invalid JSON messages; artifact counters may be incomplete", counts.unrecognized_messages);
        }
        let report = scan_tree(&target_dir, ScanOptions::default())?;
        if report.unreadable_entries > 0 {
            return Err(format!("Storage reading incomplete: {} unreadable entries", report.unreadable_entries));
        }
        samples.push(Sample {run, elapsed_ms:started.elapsed().as_millis(), logical_bytes:report.logical_bytes,counts});
    }
    Ok(samples)
}

pub fn render(cfg: &Config, samples: &[Sample]) {
    if cfg.json {
        let data = samples.iter().map(|sample| json!({
            "run":sample.run,"elapsed_ms":sample.elapsed_ms.to_string(),
            "logical_bytes":sample.logical_bytes,
            "rebuilt_artifacts":sample.counts.rebuilt_artifacts,
            "reused_artifacts":sample.counts.reused_artifacts,
            "build_script_events":sample.counts.build_script_events,
            "compiler_diagnostics":sample.counts.compiler_diagnostics,
            "unrecognized_messages":sample.counts.unrecognized_messages,
            "rebuilt_packages":sample.counts.rebuilt_packages,
            "reused_packages":sample.counts.reused_packages
        })).collect::<Vec<_>>();
        println!("{}", json!({"schema_version":5,"kind":"cargo_build_trace",
            "output":cfg.output,"operation":cfg.operation,"samples":data,
            "reuse":cfg.reuse,
            "warning":"Uses Cargo-reported fresh flags, not proof of safe skipped recompilation. --reuse is only allowed for a marked CRust trace directory and its original manifest. Source project build scripts may execute."}));
    } else {
        println!("CRust 5.0 — Cargo Rebuild Trace | {}", cfg.operation);
        println!("Isolated target directory: {} (retained; never automatically removed)", cfg.output.display());
        for s in samples {
            println!("  run {}: {}ms | rebuilt artifacts {} | fresh/reused artifacts {} | build script events {} | size {}",
                s.run,s.elapsed_ms,s.counts.rebuilt_artifacts,s.counts.reused_artifacts,s.counts.build_script_events,format_size(s.logical_bytes));
            if s.counts.unrecognized_messages > 0 { println!("    Warning: {} unexpected JSON messages",s.counts.unrecognized_messages); }
        }
        if cfg.reuse {
            println!("Reused an existing CRust-owned target directory to observe edits since the previous trace.");
        } else {
            println!("Cold directory on run 1; later runs reuse the same isolated Cargo build cache.");
        }
        println!("Build scripts and proc macros can execute project code. No source edits or automatic cleanup performed.");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_built_and_fresh_events() {
        let mut counts = Counts::default();
        consume_line(&mut counts, r#"{"reason":"compiler-artifact","package_id":"a#1","fresh":false}"#,false).unwrap();
        consume_line(&mut counts, r#"{"reason":"compiler-artifact","package_id":"a#1","fresh":true}"#,false).unwrap();
        consume_line(&mut counts, r#"{"reason":"build-script-executed"}"#,false).unwrap();
        assert_eq!(counts.rebuilt_artifacts,1);
        assert_eq!(counts.reused_artifacts,1);
        assert_eq!(counts.build_script_events,1);
        assert_eq!(counts.reused_packages.len(),1);
    }
    #[test]
    fn refuses_bad_fresh_flag() {
        let mut counts = Counts::default();
        assert!(consume_line(&mut counts,r#"{"reason":"compiler-artifact","package_id":"a#1"}"#,false).is_err());
    }
    #[test]
    fn unexpected_text_counted_without_panicking() {
        let mut counts = Counts::default();
        consume_line(&mut counts,"not json",false).unwrap();
        assert_eq!(counts.unrecognized_messages,1);
    }
    #[test]
    fn reuse_rejects_an_unmarked_directory() {
        let unique = format!("crust-unmarked-{}-{}",std::process::id(), "v5");
        let path = std::env::temp_dir().join(unique);
        fs::create_dir(&path).unwrap();
        let cfg = Config {manifest:PathBuf::from("Cargo.toml"),output:path.clone(),runs:1,
            operation:"build".into(),offline:true,json:false,reuse:true};
        let manifest = std::fs::canonicalize("Cargo.toml").unwrap();
        assert!(prepare_output(&cfg,&manifest).unwrap_err().contains("marker"));
        fs::remove_dir(&path).unwrap();
    }
    #[test]
    fn trace_lock_enforces_exclusivity() {
        let unique = format!("crust-trace-lock-{}-{}",std::process::id(), "v5");
        let path = std::env::temp_dir().join(unique);
        let manifest = std::fs::canonicalize("Cargo.toml").unwrap();
        let cfg = Config {manifest:manifest.clone(),output:path.clone(),runs:1,
            operation:"build".into(),offline:true,json:false,reuse:false};
        let (_dir,lock) = prepare_output(&cfg,&manifest).unwrap();
        let second = Config{reuse:true,..cfg};
        assert!(prepare_output(&second,&manifest).is_err());
        drop(lock);
        let (_dir,lock2)=prepare_output(&second,&manifest).unwrap();
        drop(lock2);
        fs::remove_dir_all(&path).unwrap();
    }
    #[test]
    fn validate_before_creating_output() {
        let output = std::env::temp_dir().join(format!("crust-nonexistent-trace-{}-{}",std::process::id(), "v5"));
        let cfg = Config{manifest:PathBuf::from("does-not-exist/Cargo.toml"),output:output.clone(),runs:2,operation:"build".into(),offline:true,json:false,reuse:false};
        assert!(execute(&cfg).is_err());
        assert!(!output.exists());
    }
}
