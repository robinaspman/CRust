//! CRust 11.0: experimental PUBLIC-SURFACE evidence from real nightly rustdoc JSON.
//!
//! This is compiler-derived *documentation* metadata, NOT rustc's internal
//! public_api_hash, stable ABI proof, or permission to bypass compilation.
//! No unsafe reuse/deletion behavior is included.
use crate::trial::{self, Scenario};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::Path;
use std::process::Command;

const MAX_DOC_BYTES: u64 = 128 * 1024 * 1024;
const MAX_ENTRIES: usize = 100_000;
const DISPLAY_MAX: usize = 80;

#[derive(Debug)]
struct Surface {
    version: u64,
    target: Value,
    crate_name: String,
    entries: BTreeMap<String, Value>,
    unresolved: usize,
}

/// Remove only editorial/source location details that do not describe item
/// signatures. This deliberately does NOT claim semantic compatibility.
fn normalize(value: &Value) -> Value {
    match value {
        Value::Array(values) => Value::Array(values.iter().map(normalize).collect()),
        Value::Object(object) => {
            let mut mapped = Map::new();
            for (key, val) in object {
                if matches!(key.as_str(), "span" | "docs" | "links") {
                    continue;
                }
                mapped.insert(key.clone(), normalize(val));
            }
            Value::Object(mapped)
        }
        _ => value.clone(),
    }
}

fn surface(doc: Value) -> Result<Surface, String> {
    let version = doc.get("format_version").and_then(Value::as_u64)
        .ok_or("rustdoc JSON missing numeric format_version")?;
    if doc.get("includes_private") != Some(&Value::Bool(false)) {
        return Err("Rustdoc document must not include private items".into());
    }
    let target = doc.get("target").cloned().ok_or("rustdoc JSON missing target")?;
    let index = doc.get("index").and_then(Value::as_object)
        .ok_or("rustdoc JSON missing index object")?;
    let paths = doc.get("paths").and_then(Value::as_object)
        .ok_or("rustdoc JSON missing paths object")?;
    if paths.len() > MAX_ENTRIES || index.len() > MAX_ENTRIES * 4 {
        return Err("rustdoc JSON exceeds CRust entry limit".into());
    }
    // Current rustdoc serializes Id(u32) as a number; older formats used
    // strings such as "0:0". Object keys in `index` are always strings.
    let root_id = match doc.get("root") {
        Some(Value::String(value)) => value.clone(),
        Some(Value::Number(value)) => value.to_string(),
        _ => return Err("rustdoc JSON missing valid root item ID".into()),
    };
    let crate_name = index.get(root_id.as_str()).and_then(|v| v.get("name"))
        .and_then(Value::as_str).ok_or("rustdoc JSON missing crate name")?.to_string();

    let mut entries = BTreeMap::new();
    let mut unresolved = 0;
    for (id, info) in paths {
        if info.get("crate_id").and_then(Value::as_u64) != Some(0) {
            continue; // external dependency, not this crate's public surface
        }
        let components = info.get("path").and_then(Value::as_array)
            .ok_or("rustdoc path contains non-array path")?;
        let names = components.iter().map(|x| x.as_str()).collect::<Option<Vec<_>>>()
            .ok_or("rustdoc path contains non-string component")?;
        if names.is_empty() || names.iter().any(|name| name.is_empty()) {
            return Err("rustdoc path is empty or invalid".into());
        }
        let kind = info.get("kind").and_then(Value::as_str)
            .ok_or("rustdoc item summary missing kind")?;
        // ItemSummary also represents some external public dependencies.
        let key = format!("{} [{}]", names.join("::"), kind);
        let details = if let Some(item) = index.get(id) {
            // `inner` contains compiler-produced type/signature descriptors.
            // Source body content is not present and cannot be inferred.
            let inner = item.get("inner").ok_or("rustdoc item missing inner")?;
            json!({"kind":kind,"inner":normalize(inner)})
        } else {
            unresolved += 1;
            json!({"kind":kind,"details_unknown":true})
        };
        if entries.insert(key.clone(), details).is_some() {
            return Err(format!("Duplicate rustdoc public path (ambiguous): {key}"));
        }
    }
    if entries.is_empty() {
        return Err("No local public items found; cannot draw a conclusion".into());
    }
    Ok(Surface {version, target, crate_name, entries, unresolved})
}

fn read_document(file: &Path) -> Result<Value, String> {
    let metadata = fs::metadata(file).map_err(|e| format!("Reading rustdoc file: {e}"))?;
    if !metadata.is_file() || metadata.len() > MAX_DOC_BYTES {
        return Err("Rustdoc input must be a regular file <=128 MiB".into());
    }
    let bytes = fs::read(file).map_err(|e| format!("Reading rustdoc data: {e}"))?;
    serde_json::from_slice(&bytes).map_err(|e| format!("Invalid rustdoc JSON: {e}"))
}

pub fn compare(before: Value, after: Value) -> Result<Value, String> {
    let old = surface(before)?;
    let new = surface(after)?;
    let context_matches = old.version == new.version
        && old.target == new.target && old.crate_name == new.crate_name;
    let mut added = Vec::new();
    let mut removed = Vec::new();
    let mut changed = Vec::new();
    let mut unchanged = 0u64;
    let mut incomplete = 0u64;
    let keys: BTreeSet<_> = old.entries.keys().chain(new.entries.keys()).cloned().collect();
    for key in keys {
        match (old.entries.get(&key), new.entries.get(&key)) {
            (Some(a), Some(b)) if a == b => {
                if a.get("details_unknown") == Some(&Value::Bool(true)) { incomplete += 1; }
                else { unchanged += 1; }
            }
            (Some(_), Some(_)) => changed.push(key),
            (None, Some(_)) => added.push(key),
            (Some(_), None) => removed.push(key),
            _ => unreachable!(),
        }
    }
    let verdict = if !context_matches { "incomparable_context" }
        else if !added.is_empty() || !removed.is_empty() || !changed.is_empty() {"observed_public_surface_change"}
        else if old.unresolved > 0 || new.unresolved > 0 || incomplete > 0 {"incomplete_public_surface_evidence"}
        else {"no_observed_public_surface_change"};
    let paths_truncated = added.len() > DISPLAY_MAX || removed.len() > DISPLAY_MAX || changed.len() > DISPLAY_MAX;
    Ok(json!({
        "schema_version":11,
        "kind":"crust_rustdoc_public_surface_diff",
        "source":"nightly_rustdoc_json",
        "rustdoc_format_before":old.version,
        "rustdoc_format_after":new.version,
        "crate_before":old.crate_name,
        "crate_after":new.crate_name,
        "context_matches":context_matches,
        "verdict":verdict,
        "before_local_paths":old.entries.len(),
        "after_local_paths":new.entries.len(),
        "added_count":added.len(),"removed_count":removed.len(),
        "changed_count":changed.len(),"unchanged_count":unchanged,
        "unresolved_before":old.unresolved,"unresolved_after":new.unresolved,
        "unknown_comparisons":incomplete,
        "added_paths":added.into_iter().take(DISPLAY_MAX).collect::<Vec<_>>(),
        "removed_paths":removed.into_iter().take(DISPLAY_MAX).collect::<Vec<_>>(),
        "changed_paths":changed.into_iter().take(DISPLAY_MAX).collect::<Vec<_>>(),
        "report_paths_truncated":paths_truncated,
        "compiler_public_api_hash_available":false,
        "reuse_authorized":false,
        "warning":"Rustdoc public surface is incomplete for codegen, inline bodies, compiler metadata, ABI and other dependency effects. Never skip compilation based on this report."
    }))
}

pub fn compare_files(before: &Path, after: &Path) -> Result<Value, String> {
    compare(read_document(before)?, read_document(after)?)
}

pub fn render(result: &Value, json_mode: bool) {
    if json_mode {println!("{result}"); return;}
    println!("CRust 11.0 — rustdoc public-surface evidence");
    println!("Crate: {} | Verdict: {}", result["crate_before"],result["verdict"]);
    println!("Added: {} | Removed: {} | Changed: {} | Unchanged: {}",
        result["added_count"],result["removed_count"],result["changed_count"],result["unchanged_count"]);
    for field in ["added_paths","removed_paths","changed_paths"] {
        if let Some(items) = result[field].as_array() {
            for item in items { println!("  {field}: {}", item.as_str().unwrap_or("?")); }
        }
    }
    println!("Research-only: no compiler public API hash or safe reuse authorization.");
}

fn write_new(path: &Path, contents: &[u8]) -> Result<(), String> {
    let mut file = OpenOptions::new().create_new(true).write(true).open(path)
        .map_err(|e| format!("Refusing to overwrite experiment file: {e}"))?;
    file.write_all(contents).map_err(|e| format!("Writing experiment file: {e}"))
}

fn nightly_version() -> Result<String, String> {
    let output=Command::new("rustc").args(["+nightly","--version","--verbose"])
        .output().map_err(|e|format!("Cannot launch rustc +nightly: {e}"))?;
    if !output.status.success() {
        return Err("Nightly rustc toolchain not available; install it with rustup toolchain install nightly".into());
    }
    String::from_utf8(output.stdout).map_err(|e|format!("Invalid rustc version text: {e}"))
}

fn cargo_rustdoc(manifest: &Path, target: &Path) -> Result<(), String> {
    let output = Command::new("cargo")
        .args(["+nightly", "-Z", "unstable-options", "rustdoc", "--manifest-path"])
        .arg(manifest)
        .args(["-p", "crust_demo_core", "--lib", "--output-format", "json", "--offline"])
        .env("CARGO_TARGET_DIR", target)
        .output().map_err(|e| format!("Cannot launch cargo +nightly rustdoc: {e}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let excerpt: String = stderr.chars().take(3500).collect();
        return Err(format!("Nightly rustdoc failed (code {:?}): {excerpt}", output.status.code()));
    }
    Ok(())
}

/// Run only on an isolated fixture constructed by CRust itself.
/// The user must choose a NEW_DIR, so sources and build caches are never reused
/// or overwritten in a real project.
pub fn probe(root: &Path, scenario: Scenario) -> Result<Value, String> {
    fs::create_dir(root).map_err(|e| format!("Probe requires a NEW output directory: {e}"))?;
    let manifest = trial::install_fixture(root, scenario)?;
    let toolchain_before=nightly_version()?;
    let target = root.join("cargo-build");
    let doc_file = target.join("doc").join("crust_demo_core.json");
    cargo_rustdoc(&manifest, &target)?;
    let before = root.join("before-rustdoc.json");
    fs::copy(&doc_file, &before).map_err(|e| format!("Cannot capture initial nightly rustdoc JSON: {e}"))?;

    let source = root.join("workspace/core/src/lib.rs");
    // Filesystems with coarse timestamps need a clear source mtime change.
    std::thread::sleep(std::time::Duration::from_millis(1200));
    let original = fs::read_to_string(&source).map_err(|e| format!("Reading isolated source: {e}"))?;
    let modified = trial::edited_core_source(&original, scenario)?;
    // This is the bundled, disposable workspace and never the user's source.
    fs::write(&source, modified).map_err(|e| format!("Editing isolated source: {e}"))?;
    cargo_rustdoc(&manifest, &target)?;
    let after = root.join("after-rustdoc.json");
    fs::copy(&doc_file, &after).map_err(|e| format!("Cannot capture changed nightly rustdoc JSON: {e}"))?;
    let toolchain_after=nightly_version()?;
    if toolchain_before != toolchain_after {
        return Err("Nightly toolchain changed between runs; evidence cannot be compared".into());
    }
    let difference = compare_files(&before, &after)?;
    let report = json!({
        "schema_version":11,
        "kind":"crust_nightly_rustdoc_probe",
        "scenario":scenario.id(),
        "change_description":scenario.edit_description(),
        "generated_by":"cargo +nightly -Z unstable-options rustdoc --output-format json",
        "source_changes_only_in_disposable_fixture":true,
        "nightly_rustc_version":toolchain_before,
        "public_surface_evidence":difference,
        "recompilation_skipped":false,
        "reuse_authorized":false,
    });
    write_new(&root.join("report.json"),
              serde_json::to_string_pretty(&report).map_err(|e|e.to_string())?.as_bytes())?;
    let md = format!("# CRust 11.0 — Nightly rustdoc probe\n\nScenario: `{}`\n\nChange: {}\n\nVerdict: **{}**\n\nAdded: {} | Removed: {} | Changed: {}\n\n**Never use this report to skip recompilation.** Rustdoc's public documentation view is not rustc's public-api compatibility proof.\n",
        scenario.id(), scenario.edit_description(),
        report["public_surface_evidence"]["verdict"],
        report["public_surface_evidence"]["added_count"],
        report["public_surface_evidence"]["removed_count"],
        report["public_surface_evidence"]["changed_count"]);
    write_new(&root.join("report.md"), md.as_bytes())?;
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(name: &str, output: &str) -> Value {
        json!({"name":name,"inner":{"function":{"sig":{"inputs":[],"output":output}}},"span":{"filename":"a.rs"},"docs":"some docs"})
    }
    fn fixture(out: &str) -> Value {
        json!({
            "format_version":50,"root":"0:0","includes_private":false,
            "target":{"triple":"x86_64-unknown-linux-gnu"},
            "index":{"0:0":{"name":"demo"},"0:1":item("f",out)},
            "paths":{"0:1":{"crate_id":0,"kind":"function","path":["demo","f"]},
                "2:7":{"crate_id":2,"kind":"function","path":["external","f"]}}
        })
    }
    #[test]
    fn identical_public_surface_is_not_reuse_proof() {
        let a=fixture("u32"); let result=compare(a.clone(),a).unwrap();
        assert_eq!(result["verdict"],"no_observed_public_surface_change");
        assert_eq!(result["reuse_authorized"],false);
        assert_eq!(result["before_local_paths"],1);
    }
    #[test]
    fn numeric_root_item_id_supported() {
        let mut f=fixture("u32");
        f["root"]=json!(0);
        f["index"].as_object_mut().unwrap().remove("0:0");
        f["index"]["0"]=json!({"name":"demo"});
        assert_eq!(compare(f.clone(),f).unwrap()["verdict"], "no_observed_public_surface_change");
    }
    #[test]
    fn function_signature_change_detected() {
        let result=compare(fixture("u32"),fixture("u64")).unwrap();
        assert_eq!(result["changed_count"],1);
        assert_eq!(result["verdict"],"observed_public_surface_change");
    }
    #[test]
    fn doc_and_span_changes_ignored() {
        let old=fixture("u32"); let mut new=old.clone();
        new["index"]["0:1"]["docs"]=json!("changed docs");
        new["index"]["0:1"]["span"]=json!({"filename":"b.rs"});
        assert_eq!(compare(old,new).unwrap()["changed_count"],0);
    }
    #[test]
    fn added_public_path_detected() {
        let old=fixture("u32"); let mut new=old.clone();
        new["index"]["0:2"]=item("extra","u32");
        new["paths"]["0:2"]=json!({"crate_id":0,"kind":"function","path":["demo","extra"]});
        assert_eq!(compare(old,new).unwrap()["added_count"],1);
    }
    #[test]
    fn incompatible_format_rejected_for_interpretation() {
        let old=fixture("u32"); let mut new=old.clone(); new["format_version"]=json!(51);
        let result=compare(old,new).unwrap();
        assert_eq!(result["verdict"],"incomparable_context");
        assert_eq!(result["reuse_authorized"],false);
    }
    #[test]
    fn missing_details_does_not_claim_unchanged() {
        let mut old=fixture("u32"); old["index"].as_object_mut().unwrap().remove("0:1");
        let result=compare(old.clone(),old).unwrap();
        assert_eq!(result["verdict"],"incomplete_public_surface_evidence");
    }
    #[test]
    fn inclusion_of_private_items_rejected() {
        let mut old=fixture("u32"); old["includes_private"]=json!(true);
        assert!(compare(old,fixture("u32")).is_err());
    }
    #[test]
    fn fresh_root_required_before_running_cargo() {
        let root=std::env::temp_dir();
        assert!(probe(&root, Scenario::PrivateEquivalent).is_err());
    }
    #[test]
    fn reject_empty_local_public_path_set() {
        let mut f=fixture("u32"); f["paths"] = json!({});
        assert!(compare(f,fixture("u32")).is_err());
    }
}
