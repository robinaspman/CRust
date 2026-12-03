//! CRust 9.0: evidence from Cargo's *internal* `.fingerprint` directories.
//!
//! Cargo's fingerprints are NOT stable public APIs, rustc metadata/public-interface
//! hashes, or sufficient evidence for safe downstream reuse. Read-only inspection;
//! only copies bounded snapshots outside the build tree owned by CRust.
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as FmtWrite;
use std::fs::{self, File, OpenOptions};
use std::io::Read;
use std::path::{Path, PathBuf};

pub const COPY_BUDGET_BYTES: u64 = 32 * 1024 * 1024;
const MAX_ENTRIES: usize = 250_000;

#[derive(Debug)]
struct Entry { original: PathBuf, len: u64, kind: &'static str }

#[derive(Debug)]
pub struct Baseline {
    root: PathBuf,
    files: BTreeMap<PathBuf, Entry>,
    captured: BTreeSet<PathBuf>,
    pub copied_bytes: u64,
    pub uncaptured_count: usize,
    skipped_symlinks: usize,
}

#[derive(Debug, Clone)]
pub struct Delta {
    pub path: String,
    pub kind: &'static str,
    pub status: &'static str,
    pub before_bytes: Option<u64>,
    pub after_bytes: Option<u64>,
    /// Best-effort top-level field changes, for Cargo's internal JSON records.
    /// These are *not* descriptions of Rust API or dependency compatibility.
    pub observed_json_field_changes: Vec<String>,
}

#[derive(Debug)]
pub struct Report {
    pub before_count: usize,
    pub after_count: usize,
    pub captured_baseline: usize,
    pub copied_baseline_bytes: u64,
    pub uncaptured_baseline: usize,
    pub symlinks_skipped: usize,
    pub identical: usize,
    pub modified: usize,
    pub added: usize,
    pub removed: usize,
    pub unverified: usize,
    pub deltas: Vec<Delta>,
}

fn file_kind(path: &Path) -> &'static str {
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
    if name.ends_with(".json") { "cargo-internal-json" }
    else if name.starts_with("dep-") { "dependency-record" }
    else if name.starts_with("output-") { "build-output" }
    else if name.ends_with(".timestamp") { "timestamp" }
    else { "unit-record-or-other" }
}

fn inventory(root: &Path) -> Result<(BTreeMap<PathBuf, Entry>, usize), String> {
    let meta = fs::symlink_metadata(root)
        .map_err(|e| format!("Cannot inspect target root {}: {e}", root.display()))?;
    if !meta.is_dir() || meta.file_type().is_symlink() {
        return Err(format!("Expected a real Cargo target directory: {}", root.display()));
    }
    let mut files = BTreeMap::new();
    let mut skipped = 0;
    let mut visited = 0usize;
    let mut stack = vec![(root.to_path_buf(), false)];
    while let Some((dir, inside_fp)) = stack.pop() {
        for item in fs::read_dir(&dir).map_err(|e| format!("Reading {}: {e}",dir.display()))? {
            let item = item.map_err(|e| format!("Reading directory entry: {e}"))?;
            visited += 1;
            if visited > MAX_ENTRIES { return Err("Fingerprint scan exceeded 250000 filesystem entries".into()); }
            let path = item.path();
            let metadata = fs::symlink_metadata(&path)
                .map_err(|e| format!("Inspecting {}: {e}",path.display()))?;
            if metadata.file_type().is_symlink() { skipped += 1; continue; }
            if metadata.is_dir() {
                // Target layout can contain nested target triples, profile names,
                // and multiple Cargo build directories; never follow links.
                let this_is_fp = item.file_name().to_string_lossy() == ".fingerprint";
                stack.push((path, inside_fp || this_is_fp));
                continue;
            }
            if !inside_fp || !metadata.is_file() { continue; }
            let rel = path.strip_prefix(root).map_err(|e| e.to_string())?.to_path_buf();
            files.insert(rel, Entry { original: path.clone(), len: metadata.len(), kind: file_kind(&path) });
        }
    }
    Ok((files, skipped))
}

fn copy_exact(source: &Path, dest: &Path, expected_bytes: u64) -> Result<(), String> {
    let parent = dest.parent().ok_or("Fingerprint snapshot output has no parent")?;
    fs::create_dir_all(parent).map_err(|e| format!("Creating snapshot parent: {e}"))?;
    let mut writer = OpenOptions::new().write(true).create_new(true).open(dest)
        .map_err(|e| format!("Refusing snapshot overwrite {}: {e}",dest.display()))?;
    let mut reader = File::open(source).map_err(|e| format!("Reading {}: {e}",source.display()))?;
    let count = std::io::copy(&mut reader, &mut writer).map_err(|e| e.to_string())?;
    if count != expected_bytes { return Err(format!("File changed during snapshot: {}", source.display())); }
    Ok(())
}

pub fn capture(cache: &Path, destination: &Path, max_bytes: u64) -> Result<Baseline, String> {
    let canonical_cache = fs::canonicalize(cache)
        .map_err(|e| format!("Canonicalizing Cargo target directory: {e}"))?;
    let parent = destination.parent().ok_or("Fingerprint capture destination needs a parent")?;
    fs::create_dir_all(parent).map_err(|e| format!("Creating CRust evidence parent: {e}"))?;
    let canonical_parent = fs::canonicalize(parent).map_err(|e| e.to_string())?;
    if canonical_parent.starts_with(&canonical_cache) {
        return Err("Fingerprint snapshots cannot be located inside the Cargo build directory".into());
    }
    let (files, skipped_symlinks) = inventory(cache)?;
    fs::create_dir(destination)
        .map_err(|e| format!("Fingerprint snapshot requires NEW directory {}: {e}",destination.display()))?;
    let mut captured = BTreeSet::new();
    let mut copied_bytes = 0u64;
    let mut uncaptured_count = 0usize;
    for (rel, entry) in &files {
        if entry.len > max_bytes.saturating_sub(copied_bytes) {
            uncaptured_count += 1;
            continue;
        }
        copy_exact(&entry.original, &destination.join(rel), entry.len)?;
        copied_bytes += entry.len;
        captured.insert(rel.clone());
    }
    Ok(Baseline { root:destination.to_path_buf(),files,captured,copied_bytes,
        uncaptured_count,skipped_symlinks })
}

fn equal_bytes(left: &Path, right: &Path) -> Result<bool, String> {
    let mut a = File::open(left).map_err(|e| format!("Reading {}: {e}",left.display()))?;
    let mut b = File::open(right).map_err(|e| format!("Reading {}: {e}",right.display()))?;
    if a.metadata().map_err(|e|e.to_string())?.len() != b.metadata().map_err(|e|e.to_string())?.len() { return Ok(false); }
    let mut x = [0u8; 64*1024];
    let mut y = [0u8; 64*1024];
    loop {
        let n = a.read(&mut x).map_err(|e|e.to_string())?;
        let m = b.read(&mut y).map_err(|e|e.to_string())?;
        if n != m || x[..n] != y[..m] { return Ok(false); }
        if n == 0 { return Ok(true); }
    }
}

fn json_fields_changed(before: &Path, after: &Path, limit: u64) -> Vec<String> {
    // This is intentionally best effort. No assumptions about the internal JSON
    // schema; no record values or secrets are exported, only changing field names.
    let Ok(a_len) = fs::metadata(before).map(|m|m.len()) else { return Vec::new() };
    let Ok(b_len) = fs::metadata(after).map(|m|m.len()) else { return Vec::new() };
    if a_len > limit || b_len > limit { return Vec::new(); }
    let Ok(a) = fs::read(before) else { return Vec::new() };
    let Ok(b) = fs::read(after) else { return Vec::new() };
    let Ok(a_json) = serde_json::from_slice::<Value>(&a) else { return Vec::new() };
    let Ok(b_json) = serde_json::from_slice::<Value>(&b) else { return Vec::new() };
    let (Some(a_obj),Some(b_obj)) = (a_json.as_object(),b_json.as_object()) else { return Vec::new() };
    let keys: BTreeSet<_> = a_obj.keys().chain(b_obj.keys()).collect();
    keys.into_iter().filter(|k| a_obj.get(*k) != b_obj.get(*k)).cloned().collect()
}

pub fn compare(baseline: &Baseline, after_root: &Path) -> Result<Report, String> {
    let (after, skipped_after) = inventory(after_root)?;
    let mut report = Report {
        before_count: baseline.files.len(), after_count:after.len(),
        captured_baseline:baseline.captured.len(), copied_baseline_bytes:baseline.copied_bytes,
        uncaptured_baseline:baseline.uncaptured_count,
        symlinks_skipped:baseline.skipped_symlinks + skipped_after,
        identical:0,modified:0,added:0,removed:0,unverified:0,deltas:Vec::new(),
    };
    let names: BTreeSet<PathBuf> = baseline.files.keys().chain(after.keys()).cloned().collect();
    for rel in names {
        let old = baseline.files.get(&rel);
        let new = after.get(&rel);
        let mut fields = Vec::new();
        let status = match (old,new) {
            (None,Some(_)) => {report.added += 1;"added"},
            (Some(_),None) => {report.removed += 1;"removed"},
            (Some(_),Some(_)) if !baseline.captured.contains(&rel) => {report.unverified += 1;"unverified"},
            (Some(o),Some(n)) => {
                let before_path = baseline.root.join(&rel);
                if o.len == n.len && equal_bytes(&before_path, &n.original)? {
                    report.identical += 1;"byte-identical"
                } else {
                    report.modified += 1;
                    if o.kind == "cargo-internal-json" {
                        fields = json_fields_changed(&before_path, &n.original,1024*1024);
                    }
                    "modified"
                }
            },
            (None,None) => unreachable!(),
        };
        if status != "byte-identical" {
            let entry = old.or(new).expect("difference must have a file");
            report.deltas.push(Delta {
                path:rel.to_string_lossy().to_string(),kind:entry.kind,status,
                before_bytes:old.map(|e|e.len),after_bytes:new.map(|e|e.len),
                observed_json_field_changes:fields,
            });
        }
    }
    Ok(report)
}

pub fn as_json(r: &Report) -> Value {
    json!({
        "schema_version":9,"kind":"crust_cargo_fingerprint_evidence",
        "before_records":r.before_count,"after_records":r.after_count,
        "captured_baseline_records":r.captured_baseline,"captured_baseline_bytes":r.copied_baseline_bytes,
        "uncaptured_baseline_records":r.uncaptured_baseline,"symlinks_skipped":r.symlinks_skipped,
        "byte_identical_records":r.identical,"modified_records":r.modified,
        "added_records":r.added,"removed_records":r.removed,"unverified_records":r.unverified,
        "changes":r.deltas.iter().map(|d|json!({"path":d.path,"kind":d.kind,
            "status":d.status,"before_bytes":d.before_bytes,"after_bytes":d.after_bytes,
            "observed_json_field_changes":d.observed_json_field_changes})).collect::<Vec<_>>(),
        "warning":"These are Cargo's private/unstable fingerprint files and inferred JSON field diffs, NOT rustc public interface hashes, semantic changes, ABI compatibility proofs, or permission to skip compilation. New paths may be normal Cargo artifact naming changes."
    })
}

pub fn as_markdown(report: &Report, scenario: &str) -> String {
    let mut md = format!("# CRust 9.0 — Cargo Fingerprint Evidence\n\nScenario: `{}`\n\n",scenario.replace('`',"'"));
    writeln!(&mut md,"Before records: {}. After records: {}. Baseline copied: {} bytes (limit {} bytes).\n",
        report.before_count,report.after_count,report.copied_baseline_bytes,COPY_BUDGET_BYTES).unwrap();
    writeln!(&mut md,"Byte-identical: {}; Modified: {}; Added: {}; Removed: {}; Unverified: {}. Symlinks skipped: {}.\n",
        report.identical,report.modified,report.added,report.removed,report.unverified,report.symlinks_skipped).unwrap();
    md.push_str("| Internal Cargo record | Classification | Result | Changed JSON fields |\n|---|---|---|---|\n");
    for d in &report.deltas {
        let safe = d.path.replace('|',"\\|").replace('`',"'").replace('\n'," ");
        writeln!(&mut md,"| `{}` | {} | {} | {} |",safe,d.kind,d.status,
            if d.observed_json_field_changes.is_empty() {"—".to_string()} else {d.observed_json_field_changes.join(", ")}).unwrap();
    }
    md.push_str("\n**Research only.** Cargo fingerprints are private, toolchain-specific cache invalidation data. A file changing does NOT prove that a Rust public API changed. CRust never bypasses Cargo's rebuild decisions.\n");
    md
}

pub fn inspect_json(root: &Path) -> Result<Value, String> {
    let (files, skipped) = inventory(root)?;
    let mut by_kind = BTreeMap::<String,(u64,u64)>::new();
    let mut total_bytes = 0u64;
    for item in files.values() {
        total_bytes = total_bytes.saturating_add(item.len);
        let entry = by_kind.entry(item.kind.into()).or_default();
        entry.0 += 1;
        entry.1 = entry.1.saturating_add(item.len);
    }
    Ok(json!({"schema_version":9,"kind":"crust_cargo_fingerprint_inventory",
        "target":root.display().to_string(),"records":files.len(),"logical_bytes":total_bytes,
        "symlinks_skipped":skipped,
        "by_kind":by_kind.iter().map(|(k,(n,bytes))|(k.clone(),json!({"records":n,"bytes":bytes}))).collect::<serde_json::Map<String,Value>>(),
        "warning":"Read-only inventory of private Cargo cache records. Counts may differ between toolchains; not a compatibility analysis."}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime,UNIX_EPOCH};
    fn root() -> PathBuf {
        let ns = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("crust-fp-{}-{ns}", std::process::id()));
        fs::create_dir(&dir).unwrap();dir
    }
    fn sample(root: &Path) -> PathBuf {
        let file = root.join("cache/debug/.fingerprint/core-abc/lib-core.json");
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(&file, br#"{"deps":[1],"rustc":8,"profile":3}"#).unwrap();file
    }
    #[test]
    fn inspect_only_fingerprint_directories() {
        let dir=root();let cache=dir.join("cache");fs::create_dir(&cache).unwrap();
        sample(&dir);
        fs::write(cache.join("ignored.json"),b"x").unwrap();
        let result=inspect_json(&cache).unwrap();
        assert_eq!(result["records"],1);
        assert_eq!(result["by_kind"]["cargo-internal-json"]["records"],1);
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn detects_changed_json_field_names() {
        let dir=root();let cache=dir.join("cache");let file=sample(&dir);
        let snapshot=capture(&cache,&dir.join("before"),1024).unwrap();
        fs::write(&file,br#"{"deps":[2],"rustc":8,"profile":3}"#).unwrap();
        let result=compare(&snapshot,&cache).unwrap();
        assert_eq!(result.modified,1);
        assert_eq!(result.deltas[0].observed_json_field_changes,vec!["deps"]);
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn unchanged_records_are_byte_verified() {
        let dir=root();let cache=dir.join("cache");sample(&dir);
        let snapshot=capture(&cache,&dir.join("before"),1024).unwrap();
        let result=compare(&snapshot,&cache).unwrap();
        assert_eq!(result.identical,1);assert_eq!(result.modified,0);
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn unverified_when_copy_budget_too_small() {
        let dir=root();let cache=dir.join("cache");let file=sample(&dir);
        let snapshot=capture(&cache,&dir.join("before"),1).unwrap();
        fs::write(&file,b"changed").unwrap();
        let result=compare(&snapshot,&cache).unwrap();
        assert_eq!(result.unverified,1);assert_eq!(result.modified,0);
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn new_and_removed_fingerprint_records() {
        let dir=root();let cache=dir.join("cache");let file=sample(&dir);
        let snapshot=capture(&cache,&dir.join("before"),1024).unwrap();
        fs::remove_file(file).unwrap();
        let extra=cache.join("debug/.fingerprint/other-xyz/lib-other");
        fs::create_dir_all(extra.parent().unwrap()).unwrap();fs::write(extra,b"hash").unwrap();
        let report=compare(&snapshot,&cache).unwrap();
        assert_eq!(report.removed,1);assert_eq!(report.added,1);
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn rejects_existing_destination_and_snapshot_inside_cache() {
        let dir=root();let cache=dir.join("cache");sample(&dir);
        let snapshot=capture(&cache,&dir.join("before"),1024).unwrap();
        assert_eq!(snapshot.captured.len(),1);
        assert!(capture(&cache,&dir.join("before"),1024).is_err());
        assert!(capture(&cache,&cache.join("evidence"),1024).is_err());
        fs::remove_dir_all(dir).unwrap();
    }
    #[cfg(unix)]
    #[test]
    fn never_follows_symbolic_links() {
        use std::os::unix::fs::symlink;
        let dir=root();let cache=dir.join("cache");sample(&dir);
        let external=dir.join("secret.json");fs::write(&external,b"sensitive").unwrap();
        symlink(&external,cache.join("debug/.fingerprint/core-abc/secret.json")).unwrap();
        let result=inspect_json(&cache).unwrap();
        assert_eq!(result["records"],1);
        assert_eq!(result["symlinks_skipped"],1);
        fs::remove_dir_all(dir).unwrap();
    }
}
