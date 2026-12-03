//! CRust 8.0: reproducible comparisons of Cargo's rebuild behavior.
//!
//! Only a fresh, self-contained, bundled four-crate workspace is edited.
//! The real Cargo compiler decides what to rebuild. Nothing here overrides
//! fingerprints, hot-swaps crates, or claims ABI compatibility.
use crate::artifact;
use crate::fingerprint;
use crate::impact;
use crate::trace;
use crate::util::format_size;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::fmt::Write as FmtWrite;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

pub struct Config {
    pub output: PathBuf,
    pub operation: String,
    pub json: bool,
}

/// Controlled edits in a *disposable* fixture. The classification describes the
/// intentionally constructed edit; it is NOT a general Rust API compatibility oracle.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Scenario {
    PrivateEquivalent,
    PrivateChangedValue,
    InlineChangedValue,
    PublicConstant,
    PublicAddition,
}

impl Scenario {
    pub const ALL: [Scenario; 5] = [
        Scenario::PrivateEquivalent, Scenario::PrivateChangedValue,
        Scenario::InlineChangedValue, Scenario::PublicConstant,
        Scenario::PublicAddition,
    ];
    pub fn id(self) -> &'static str {
        match self {
            Self::PrivateEquivalent => "private-equivalent",
            Self::PrivateChangedValue => "private-value",
            Self::InlineChangedValue => "inline-value",
            Self::PublicConstant => "public-const",
            Self::PublicAddition => "public-addition",
        }
    }
    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|s| s.id() == name)
    }
    pub fn edit_description(self) -> &'static str {
        match self {
            Self::PrivateEquivalent => "function body: 40 + 2 -> 6 * 7 (same result and signature)",
            Self::PrivateChangedValue => "function body: 40 + 2 -> 40 + 3 (same signature, changed behavior)",
            Self::InlineChangedValue => "#[inline] function body: 40 + 2 -> 40 + 3 (inlining can affect consumers)",
            Self::PublicConstant => "public const OFFSET: 2 -> 3 (constant consumed by downstream crate)",
            Self::PublicAddition => "add a new unused pub fn without changing existing items",
        }
    }
    pub fn classification(self) -> &'static str {
        match self {
            Self::PrivateEquivalent | Self::PrivateChangedValue => "non-inline function body; public signature unchanged",
            Self::InlineChangedValue => "inline-eligible body changed; consumer codegen could depend on body",
            Self::PublicConstant => "externally observed public const value changed",
            Self::PublicAddition => "new public API item; existing signatures unchanged",
        }
    }
}

/// The fixture is embedded in the binary: no untrusted path copying and no
/// assumption that the user is still running the tool from its Git checkout.
const BUNDLED: &[(&str, &str)] = &[
    ("Cargo.toml", include_str!("../examples/rebuild-workspace/Cargo.toml")),
    ("Cargo.lock", include_str!("../examples/rebuild-workspace/Cargo.lock")),
    ("core/Cargo.toml", include_str!("../examples/rebuild-workspace/core/Cargo.toml")),
    ("core/src/lib.rs", include_str!("../examples/rebuild-workspace/core/src/lib.rs")),
    ("adapter/Cargo.toml", include_str!("../examples/rebuild-workspace/adapter/Cargo.toml")),
    ("adapter/src/lib.rs", include_str!("../examples/rebuild-workspace/adapter/src/lib.rs")),
    ("app/Cargo.toml", include_str!("../examples/rebuild-workspace/app/Cargo.toml")),
    ("app/src/main.rs", include_str!("../examples/rebuild-workspace/app/src/main.rs")),
    ("isolated/Cargo.toml", include_str!("../examples/rebuild-workspace/isolated/Cargo.toml")),
    ("isolated/src/lib.rs", include_str!("../examples/rebuild-workspace/isolated/src/lib.rs")),
];

pub struct Phase {
    pub name: &'static str,
    pub elapsed_ms: u128,
    pub logical_bytes: u64,
    pub rebuilt_artifacts: u64,
    pub fresh_artifacts: u64,
    pub rebuilt_packages: BTreeSet<String>,
    pub reused_packages: BTreeSet<String>,
    pub unknown_messages: u64,
}

pub struct Result {
    pub scenario: Scenario,
    pub workspace: PathBuf,
    pub cache: PathBuf,
    pub operation: String,
    pub phases: Vec<Phase>,
    pub graph: impact::Report,
    pub rebuilt_in_closure: Vec<String>,
    pub rebuilt_outside_closure: Vec<String>,
    pub nonworkspace_rebuilt: Vec<String>,
    pub artifact_evidence: artifact::Report,
    pub fingerprint_evidence: fingerprint::Report,
}

/// Create each file with create_new: a fixture update never overwrites a file.
fn write_fresh(path: &Path, contents: &str) -> std::result::Result<(), String> {
    let parent = path.parent().ok_or("Fixture path has no parent")?;
    fs::create_dir_all(parent).map_err(|e| format!("Creating {}: {e}", parent.display()))?;
    let mut file = OpenOptions::new().write(true).create_new(true).open(path)
        .map_err(|e| format!("Refusing to overwrite {}: {e}", path.display()))?;
    file.write_all(contents.as_bytes()).map_err(|e| format!("Writing {}: {e}", path.display()))
}

fn write_bytes_fresh(path: &Path, bytes: &[u8]) -> std::result::Result<(), String> {
    let mut f = OpenOptions::new().write(true).create_new(true).open(path)
        .map_err(|e| format!("Refusing to overwrite {}: {e}",path.display()))?;
    f.write_all(bytes).map_err(|e| format!("Writing {}: {e}",path.display()))
}

pub(crate) fn install_fixture(root: &Path, scenario: Scenario) -> std::result::Result<PathBuf, String> {
    // Fixed relative paths are part of CRust's source code, not user input.
    let workspace = root.join("workspace");
    fs::create_dir(&workspace).map_err(|e| format!("Creating fixture workspace: {e}"))?;
    for &(name, contents) in BUNDLED {
        let data = match (scenario, name) {
            (Scenario::InlineChangedValue, "core/src/lib.rs") => {
                // Insert after the doc comment, immediately before the function.
                contents.replace("pub fn value()", "#[inline]\npub fn value()")
            }
            (Scenario::PublicConstant, "core/src/lib.rs") => {
                format!("pub const OFFSET: u64 = 2;\n{contents}")
            }
            (Scenario::PublicConstant, "adapter/src/lib.rs") => {
                contents.replace("crust_demo_core::value()",
                    "crust_demo_core::value() + crust_demo_core::OFFSET - 2")
            }
            _ => contents.to_string(),
        };
        write_fresh(&workspace.join(name), &data)?;
    }
    Ok(workspace.join("Cargo.toml"))
}

pub(crate) fn edited_core_source(original: &str, scenario: Scenario) -> std::result::Result<String, String> {
    let (old, new) = match scenario {
        Scenario::PrivateEquivalent => ("40 + 2", "6 * 7"),
        Scenario::PrivateChangedValue | Scenario::InlineChangedValue => ("40 + 2", "40 + 3"),
        Scenario::PublicConstant => ("pub const OFFSET: u64 = 2;", "pub const OFFSET: u64 = 3;"),
        Scenario::PublicAddition => {
            if !original.contains("pub fn value() -> u64") || original.contains("pub fn extra()") {
                return Err("Bundled fixture did not match public-addition preconditions".into());
            }
            return Ok(format!("{original}\npub fn extra() -> u64 {{ 7 }}\n"));
        }
    };
    if original.matches(old).count() != 1 {
        return Err(format!("Bundled fixture is missing the unique {} edit marker", scenario.id()));
    }
    Ok(original.replacen(old, new, 1))
}

fn phase(name: &'static str, sample: trace::Sample) -> Phase {
    Phase { name, elapsed_ms: sample.elapsed_ms,
        logical_bytes: sample.logical_bytes,
        rebuilt_artifacts: sample.counts.rebuilt_artifacts,
        fresh_artifacts: sample.counts.reused_artifacts,
        rebuilt_packages: sample.counts.rebuilt_packages,
        reused_packages: sample.counts.reused_packages,
        unknown_messages: sample.counts.unrecognized_messages,
    }
}

fn classify_rebuilds(
    metadata: &Value,
    graph: &impact::Report,
    rebuilt: &BTreeSet<String>,
) -> (Vec<String>, Vec<String>, Vec<String>) {
    let mut closure = BTreeSet::new();
    closure.insert(graph.selected_id.clone());
    closure.extend(graph.potentially_affected.iter().map(|d| d.id.clone()));
    let known: BTreeMap<String, String> = metadata["packages"].as_array()
        .into_iter().flatten().filter_map(|p| {
            Some((p.get("id")?.as_str()?.to_owned(), p.get("name")?.as_str()?.to_owned()))
        }).collect();
    let mut inside = Vec::new();
    let mut outside = Vec::new();
    let mut unknown = Vec::new();
    for id in rebuilt {
        match known.get(id) {
            None => unknown.push(id.clone()),
            Some(name) if closure.contains(id) => inside.push(name.clone()),
            Some(name) => outside.push(name.clone()),
        }
    }
    inside.sort();
    outside.sort();
    unknown.sort();
    (inside, outside, unknown)
}

pub fn execute(cfg: &Config) -> std::result::Result<Result, String> {
    execute_case(cfg, Scenario::PrivateEquivalent)
}

pub fn execute_case(cfg: &Config, scenario: Scenario) -> std::result::Result<Result, String> {
    if cfg.operation != "build" && cfg.operation != "check" {
        return Err("trial --operation must be build or check".into());
    }
    // create_dir fails if an existing file, directory, or symlink is present.
    // No cleanup is performed on success or failure: the experiment is auditable.
    fs::create_dir(&cfg.output).map_err(|e| format!("--output must be a NEW directory: {e}"))?;
    let root = fs::canonicalize(&cfg.output).map_err(|e| format!("Canonicalizing trial directory: {e}"))?;
    let manifest = install_fixture(&root, scenario)?;
    let cache = root.join("cache");
    let baseline_cfg = trace::Config {
        manifest: manifest.clone(), output: cache.clone(),
        runs: 2, operation: cfg.operation.clone(), offline: true,
        json: true, reuse: false,
    };
    let mut baseline = trace::execute(&baseline_cfg)?.into_iter();
    let cold = phase("cold", baseline.next().ok_or("Missing cold build")?);
    let warm = phase("warm", baseline.next().ok_or("Missing warm build")?);
    // Capture the real compiler artifact bytes BEFORE the controlled edit.
    // The snapshots live outside Cargo's build cache and are bounded.
    let evidence_baseline = artifact::capture(
        &cache, &root.join("artifact-evidence/before"), artifact::COPY_BUDGET_BYTES)?;
    // Snapshot Cargo's private fingerprints separately. This provides a
    // complementary view of *why* Cargo dirtied a unit; it does not authorize
    // reuse or alter any Cargo decisions.
    let fp_baseline = fingerprint::capture(
        &cache, &root.join("fingerprint-evidence/before"), fingerprint::COPY_BUDGET_BYTES)?;
    let metadata = impact::load(&impact::Config {
        metadata: None, manifest: manifest.clone(),
        package: String::new(), json: false, top: 20,
    })?;
    let graph = impact::analyze(&metadata, "crust_demo_core")?;
    let source_path = root.join("workspace/core/src/lib.rs");
    let original = fs::read_to_string(&source_path)
        .map_err(|e| format!("Reading isolated source: {e}"))?;
    let updated = edited_core_source(&original, scenario)?;
    // Ensure mtime changes even on coarser filesystems (not part of timings).
    thread::sleep(Duration::from_millis(2100));
    fs::write(&source_path, updated)
        .map_err(|e| format!("Editing ONLY the isolated fixture: {e}"))?;
    let changed = trace::execute(&trace::Config {
        manifest, output: cache.clone(),
        runs: 1, operation: cfg.operation.clone(), offline: true,
        json: true, reuse: true,
    })?.into_iter().next().ok_or("Missing edited build")?;
    let edited = phase("scenario_edit", changed);
    let artifact_evidence = artifact::compare(&evidence_baseline, &cache)?;
    let fingerprint_evidence = fingerprint::compare(&fp_baseline, &cache)?;
    let fp_dir = root.join("fingerprint-evidence");
    write_bytes_fresh(&fp_dir.join("report.json"),
        &serde_json::to_vec_pretty(&fingerprint::as_json(&fingerprint_evidence))
            .map_err(|e| format!("Serializing Cargo fingerprint evidence: {e}"))?)?;
    write_bytes_fresh(&fp_dir.join("report.md"),
        fingerprint::as_markdown(&fingerprint_evidence,scenario.id()).as_bytes())?;
    // Persist self-contained evidence for each scenario, not only the matrix
    // summary. Both files are created once under CRust's new experiment root.
    let evidence_dir = root.join("artifact-evidence");
    let evidence_json = serde_json::to_vec_pretty(&artifact::as_json(&artifact_evidence))
        .map_err(|e| format!("Serializing compiler artifact evidence: {e}"))?;
    write_bytes_fresh(&evidence_dir.join("report.json"), &evidence_json)?;
    let mut evidence_md = format!("# CRust 8.0 — Artifact Evidence\n\nScenario: `{}`. Operation: `{}`.\n\n",
        scenario.id(), cfg.operation);
    let e = &artifact_evidence;
    writeln!(&mut evidence_md, "Byte-identical: {}; Modified: {}; Added: {}; Removed: {}; Unverified: {}.\n",
        e.identical, e.modified, e.added, e.removed, e.unverified).unwrap();
    writeln!(&mut evidence_md, "Baseline files copied: {} ({} bytes); capture limit: {} bytes.\n",
        e.captured_baseline_files, e.copied_baseline_bytes, artifact::COPY_BUDGET_BYTES).unwrap();
    evidence_md.push_str("| File | Type | Observation | Before bytes | After bytes |\n|---|---|---|---:|---:|\n");
    for item in &e.changes {
        let safe_path = item.path.replace('|', "\\|").replace('`', "'");
        writeln!(&mut evidence_md, "| `{}` | {} | {} | {} | {} |",safe_path, item.category,
            item.status, item.before_bytes.map_or_else(|| "—".into(), |v| v.to_string()),
            item.after_bytes.map_or_else(|| "—".into(), |v| v.to_string())).unwrap();
    }
    evidence_md.push_str("\nThese are exact artifact byte comparisons, **not** Rust public-API hashes, ABI proofs, or permission to skip compilation.\n");
    write_bytes_fresh(&evidence_dir.join("report.md"), evidence_md.as_bytes())?;
    let (in_closure, outside, unknown) = classify_rebuilds(&metadata, &graph, &edited.rebuilt_packages);
    Ok(Result { scenario, workspace: root.join("workspace"), cache,
        operation: cfg.operation.clone(),
        phases: vec![cold, warm, edited],
        graph, rebuilt_in_closure: in_closure,
        rebuilt_outside_closure: outside, nonworkspace_rebuilt: unknown,
        artifact_evidence, fingerprint_evidence,
    })
}

pub fn as_json(result: &Result) -> Value {
    let phases: Vec<Value> = result.phases.iter().map(|s| json!({
        "name":s.name,
        "elapsed_ms":s.elapsed_ms.to_string(),
        "logical_cache_bytes":s.logical_bytes,
        "rebuilt_artifacts":s.rebuilt_artifacts,
        "fresh_artifacts":s.fresh_artifacts,
        "rebuilt_package_ids":s.rebuilt_packages,
        "reused_package_ids":s.reused_packages,
        "unexpected_cargo_messages":s.unknown_messages,
    })).collect();
    json!({
        "schema_version":9,"kind":"crust_controlled_rebuild_trial",
        "operation":result.operation,
        "workspace":result.workspace,"cache":result.cache,
        "scenario":result.scenario.id(),
        "change_classification":result.scenario.classification(),
        "edited_package":result.graph.selected_name,
        "edit":result.scenario.edit_description(),
        "candidate_downstream_packages":result.graph.potentially_affected.len(),
        "after_edit_rebuilt_within_candidate_closure":result.rebuilt_in_closure,
        "after_edit_rebuilt_outside_candidate_closure":result.rebuilt_outside_closure,
        "after_edit_rebuilt_unknown_packages":result.nonworkspace_rebuilt,
        "phases":phases,
        "artifact_evidence":artifact::as_json(&result.artifact_evidence),
        "fingerprint_evidence":fingerprint::as_json(&result.fingerprint_evidence),
        "warning":"Measurements only. CRust does not modify compiler behavior, does not verify ABI or prove safe reuse. Cargo remains the correctness authority. Timings are noisy and vary by platform, profile and cache.",
    })
}

pub fn render(result: &Result, json_mode: bool) {
    if json_mode {
        println!("{}", as_json(result));
    } else {
        println!("CRust 9.0 — Controlled Rebuild Trial");
        println!("Fixture (COPY ONLY): {}", result.workspace.display());
        println!("Owned Cargo cache: {}", result.cache.display());
        println!("Build operation: {} (offline, --locked)", result.operation);
        println!("Tested: cold build → warm build → controlled edit in core crate → rebuild");
        println!("Scenario: {}", result.scenario.id());
        println!("Edit: {}", result.scenario.edit_description());
        for p in &result.phases {
            println!("  {:>20}: {:>6}ms | rebuilt {:>3} | fresh {:>3} | cache {}",
                p.name,p.elapsed_ms,p.rebuilt_artifacts,p.fresh_artifacts,format_size(p.logical_bytes));
            if p.unknown_messages != 0 { println!("    Warning: {} unexpected Cargo output lines",p.unknown_messages); }
        }
        println!("Potential downstream graph closure: {} crates", result.graph.potentially_affected.len());
        println!("After edit, rebuilt within closure: {}", if result.rebuilt_in_closure.is_empty() {"(none)".into()} else {result.rebuilt_in_closure.join(", ")});
        println!("After edit, rebuilt outside closure: {}", if result.rebuilt_outside_closure.is_empty() {"(none)".into()} else {result.rebuilt_outside_closure.join(", ")});
        if !result.nonworkspace_rebuilt.is_empty() {
            println!("Unknown package IDs: {}",result.nonworkspace_rebuilt.join(", "));
        }
        println!("Compiler artifacts: {} byte-identical; {} modified; {} added; {} removed; {} unverified",
            result.artifact_evidence.identical, result.artifact_evidence.modified, result.artifact_evidence.added,
            result.artifact_evidence.removed, result.artifact_evidence.unverified);
        println!("Cargo fingerprint records: {} identical; {} modified; {} added; {} removed; {} unverified",
            result.fingerprint_evidence.identical, result.fingerprint_evidence.modified,
            result.fingerprint_evidence.added, result.fingerprint_evidence.removed,
            result.fingerprint_evidence.unverified);
        println!("CAUTION: This only measures Cargo's decisions. It does NOT prove any recompilation is unnecessary or safely skippable.");
        println!("Experimental directory retained for inspection; no existing workspace is changed or deleted.");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edits_only_the_expected_implementation_expression() {
        let original = BUNDLED.iter().find(|(path, _)| *path == "core/src/lib.rs").unwrap().1;
        let changed = edited_core_source(original, Scenario::PrivateEquivalent).unwrap();
        assert_ne!(original, changed);
        assert!(original.contains("pub fn value() -> u64"));
        assert!(changed.contains("pub fn value() -> u64"));
        assert!(changed.contains("6 * 7"));
        assert!(!changed.contains("40 + 2"));
        assert!(edited_core_source("pub fn value() -> u64 { 42 }", Scenario::PrivateEquivalent).is_err());
    }

    #[test]
    fn every_scenario_modifies_only_its_intended_fixture() {
        for case in Scenario::ALL {
            let original = BUNDLED.iter().find(|(path, _)| *path == "core/src/lib.rs").unwrap().1;
            let baseline = match case {
                Scenario::InlineChangedValue => original.replace("pub fn value()", "#[inline]\npub fn value()"),
                Scenario::PublicConstant => format!("pub const OFFSET: u64 = 2;\n{original}"),
                _ => original.to_string(),
            };
            let edited = edited_core_source(&baseline, case).unwrap();
            assert_ne!(baseline, edited, "scenario {} did not modify source", case.id());
            assert!(edited.contains("pub fn value() -> u64"));
            assert_eq!(Scenario::parse(case.id()), Some(case));
            if case == Scenario::PublicConstant { assert!(edited.contains("OFFSET: u64 = 3")); }
            if case == Scenario::InlineChangedValue { assert!(edited.contains("#[inline]")); }
            if case == Scenario::PublicAddition { assert!(edited.contains("pub fn extra()")); }
        }
        assert_eq!(Scenario::parse("unknown"), None);
    }

    #[test]
    fn classification_does_not_confuse_unrelated_with_downstream() {
        let metadata: Value = serde_json::from_str(include_str!("../tests/fixtures/metadata.json")).unwrap();
        let graph = impact::analyze(&metadata, "crust_demo_core").unwrap();
        let rebuilt = ["id:core", "id:adapter", "id:isolated", "external:id"]
            .iter().map(|s| s.to_string()).collect();
        let (inside,outside,unknown) = classify_rebuilds(&metadata,&graph,&rebuilt);
        assert_eq!(inside,vec!["crust_demo_adapter", "crust_demo_core"]);
        assert_eq!(outside,vec!["crust_demo_isolated"]);
        assert_eq!(unknown,vec!["external:id"]);
    }

    #[test]
    fn operation_is_validated_before_creating_directory() {
        let dir = std::env::temp_dir().join(format!("crust-v6-not-created-{}",std::process::id()));
        assert!(execute(&Config {output:dir.clone(),operation:"test".into(),json:true}).is_err());
        assert!(!dir.exists());
    }

    #[test]
    fn cannot_overwrite_an_existing_directory() {
        let base = std::env::temp_dir().join(format!("crust-v6-existing-{}",std::process::id()));
        fs::create_dir(&base).unwrap();
        fs::write(base.join("keep.txt"),"important").unwrap();
        let err = match execute(&Config{output:base.clone(),operation:"check".into(),json:true}) {
            Ok(_) => panic!("should refuse existing output"),
            Err(err) => err,
        };
        assert!(err.contains("NEW"));
        assert_eq!(fs::read_to_string(base.join("keep.txt")).unwrap(),"important");
        fs::remove_dir_all(&base).unwrap();
    }
}
