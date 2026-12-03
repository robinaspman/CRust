//! CLI integration tests; CI runs these with a real Cargo installation.
use serde_json::Value;
use std::{path::PathBuf,process::Command,time::{SystemTime,UNIX_EPOCH},fs};

fn binary() -> &'static str { env!("CARGO_BIN_EXE_cargo-crust") }
fn repository() -> PathBuf { PathBuf::from(env!("CARGO_MANIFEST_DIR")) }

#[test]
fn impact_cli_reports_reverse_closure() {
    let metadata = repository().join("tests/fixtures/metadata.json");
    let output = Command::new(binary()).args(["impact","--metadata"])
        .arg(metadata).args(["--package","crust_demo_core","--json"])
        .output().expect("run impact");
    assert!(output.status.success(),"{}",String::from_utf8_lossy(&output.stderr));
    let json: Value = serde_json::from_slice(&output.stdout).expect("valid JSON output");
    assert_eq!(json["potentially_affected_count"],2);
    assert_eq!(json["unaffected_count"],1);
}

#[test]
fn trace_cli_detects_cold_and_warm_build() {
    let uniq = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let parent = std::env::temp_dir().join(format!("crust-v5-smoke-{}-{uniq}",std::process::id()));
    fs::create_dir(&parent).unwrap();
    let manifest = repository().join("examples/rebuild-workspace/Cargo.toml");
    let target_dir = parent.join("new-target");
    let output = Command::new(binary())
        .args(["trace","--manifest"]).arg(manifest)
        .args(["--output"]).arg(&target_dir)
        .args(["--runs","2","--operation","check","--offline","--json"])
        .output().expect("run Cargo trace");
    assert!(output.status.success(),"{}",String::from_utf8_lossy(&output.stderr));
    let data:Value = serde_json::from_slice(&output.stdout).expect("valid trace JSON");
    let samples = data["samples"].as_array().unwrap();
    assert_eq!(samples.len(),2);
    assert!(samples[0]["rebuilt_artifacts"].as_u64().unwrap() >= 3);
    assert!(samples[1]["reused_artifacts"].as_u64().unwrap() >= 3);
    assert_eq!(samples[1]["rebuilt_artifacts"].as_u64().unwrap(),0);
    fs::remove_dir_all(&parent).unwrap();
}

#[test]
fn trace_can_reuse_owned_cache_after_a_source_edit() {
    use std::{thread,time::Duration};
    let uniq = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let parent = std::env::temp_dir().join(format!("crust-v5-edit-{}-{uniq}",std::process::id()));
    fs::create_dir(&parent).unwrap();
    let from = repository().join("examples/rebuild-workspace");
    let workspace = parent.join("workspace");
    copy_dir(&from, &workspace);
    let manifest = workspace.join("Cargo.toml");
    let target_dir = parent.join("new-target");
    let cold = Command::new(binary())
        .args(["trace","--manifest"]).arg(&manifest)
        .args(["--output"]).arg(&target_dir)
        .args(["--runs","1","--operation","check","--offline","--json"])
        .output().expect("run cold trace");
    assert!(cold.status.success(),"{}",String::from_utf8_lossy(&cold.stderr));
    thread::sleep(Duration::from_millis(1200));
    fs::write(workspace.join("core/src/lib.rs"),
        "/// Changed private implementation.\npub fn value() -> u64 { let v = 6 * 7; v }\n").unwrap();
    let edited = Command::new(binary())
        .args(["trace","--manifest"]).arg(&manifest)
        .args(["--output"]).arg(&target_dir)
        .args(["--reuse","--runs","1","--operation","check","--offline","--json"])
        .output().expect("run incremental trace");
    assert!(edited.status.success(),"{}",String::from_utf8_lossy(&edited.stderr));
    let json: Value = serde_json::from_slice(&edited.stdout).expect("valid JSON after edit");
    assert_eq!(json["reuse"],true);
    assert!(json["samples"][0]["rebuilt_artifacts"].as_u64().unwrap() >= 1);
    fs::remove_dir_all(&parent).unwrap();
}

fn copy_dir(src: &std::path::Path, dest: &std::path::Path) {
    fs::create_dir(dest).unwrap();
    for entry in fs::read_dir(src).unwrap() {
        let entry = entry.unwrap();
        let src_path = entry.path();
        let dst_path = dest.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_dir(&src_path, &dst_path);
        } else {
            fs::copy(&src_path, &dst_path).unwrap();
        }
    }
}

#[test]
fn trial_cli_runs_cold_warm_and_implementation_edit_without_touching_original() {
    let uniq = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let parent = std::env::temp_dir().join(format!("crust-v6-trial-{}-{uniq}",std::process::id()));
    fs::create_dir(&parent).unwrap();
    let target = parent.join("owned-experiment");
    let source_example = repository().join("examples/rebuild-workspace/core/src/lib.rs");
    let source_before = fs::read(&source_example).unwrap();
    let result = Command::new(binary())
        .args(["trial","--output"]).arg(&target)
        .args(["--operation","check","--json"])
        .output().expect("run controlled trial");
    assert!(result.status.success(),"{}",String::from_utf8_lossy(&result.stderr));
    let output:Value = serde_json::from_slice(&result.stdout)
        .expect("trial prints a single valid JSON object");
    assert_eq!(output["schema_version"],9);
    assert_eq!(output["kind"],"crust_controlled_rebuild_trial");
    let phases = output["phases"].as_array().unwrap();
    assert_eq!(phases.len(),3);
    assert_eq!(phases[0]["name"],"cold");
    assert_eq!(phases[1]["name"],"warm");
    assert_eq!(phases[2]["name"],"scenario_edit");
    assert!(phases[0]["rebuilt_artifacts"].as_u64().unwrap() >= 3);
    assert!(phases[1]["fresh_artifacts"].as_u64().unwrap() >= 3);
    assert!(phases[2]["rebuilt_artifacts"].as_u64().unwrap() >= 1);
    assert_eq!(output["candidate_downstream_packages"],2);
    assert_eq!(output["artifact_evidence"]["schema_version"],8);
    assert!(target.join("artifact-evidence/report.json").exists());
    assert!(target.join("fingerprint-evidence/report.json").exists());
    assert!(target.join("fingerprint-evidence/report.md").exists());
    assert_eq!(output["fingerprint_evidence"]["schema_version"],9);
    assert!(target.join("artifact-evidence/report.md").exists());
    assert!(output["artifact_evidence"]["captured_baseline_files"].as_u64().unwrap() >= 1);
    let edited = fs::read_to_string(target.join("workspace/core/src/lib.rs")).unwrap();
    assert!(edited.contains("6 * 7"));
    assert_eq!(fs::read(&source_example).unwrap(),source_before);
    // Calling again with the same destination must fail rather than overwrite.
    let repeat = Command::new(binary()).args(["trial","--output"])
        .arg(&target).output().unwrap();
    assert!(!repeat.status.success());
    fs::remove_dir_all(&parent).unwrap();
}

#[test]
fn matrix_cli_reports_public_const_change_without_modifying_fixture() {
    let uniq = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let parent = std::env::temp_dir().join(format!("crust-v7-matrix-{}-{uniq}", std::process::id()));
    fs::create_dir(&parent).unwrap();
    let target = parent.join("owned-matrix");
    let fixture_path = repository().join("examples/rebuild-workspace/core/src/lib.rs");
    let original = fs::read(&fixture_path).unwrap();
    let output = Command::new(binary())
        .args(["matrix","--output"]).arg(&target)
        .args(["--operation","check","--scenarios","public-const","--json"])
        .output().expect("run matrix");
    assert!(output.status.success(),"{}",String::from_utf8_lossy(&output.stderr));
    let doc: Value = serde_json::from_slice(&output.stdout).expect("matrix stdout is JSON");
    assert_eq!(doc["kind"],"crust_rebuild_compatibility_experiment");
    assert_eq!(doc["schema_version"],9);
    assert_eq!(doc["scenarios"].as_array().unwrap().len(),1);
    assert_eq!(doc["scenarios"][0]["scenario"],"public-const");
    assert_eq!(doc["scenarios"][0]["artifact_evidence"]["schema_version"],8);
    assert_eq!(doc["scenarios"][0]["fingerprint_evidence"]["schema_version"],9);
    assert!(target.join("public-const/fingerprint-evidence/report.json").exists());
    assert!(target.join("public-const/artifact-evidence/report.json").exists());
    assert_eq!(doc["scenarios"][0]["phases"].as_array().unwrap().len(),3);
    assert!(doc["scenarios"][0]["phases"][2]["rebuilt_artifacts"].as_u64().unwrap() >= 1);
    let edited = fs::read_to_string(target.join("public-const/workspace/core/src/lib.rs")).unwrap();
    assert!(edited.contains("pub const OFFSET: u64 = 3;"));
    assert_eq!(fs::read(&fixture_path).unwrap(),original);
    let saved: Value = serde_json::from_slice(&fs::read(target.join("report.json")).unwrap()).unwrap();
    assert_eq!(saved["schema_version"],9);
    assert!(fs::read_to_string(target.join("report.md")).unwrap().contains("public-const"));
    fs::remove_dir_all(&parent).unwrap();
}

#[test]
fn fingerprints_cli_reports_opaque_cache_records_without_modifications() {
    let uniq = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let root = std::env::temp_dir().join(format!("crust-fingerprint-cli-{}-{uniq}",std::process::id()));
    let file = root.join("debug/.fingerprint/demo-1/lib-demo.json");
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(&file, br#"{"deps":[],"rustc":1}"#).unwrap();
    let before=fs::read(&file).unwrap();
    let output=Command::new(binary()).args(["fingerprints","--path"])
        .arg(&root).arg("--json").output().expect("run fingerprint CLI");
    assert!(output.status.success(),"{}",String::from_utf8_lossy(&output.stderr));
    let value:Value=serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(value["schema_version"],9);
    assert_eq!(value["records"],1);
    assert_eq!(fs::read(file).unwrap(),before);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn interface_cli_reports_candidate_but_never_authorizes_reuse() {
    let root = repository().join("tests/fixtures/interface");
    let output = Command::new(binary())
        .args(["interface", "--before"]).arg(root.join("before.json"))
        .args(["--after"]).arg(root.join("after-same.json"))
        .arg("--json").output().expect("run interface");
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let doc: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(doc["schema_version"],10);
    assert_eq!(doc["verdict"], "research_candidate_only");
    assert_eq!(doc["reuse_authorized"], false);
}

#[test]
fn interface_cli_reports_public_hash_change() {
    let root = repository().join("tests/fixtures/interface");
    let output = Command::new(binary())
        .args(["interface", "--before"]).arg(root.join("before.json"))
        .args(["--after"]).arg(root.join("after-api-change.json"))
        .arg("--json").output().unwrap();
    assert!(output.status.success());
    let doc: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(doc["verdict"], "reported_interface_changed");
}

#[test]
fn interface_cli_reports_mismatched_compiler_context() {
    let root = repository().join("tests/fixtures/interface");
    let output = Command::new(binary())
        .args(["interface", "--before"]).arg(root.join("before.json"))
        .args(["--after"]).arg(root.join("after-toolchain-change.json"))
        .arg("--json").output().unwrap();
    assert!(output.status.success());
    let doc: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(doc["verdict"], "incomparable_context");
    assert_eq!(doc["reuse_authorized"], false);
}

#[test]
fn rebuild_log_cli_summarizes_without_exposing_source_paths() {
    let path = repository().join("tests/fixtures/cargo-fingerprint-sample.log");
    let output = Command::new(binary())
        .args(["rebuild-log", "--log"]).arg(path)
        .arg("--json").output().unwrap();
    assert!(output.status.success());
    let doc: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(doc["schema_version"], 10);
    assert_eq!(doc["possible_dirty_lines"], 2);
    assert_eq!(doc["possible_fresh_lines"], 1);
    assert!(!String::from_utf8_lossy(&output.stdout).contains("/private/project"));
}

#[test]
fn interface_cli_rejects_missing_input() {
    let output = Command::new(binary())
        .args(["interface","--before","this-file-does-not-exist.json"])
        .output().unwrap();
    assert!(!output.status.success());
}

#[test]
fn rustdoc_diff_cli_reads_compiler_shaped_public_metadata() {
    let root = repository().join("tests/fixtures/rustdoc");
    let output = Command::new(binary())
        .args(["rustdoc-diff","--before"]).arg(root.join("before.json"))
        .args(["--after"]).arg(root.join("after-signature-change.json"))
        .arg("--json").output().unwrap();
    assert!(output.status.success(),"{}",String::from_utf8_lossy(&output.stderr));
    let report: Value=serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["schema_version"],11);
    assert_eq!(report["changed_count"],1);
    assert_eq!(report["reuse_authorized"],false);
}

#[test]
fn api_probe_refuses_existing_destination_without_starting_cargo() {
    let output=Command::new(binary())
        .args(["api-probe","--output"])
        .arg(repository().join("examples/rebuild-workspace"))
        .arg("--json").output().unwrap();
    assert!(!output.status.success());
}

#[test]
fn a_reader_that_stops_early_gets_no_panic() {
    // `cargo crust --help | head -1` panicked with "failed printing to stdout: Broken pipe" (2026-12-02)
    use std::io::{BufRead, BufReader};
    use std::process::Stdio;
    for _ in 0..5 {
        let mut child = Command::new(binary()).arg("--help")
            .stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
        let mut first = String::new();
        BufReader::new(child.stdout.take().unwrap()).read_line(&mut first).unwrap(); // then the pipe closes
        let out = child.wait_with_output().unwrap();
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(first.starts_with("CRust ") && first.contains(env!("CARGO_PKG_VERSION")), "{first}");
        assert!(!stderr.contains("panicked"), "{stderr}");
        assert!(matches!(out.status.code(), Some(0) | Some(141)), "{:?}", out.status);
    }
}
