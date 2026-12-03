//! CRust 8.0: evidence from actual compiler artifacts, not signatures or
//! guessed API hashes. Copies selected baseline files into a CRust-owned
//! experiment directory, then compares them byte-for-byte after an edit.
//!
//! This is NOT a public-interface hash and NEVER authorizes skipping builds.
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File, OpenOptions};
use std::io::Read;
use std::path::{Path, PathBuf};

pub const COPY_BUDGET_BYTES: u64 = 128 * 1024 * 1024;

#[derive(Debug)]
struct FileInfo { path: PathBuf, len: u64, category: &'static str }

#[derive(Debug)]
pub struct Baseline {
    root: PathBuf,
    files: BTreeMap<PathBuf, FileInfo>,
    captured: BTreeSet<PathBuf>,
    pub copied_bytes: u64,
    pub uncaptured_count: usize,
    pub uncaptured_bytes: u64,
    pub symlinks_skipped: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    pub path: String,
    pub category: String,
    pub status: &'static str,
    pub before_bytes: Option<u64>,
    pub after_bytes: Option<u64>,
}

#[derive(Debug)]
pub struct Report {
    pub before_files: usize,
    pub after_files: usize,
    pub captured_baseline_files: usize,
    pub copied_baseline_bytes: u64,
    pub uncaptured_baseline_files: usize,
    pub uncaptured_baseline_bytes: u64,
    pub identical: usize,
    pub modified: usize,
    pub added: usize,
    pub removed: usize,
    pub unverified: usize,
    pub symlinks_skipped: u64,
    pub changes: Vec<Change>,
}

fn artifact_category(path: &Path) -> Option<&'static str> {
    match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
        "rmeta" => Some("metadata"),
        "rlib" => Some("rust-library"),
        "o" | "obj" | "bc" => Some("object-code"),
        "a" | "so" | "dylib" | "dll" | "exe" | "wasm" => Some("binary-or-native-library"),
        _ => None,
    }
}

fn inventory(root: &Path) -> Result<(BTreeMap<PathBuf, FileInfo>, u64), String> {
    let root_meta = fs::symlink_metadata(root)
        .map_err(|e| format!("Artifact root {} unavailable: {e}", root.display()))?;
    if !root_meta.is_dir() || root_meta.file_type().is_symlink() {
        return Err(format!("Artifact root must be a real directory: {}",root.display()));
    }
    let mut entries = BTreeMap::new();
    let mut skipped = 0u64;
    let mut pending = vec![root.to_path_buf()];
    let mut visited = 0usize;
    while let Some(dir) = pending.pop() {
        for entry in fs::read_dir(&dir).map_err(|e| format!("Reading {}: {e}",dir.display()))? {
            let entry = entry.map_err(|e| format!("Reading directory entry: {e}"))?;
            visited += 1;
            if visited > 250_000 { return Err("Artifact inventory refused more than 250000 filesystem entries".into()); }
            let path = entry.path();
            // Never descend into symlinks (including symlinks to external trees).
            let meta = fs::symlink_metadata(&path).map_err(|e| format!("Inspecting {}: {e}",path.display()))?;
            if meta.file_type().is_symlink() { skipped += 1; continue; }
            if meta.is_dir() { pending.push(path); continue; }
            if !meta.is_file() { continue; }
            let Some(category) = artifact_category(&path) else { continue };
            let relative = path.strip_prefix(root).map_err(|e| e.to_string())?.to_path_buf();
            entries.insert(relative, FileInfo { path, len: meta.len(), category });
        }
    }
    Ok((entries, skipped))
}

/// Capture a bounded selection, retaining the complete original artifact list.
/// The snapshot directory must be NEW. If anything cannot be copied we report
/// an incomplete capture instead of inferring equality or change.
pub fn capture(cache: &Path, destination: &Path, max_bytes: u64) -> Result<Baseline, String> {
    if !cache.is_dir() { return Err("Cargo artifact directory does not exist".into()); }
    // Prevent accidentally creating snapshots inside the input cache.
    let canonical_cache = fs::canonicalize(cache).map_err(|e| e.to_string())?;
    let dest_parent = destination.parent().ok_or("Snapshot destination requires a parent")?;
    fs::create_dir_all(dest_parent).map_err(|e| format!("Creating evidence parent: {e}"))?;
    let canonical_parent = fs::canonicalize(dest_parent).map_err(|e| e.to_string())?;
    if canonical_parent.starts_with(&canonical_cache) {
        return Err("Snapshot must be outside the Cargo target directory".into());
    }
    let (files, symlinks_skipped) = inventory(cache)?;
    fs::create_dir(destination).map_err(|e| format!("Artifact snapshot requires NEW directory: {e}"))?;
    let mut copied_bytes = 0u64;
    let mut uncaptured_bytes = 0u64;
    let mut uncaptured_count = 0usize;
    let mut captured = BTreeSet::new();
    for (relative, info) in &files {
        if info.len > max_bytes.saturating_sub(copied_bytes) {
            uncaptured_count += 1;
            uncaptured_bytes = uncaptured_bytes.saturating_add(info.len);
            continue;
        }
        let output = destination.join(relative);
        fs::create_dir_all(output.parent().ok_or("Invalid evidence file path")?)
            .map_err(|e| format!("Creating evidence directory: {e}"))?;
        // create_new ensures that a preexisting/symlink destination is never followed.
        let mut out = OpenOptions::new().write(true).create_new(true).open(&output)
            .map_err(|e| format!("Refusing evidence overwrite {}: {e}", output.display()))?;
        let mut input = File::open(&info.path).map_err(|e| format!("Opening {}: {e}",info.path.display()))?;
        let copied = std::io::copy(&mut input, &mut out)
            .map_err(|e| format!("Capturing {}: {e}",relative.display()))?;
        if copied != info.len { return Err(format!("Artifact changed while capturing: {}",relative.display())); }
        copied_bytes += copied;
        captured.insert(relative.to_path_buf());
    }
    Ok(Baseline { root:destination.to_path_buf(), files, captured, copied_bytes,
        uncaptured_count, uncaptured_bytes, symlinks_skipped })
}

fn exactly_equal(first: &Path, second: &Path) -> Result<bool, String> {
    let mut a = File::open(first).map_err(|e|format!("Opening {}: {e}",first.display()))?;
    let mut b = File::open(second).map_err(|e|format!("Opening {}: {e}",second.display()))?;
    if a.metadata().map_err(|e|e.to_string())?.len() != b.metadata().map_err(|e|e.to_string())?.len() { return Ok(false); }
    let mut left = [0u8; 64 * 1024];
    let mut right = [0u8; 64 * 1024];
    loop {
        let n = a.read(&mut left).map_err(|e| e.to_string())?;
        let m = b.read(&mut right).map_err(|e| e.to_string())?;
        if n != m || left[..n] != right[..m] { return Ok(false); }
        if n == 0 { return Ok(true); }
    }
}

pub fn compare(baseline: &Baseline, cache: &Path) -> Result<Report, String> {
    let (after, skipped_after) = inventory(cache)?;
    let mut report = Report {
        before_files: baseline.files.len(), after_files: after.len(),
        captured_baseline_files: baseline.captured.len(), copied_baseline_bytes: baseline.copied_bytes,
        uncaptured_baseline_files: baseline.uncaptured_count, uncaptured_baseline_bytes: baseline.uncaptured_bytes,
        identical: 0, modified: 0, added: 0, removed: 0, unverified: 0,
        symlinks_skipped: baseline.symlinks_skipped + skipped_after,
        changes: Vec::new(),
    };
    let all: BTreeSet<PathBuf> = baseline.files.keys().chain(after.keys()).cloned().collect();
    for relative in all {
        let old = baseline.files.get(&relative);
        let new = after.get(&relative);
        let status = match (old,new) {
            (None,Some(_)) => { report.added += 1; "added" },
            (Some(_),None) => { report.removed += 1; "removed" },
            (Some(_),Some(_)) if !baseline.captured.contains(&relative) => {
                report.unverified += 1; "unverified"
            },
            (Some(a),Some(b)) => {
                if a.len == b.len && exactly_equal(&baseline.root.join(&relative), &b.path)? {
                    report.identical += 1; "byte-identical"
                } else { report.modified += 1; "modified" }
            },
            (None,None) => unreachable!(),
        };
        if status != "byte-identical" {
            report.changes.push(Change { path:relative.to_string_lossy().to_string(),
                category: old.or(new).unwrap().category.into(), status,
                before_bytes:old.map(|f| f.len), after_bytes:new.map(|f| f.len), });
        }
    }
    Ok(report)
}

pub fn as_json(report: &Report) -> Value {
    let changed = report.changes.iter().map(|c| json!({
        "path":c.path,"category":c.category,"status":c.status,
        "before_bytes":c.before_bytes,"after_bytes":c.after_bytes,
    })).collect::<Vec<_>>();
    json!({
        "kind":"crust_compiler_artifact_evidence", "schema_version":8,
        "before_artifact_files":report.before_files, "after_artifact_files":report.after_files,
        "captured_baseline_files":report.captured_baseline_files,
        "captured_baseline_bytes":report.copied_baseline_bytes,
        "uncaptured_baseline_files":report.uncaptured_baseline_files,
        "uncaptured_baseline_bytes":report.uncaptured_baseline_bytes,
        "byte_identical_files":report.identical, "modified_files":report.modified,
        "added_files":report.added,"removed_files":report.removed,
        "unverified_files":report.unverified,"symlinks_skipped":report.symlinks_skipped,
        "changes":changed,
        "warning":"Exact artifact byte equality is not a public-interface fingerprint, ABI check or proof of safe recompilation skipping. Missing artifacts may reflect Cargo retention and cache naming; build inputs may be outside the target directory."
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};
    fn root() -> PathBuf {
        let id = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let root = std::env::temp_dir().join(format!("crust-v8-artifact-{}-{id}",std::process::id()));
        fs::create_dir(&root).unwrap(); root
    }
    #[test]
    fn tracks_same_size_changes_and_ignores_non_artifacts() {
        let dir = root(); let target=dir.join("cache"); fs::create_dir(&target).unwrap();
        fs::write(target.join("one.rmeta"),b"abcd").unwrap();
        fs::write(target.join("same.rlib"),b"xyz").unwrap();
        fs::write(target.join("removed.o"),b"remove").unwrap();
        fs::write(target.join("text.txt"),b"ignore").unwrap();
        let baseline = capture(&target,&dir.join("snapshot"),1024).unwrap();
        fs::write(target.join("one.rmeta"),b"abce").unwrap();
        fs::remove_file(target.join("removed.o")).unwrap();
        fs::write(target.join("added.o"),b"new").unwrap();
        let result=compare(&baseline,&target).unwrap();
        assert_eq!((result.identical,result.modified,result.added,result.removed,result.unverified),(1,1,1,1,0));
        assert!(result.changes.iter().any(|c|c.path=="one.rmeta" && c.status=="modified"));
        assert!(!result.changes.iter().any(|c|c.path=="text.txt"));
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn snapshot_budget_is_explicitly_incomplete() {
        let dir=root(); let target=dir.join("cache"); fs::create_dir(&target).unwrap();
        fs::write(target.join("large.rmeta"),b"01234567").unwrap();
        let baseline=capture(&target,&dir.join("evidence"),4).unwrap();
        assert_eq!(baseline.uncaptured_count,1);
        let result=compare(&baseline,&target).unwrap();
        assert_eq!(result.unverified,1); assert_eq!(result.identical,0);
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn refuses_reusing_evidence_path_and_input_cache() {
        let dir=root();let cache=dir.join("cache");fs::create_dir(&cache).unwrap();
        let evidence=dir.join("capture");capture(&cache,&evidence,1024).unwrap();
        assert!(capture(&cache,&evidence,1024).is_err());
        assert!(capture(&cache,&cache.join("evidence"),1024).is_err());
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn stable_identical_metadata_is_byte_verified() {
        let dir=root();let cache=dir.join("cache");fs::create_dir(&cache).unwrap();
        fs::write(cache.join("a.rmeta"),b"data").unwrap();
        let baseline=capture(&cache,&dir.join("old"),1024).unwrap();
        assert_eq!(compare(&baseline,&cache).unwrap().identical,1);
        fs::remove_dir_all(dir).unwrap();
    }
    #[cfg(unix)]
    #[test]
    fn skips_symlinked_artifacts_and_directories() {
        use std::os::unix::fs::symlink;
        let dir=root(); let cache=dir.join("cache");fs::create_dir(&cache).unwrap();
        fs::write(dir.join("secret.rmeta"),b"outside").unwrap();
        symlink(dir.join("secret.rmeta"),cache.join("secret.rmeta")).unwrap();
        symlink(&dir,cache.join("external-folder")).unwrap();
        let baseline=capture(&cache,&dir.join("evidence"),1024).unwrap();
        assert_eq!(baseline.files.len(),0);assert_eq!(baseline.symlinks_skipped,2);
        fs::remove_dir_all(dir).unwrap();
    }
}
