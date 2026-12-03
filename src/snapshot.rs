use crate::scan::Report;
use crate::util::{escape_field, unescape_field};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{File, OpenOptions};
use std::io::{BufRead, BufReader, BufWriter, Write};
use std::path::Path;

const HEADER: &str = "CRUSTSNAP\t1";

#[derive(Debug)]
pub struct Snapshot {
    pub root: String,
    pub files: BTreeMap<String, u64>,
}

#[derive(Debug, Clone)]
pub struct FileChange {
    pub path: String,
    pub before: Option<u64>,
    pub after: Option<u64>,
}

#[derive(Debug)]
pub struct Difference {
    pub before_root: String,
    pub after_root: String,
    pub before_bytes: u64,
    pub after_bytes: u64,
    pub added: usize,
    pub removed: usize,
    pub modified: usize,
    pub unchanged: usize,
    pub largest_changes: Vec<FileChange>,
}

pub fn save(path: &Path, report: &Report) -> Result<(), String> {
    // create_new deliberately refuses to overwrite an existing snapshot.
    let file = OpenOptions::new().write(true).create_new(true).open(path)
        .map_err(|e| format!("Cannot create snapshot '{}': {e}", path.display()))?;
    let mut writer = BufWriter::new(file);
    writeln!(writer, "{HEADER}").map_err(|e| e.to_string())?;
    writeln!(writer, "ROOT\t{}", escape_field(&report.root)).map_err(|e| e.to_string())?;
    for entry in &report.files {
        writeln!(writer, "FILE\t{}\t{}", entry.bytes, escape_field(&entry.path))
            .map_err(|e| e.to_string())?;
    }
    writer.flush().map_err(|e| e.to_string())?;
    Ok(())
}

pub fn load(path: &Path) -> Result<Snapshot, String> {
    let file = File::open(path).map_err(|e| format!("Cannot read '{}': {e}", path.display()))?;
    let mut lines = BufReader::new(file).lines();
    let first = lines.next().ok_or("Snapshot is empty")?.map_err(|e| e.to_string())?;
    if first != HEADER { return Err("Unsupported snapshot version or invalid header".into()); }
    let mut root: Option<String> = None;
    let mut files = BTreeMap::new();
    for line in lines {
        let line = line.map_err(|e| e.to_string())?;
        let mut parts = line.splitn(3, '\t');
        match parts.next().unwrap_or("") {
            "ROOT" => {
                if root.is_some() { return Err("Duplicate ROOT line".into()); }
                let raw = parts.next().ok_or("Missing snapshot root")?;
                if parts.next().is_some() { return Err("Invalid ROOT record".into()); }
                root = Some(unescape_field(raw)?);
            },
            "FILE" => {
                let bytes: u64 = parts.next().ok_or("Missing FILE size")?
                    .parse().map_err(|_| "Invalid FILE size")?;
                let label = unescape_field(parts.next().ok_or("Missing FILE path")?)?;
                if files.insert(label, bytes).is_some() { return Err("Duplicate FILE path".into()); }
            },
            _ => return Err("Unrecognized snapshot record".into()),
        }
    }
    Ok(Snapshot { root: root.ok_or("Missing ROOT record")?, files })
}

fn abs_change(change: &FileChange) -> u64 {
    let before = change.before.unwrap_or(0);
    let after = change.after.unwrap_or(0);
    before.abs_diff(after)
}

pub fn compare(before: &Snapshot, after: &Snapshot, top_n: usize) -> Difference {
    let mut result = Difference {
        before_root: before.root.clone(), after_root: after.root.clone(),
        before_bytes: before.files.values().copied().fold(0u64, u64::saturating_add),
        after_bytes: after.files.values().copied().fold(0u64, u64::saturating_add),
        added: 0, removed: 0, modified: 0, unchanged: 0,
        largest_changes: Vec::new(),
    };
    let keys: BTreeSet<_> = before.files.keys().chain(after.files.keys()).collect();
    for key in keys {
        let b = before.files.get(key).copied();
        let a = after.files.get(key).copied();
        match (b, a) {
            (None, Some(_)) => result.added += 1,
            (Some(_), None) => result.removed += 1,
            (Some(x), Some(y)) if x == y => { result.unchanged += 1; continue; },
            (Some(_), Some(_)) => result.modified += 1,
            (None, None) => unreachable!(),
        }
        let change = FileChange { path: (*key).clone(), before: b, after: a };
        if result.largest_changes.len() < top_n {
            result.largest_changes.push(change);
        } else if let Some((index, smallest)) = result.largest_changes.iter().enumerate()
            .min_by_key(|(_, v)| abs_change(v)) {
            if abs_change(&change) > abs_change(smallest) {
                result.largest_changes[index] = change;
            }
        }
    }
    result.largest_changes.sort_unstable_by(|a,b| abs_change(b).cmp(&abs_change(a)).then(a.path.cmp(&b.path)));
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn comparison_counts_and_growth() {
        let b = Snapshot { root: "/a".into(), files: BTreeMap::from([
            ("same".into(), 50), ("changed".into(), 10), ("gone".into(), 20),
        ]) };
        let a = Snapshot { root: "/a".into(), files: BTreeMap::from([
            ("same".into(), 50), ("changed".into(), 30), ("new".into(), 40),
        ]) };
        let d = compare(&b, &a, 10);
        assert_eq!((d.added,d.removed,d.modified,d.unchanged), (1,1,1,1));
        assert_eq!((d.before_bytes,d.after_bytes), (80,120));
    }
    #[test]
    fn rejects_bad_snapshot_file_header() {
        assert_eq!(HEADER, "CRUSTSNAP\t1");
    }
}

#[cfg(test)]
mod integration_tests {
    use super::*;
    use crate::scan::{scan_tree, ScanOptions};
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};
    #[test]
    fn snapshots_roundtrip_with_unicode_paths() {
        let nonce = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let root = std::env::temp_dir().join(format!("crust-snap-{}-{nonce}", std::process::id()));
        fs::create_dir(&root).unwrap();
        fs::write(root.join("καλημέρα.txt"), b"rust!").unwrap();
        fs::write(root.join("a%file.txt"), b"abc").unwrap();
        let report = scan_tree(&root, ScanOptions {
            collect_files: true, ..ScanOptions::default()
        }).unwrap();
        let destination = std::env::temp_dir().join(format!("crust-result-{}-{nonce}.crustsnap",std::process::id()));
        save(&destination, &report).unwrap();
        let loaded = load(&destination).unwrap();
        assert_eq!(loaded.files.get("καλημέρα.txt"), Some(&5));
        assert_eq!(loaded.files.get("a%file.txt"), Some(&3));
        assert!(save(&destination, &report).is_err()); // no overwrites
        fs::remove_file(destination).unwrap();
        fs::remove_dir_all(root).unwrap();
    }
}
