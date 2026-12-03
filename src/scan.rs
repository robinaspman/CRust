use crate::util;
use std::collections::{BTreeMap, HashSet};
use std::fs::{self, File, Metadata};
use std::io::{self, Read};
use std::path::{Component, Path, PathBuf};

#[cfg(unix)]
use std::os::unix::fs::MetadataExt;

#[derive(Clone, Debug)]
pub struct FileEntry {
    pub path: String,
    pub bytes: u64,
}

#[derive(Debug)]
struct Candidate {
    path: PathBuf,
    label: String,
    bytes: u64,
}

#[derive(Debug, Clone)]
pub struct DuplicateGroup {
    pub bytes_per_file: u64,
    pub files: Vec<String>,
}

#[derive(Debug)]
pub struct Report {
    pub root: String,
    pub logical_bytes: u64,
    pub allocated_bytes: Option<u64>,
    pub file_count: u64,
    pub directory_count: u64,
    pub symlinks_skipped: u64,
    pub unreadable_entries: u64,
    pub by_top: BTreeMap<String, u64>,
    pub by_type: BTreeMap<String, u64>,
    pub by_extension: BTreeMap<String, u64>,
    pub largest: Vec<FileEntry>,
    pub files: Vec<FileEntry>,
    pub duplicate_groups: Vec<DuplicateGroup>,
    pub duplicate_savings_bytes: u64,
    pub duplicate_compared_bytes: u64,
    pub duplicate_incomplete: bool,
    pub duplicates_scanned: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct ScanOptions {
    pub collect_files: bool,
    pub detect_duplicates: bool,
    pub compare_read_limit: u64,
    pub minimum_duplicate_bytes: u64,
    pub top_n: usize,
}

impl Default for ScanOptions {
    fn default() -> Self {
        Self {
            collect_files: false,
            detect_duplicates: false,
            compare_read_limit: 512 * 1024 * 1024,
            minimum_duplicate_bytes: 1024 * 1024,
            top_n: 15,
        }
    }
}

fn path_type(path: &Path) -> &'static str {
    let parts: Vec<_> = path.components().filter_map(|x| match x {
        Component::Normal(value) => Some(value.to_string_lossy().to_string()),
        _ => None,
    }).collect();
    // Heuristics only. Cargo 1.100 can reorganize intermediate build dirs.
    if parts.iter().any(|x| x == "incremental") { "incremental" }
    else if parts.iter().any(|x| x == ".fingerprint") { "fingerprints" }
    else if parts.iter().any(|x| x == "build") { "build_scripts" }
    else if parts.iter().any(|x| x == "deps") { "dependency_artifacts" }
    else if parts.iter().any(|x| x == "doc") { "documentation" }
    else if parts.iter().any(|x| x == "examples") { "examples" }
    else if path.extension().map(|x| x == "rmeta").unwrap_or(false) { "rust_metadata" }
    else if path.extension().map(|x| x == "rlib").unwrap_or(false) { "rust_libraries" }
    else { "other" }
}

#[cfg(unix)]
fn allocation_and_id(md: &Metadata) -> (Option<u64>, Option<(u64,u64)>) {
    (Some(md.blocks().saturating_mul(512)), Some((md.dev(), md.ino())))
}

#[cfg(not(unix))]
fn allocation_and_id(_md: &Metadata) -> (Option<u64>, Option<(u64,u64)>) {
    (None, None)
}

fn top_name(relative: &Path) -> String {
    let mut it = relative.components();
    let first = it.next();
    if it.next().is_none() { return "(root)".into(); }
    match first {
        Some(Component::Normal(name)) => name.to_string_lossy().into_owned(),
        _ => "(root)".into(),
    }
}

fn keep_largest(list: &mut Vec<FileEntry>, next: FileEntry, limit: usize) {
    if list.len() < limit {
        list.push(next);
    } else if let Some((index, smallest)) = list.iter().enumerate()
        .min_by(|(_, a), (_, b)| a.bytes.cmp(&b.bytes).then_with(|| b.path.cmp(&a.path))) {
        if next.bytes > smallest.bytes || (next.bytes == smallest.bytes && next.path < smallest.path) {
            list[index] = next;
        }
    }
}

pub fn scan_tree(input: &Path, opts: ScanOptions) -> Result<Report, String> {
    let root = input.canonicalize().map_err(|e| format!("Cannot open '{}': {e}", input.display()))?;
    if !root.is_dir() { return Err(format!("Not a directory: {}", root.display())); }
    let mut report = Report {
        root: root.to_string_lossy().into_owned(), logical_bytes: 0,
        allocated_bytes: if cfg!(unix) { Some(0) } else { None },
        file_count: 0, directory_count: 0, symlinks_skipped: 0,
        unreadable_entries: 0, by_top: BTreeMap::new(),
        by_type: BTreeMap::new(), by_extension: BTreeMap::new(),
        largest: Vec::new(), files: Vec::new(), duplicate_groups: Vec::new(),
        duplicate_savings_bytes: 0, duplicate_compared_bytes: 0,
        duplicate_incomplete: false, duplicates_scanned: opts.detect_duplicates,
    };
    let mut dirs = vec![root.clone()];
    let mut seen_inodes = HashSet::new();
    let mut candidates: BTreeMap<u64, Vec<Candidate>> = BTreeMap::new();
    while let Some(dir) = dirs.pop() {
        report.directory_count = report.directory_count.saturating_add(1);
        let entries = match fs::read_dir(&dir) {
            Ok(v) => v,
            Err(_) => { report.unreadable_entries += 1; continue; }
        };
        for entry in entries {
            let entry = match entry {
                Ok(v) => v,
                Err(_) => { report.unreadable_entries += 1; continue; }
            };
            let child = entry.path();
            let md = match fs::symlink_metadata(&child) {
                Ok(v) => v,
                Err(_) => { report.unreadable_entries += 1; continue; }
            };
            if md.file_type().is_symlink() { report.symlinks_skipped += 1; continue; }
            if md.is_dir() { dirs.push(child); continue; }
            if !md.is_file() { continue; }
            let size = md.len();
            let rel = child.strip_prefix(&root).unwrap_or(&child);
            // Snapshot paths must be unambiguous. lossy UTF-8 conversion can
            // merge distinct Unix filenames into one apparent entry.
            if opts.collect_files && rel.to_str().is_none() {
                return Err("Cannot snapshot non-UTF-8 filenames in this format; no snapshot written".into());
            }
            let label = rel.to_string_lossy().into_owned();
            report.file_count = report.file_count.saturating_add(1);
            report.logical_bytes = report.logical_bytes.saturating_add(size);
            *report.by_top.entry(top_name(rel)).or_default() += size;
            *report.by_type.entry(path_type(rel).into()).or_default() += size;
            *report.by_extension.entry(util::extension(rel)).or_default() += size;
            let file = FileEntry { path: label.clone(), bytes: size };
            keep_largest(&mut report.largest, file.clone(), opts.top_n);
            if opts.collect_files { report.files.push(file); }
            let (allocated, inode) = allocation_and_id(&md);
            let unique_inode = inode.map(|v| seen_inodes.insert(v)).unwrap_or(true);
            if unique_inode {
                if let (Some(value), Some(bytes)) = (report.allocated_bytes.as_mut(), allocated) {
                    *value = value.saturating_add(bytes);
                }
                if opts.detect_duplicates && size >= opts.minimum_duplicate_bytes && size > 0 {
                    candidates.entry(size).or_default().push(Candidate { path: child, label, bytes: size });
                }
            }
        }
    }
    report.largest.sort_unstable_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.path.cmp(&b.path)));
    if opts.collect_files { report.files.sort_unstable_by(|a,b| a.path.cmp(&b.path)); }
    if opts.detect_duplicates {
        let mut budget = opts.compare_read_limit;
        for size_group in candidates.into_values() {
            if size_group.len() <= 1 { continue; }
            // Staged like a dedicated duplicate finder (docs/ECOSYSTEM_LESSONS.md §4): same size, then the same
            // first and last 4 KiB, and only then a full byte-for-byte comparison. The budget counts bytes
            // actually read, so files that differ early cost almost nothing.
            let mut by_print: BTreeMap<u64, Vec<&Candidate>> = BTreeMap::new();
            for file in &size_group {
                let edge = file.bytes.min(EDGE_BYTES).saturating_mul(2);
                if budget < edge { report.duplicate_incomplete = true; break; }
                budget -= edge;
                report.duplicate_compared_bytes = report.duplicate_compared_bytes.saturating_add(edge);
                match edge_print(&file.path, file.bytes) {
                    Ok(print) => by_print.entry(print).or_default().push(file),
                    Err(_) => { report.unreadable_entries += 1; report.duplicate_incomplete = true; }
                }
            }
            for group in by_print.into_values() {
            if group.len() <= 1 { continue; }
            // Every comparison reads at most two complete files, and is verified
            // byte-for-byte, never inferred from matching lengths alone.
            let mut verified: Vec<Vec<&Candidate>> = Vec::new();
            for file in &group {
                let mut found = false;
                for matches in &mut verified {
                    let bytes_needed = file.bytes.saturating_mul(2);
                    if budget < bytes_needed {
                        report.duplicate_incomplete = true;
                        break;
                    }
                    match equal_files(&matches[0].path, &file.path, file.bytes) {
                        Ok((same, read)) => {
                            budget = budget.saturating_sub(read);
                            report.duplicate_compared_bytes = report.duplicate_compared_bytes.saturating_add(read);
                            if same { matches.push(*file); found = true; break; }
                        }
                        Err(_) => { report.unreadable_entries += 1; report.duplicate_incomplete = true; }
                    }
                }
                if !found { verified.push(vec![*file]); }
            }
            for identical in verified {
                if identical.len() > 1 {
                    let saving = identical[0].bytes.saturating_mul((identical.len() - 1) as u64);
                    report.duplicate_savings_bytes = report.duplicate_savings_bytes.saturating_add(saving);
                    report.duplicate_groups.push(DuplicateGroup {
                        bytes_per_file: identical[0].bytes,
                        files: identical.iter().map(|file| file.label.clone()).collect(),
                    });
                }
            }
            }
        }
        report.duplicate_groups.sort_unstable_by(|a,b| {
            let sa = a.bytes_per_file.saturating_mul((a.files.len()-1) as u64);
            let sb = b.bytes_per_file.saturating_mul((b.files.len()-1) as u64);
            sb.cmp(&sa)
        });
        report.duplicate_groups.truncate(20);
    }
    Ok(report)
}

const EDGE_BYTES: u64 = 4096;

/// A cheap print of a file's first and last 4 KiB (a pre-filter only: matches are still compared in full).
fn edge_print(path: &Path, size: u64) -> io::Result<u64> {
    use std::hash::{Hash, Hasher};
    use std::io::{Seek, SeekFrom};
    let mut file = File::open(path)?;
    let n = size.min(EDGE_BYTES) as usize;
    let mut head = vec![0u8; n];
    file.read_exact(&mut head)?;
    let mut tail = vec![0u8; n];
    file.seek(SeekFrom::Start(size - n as u64))?;
    file.read_exact(&mut tail)?;
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    head.hash(&mut hasher);
    tail.hash(&mut hasher);
    Ok(hasher.finish())
}

/// Byte-for-byte equality, and how many bytes it read (both files) before it knew.
fn equal_files(a: &Path, b: &Path, size: u64) -> io::Result<(bool, u64)> {
    let mut left = File::open(a)?;
    let mut right = File::open(b)?;
    let mut x = [0u8; 64 * 1024];
    let mut y = [0u8; 64 * 1024];
    let mut remaining = size;
    let mut read = 0u64;
    while remaining > 0 {
        let n = remaining.min(x.len() as u64) as usize;
        left.read_exact(&mut x[..n])?;
        right.read_exact(&mut y[..n])?;
        read = read.saturating_add(2 * n as u64);
        if x[..n] != y[..n] { return Ok((false, read)); }
        remaining -= n as u64;
    }
    // Detect files growing between metadata collection and comparison.
    let mut tail_a = [0u8;1];
    let mut tail_b = [0u8;1];
    Ok((left.read(&mut tail_a)? == 0 && right.read(&mut tail_b)? == 0, read))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn categorizes_rust_paths() {
        assert_eq!(path_type(Path::new("debug/incremental/file.bin")), "incremental");
        assert_eq!(path_type(Path::new("debug/deps/libfoo.rlib")), "dependency_artifacts");
        assert_eq!(path_type(Path::new("doc/crate/index.html")), "documentation");
        assert_eq!(path_type(Path::new("foo.rmeta")), "rust_metadata");
    }
    #[test]
    fn top_level_groups() {
        assert_eq!(top_name(Path::new("debug/deps/foo")), "debug");
        assert_eq!(top_name(Path::new("foo")), "(root)");
    }
    #[test]
    fn largest_keeps_only_requested_count() {
        let mut list = Vec::new();
        for i in 0..100u64 { keep_largest(&mut list, FileEntry { path: i.to_string(), bytes: i }, 3); }
        assert_eq!(list.len(), 3);
        assert_eq!(list.iter().map(|x| x.bytes).max(), Some(99));
    }
}

#[cfg(test)]
mod integration_tests {
    use super::*;
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_fixture() -> PathBuf {
        let nonce = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("crust-scan-{}-{nonce}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        dir
    }

    #[test]
    fn detects_real_duplicates_but_not_just_equal_lengths() {
        let root = temp_fixture();
        fs::write(root.join("a.bin"), b"content-A").unwrap();
        fs::write(root.join("b.bin"), b"content-A").unwrap();
        fs::write(root.join("c.bin"), b"content-B").unwrap();
        let result = scan_tree(&root, ScanOptions {
            detect_duplicates: true, minimum_duplicate_bytes: 1,
            compare_read_limit: 1024, ..ScanOptions::default()
        }).unwrap();
        assert_eq!(result.file_count, 3);
        assert_eq!(result.logical_bytes, 27);
        assert_eq!(result.duplicate_savings_bytes, 9);
        assert!(!result.duplicate_incomplete);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn same_edges_but_a_different_middle_is_no_duplicate() {
        let root = temp_fixture();
        let mut one = vec![7u8; 20_000];
        let two = one.clone();
        one[10_000] = 8; // same size, same first and last 4 KiB, one byte apart in the middle
        fs::write(root.join("one.bin"), &one).unwrap();
        fs::write(root.join("two.bin"), &two).unwrap();
        fs::write(root.join("three.bin"), &two).unwrap();
        let result = scan_tree(&root, ScanOptions {
            detect_duplicates: true, minimum_duplicate_bytes: 1,
            compare_read_limit: 1 << 20, ..ScanOptions::default()
        }).unwrap();
        assert_eq!(result.duplicate_groups.len(), 1);
        assert_eq!(result.duplicate_groups[0].files.len(), 2);
        assert_eq!(result.duplicate_savings_bytes, 20_000);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn files_that_differ_early_cost_only_their_edges() {
        let root = temp_fixture();
        fs::write(root.join("a.bin"), vec![1u8; 100_000]).unwrap();
        fs::write(root.join("b.bin"), vec![2u8; 100_000]).unwrap();
        let result = scan_tree(&root, ScanOptions {
            detect_duplicates: true, minimum_duplicate_bytes: 1,
            compare_read_limit: 1 << 20, ..ScanOptions::default()
        }).unwrap();
        assert!(result.duplicate_groups.is_empty());
        assert_eq!(result.duplicate_compared_bytes, 4 * 4096); // two edges of two files, no full read
        fs::remove_dir_all(&root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn hardlinks_do_not_count_as_reclaimable_duplicate() {
        let root = temp_fixture();
        fs::write(root.join("original.bin"), b"repeated").unwrap();
        fs::hard_link(root.join("original.bin"), root.join("link.bin")).unwrap();
        let result = scan_tree(&root, ScanOptions {
            detect_duplicates: true, minimum_duplicate_bytes: 1,
            compare_read_limit: 1024, ..ScanOptions::default()
        }).unwrap();
        assert_eq!(result.file_count, 2);
        assert_eq!(result.duplicate_savings_bytes, 0);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn budget_limit_can_stop_duplicate_sampling() {
        let root = temp_fixture();
        fs::write(root.join("a"), b"0123456789").unwrap();
        fs::write(root.join("b"), b"0123456789").unwrap();
        let result = scan_tree(&root, ScanOptions {
            detect_duplicates: true, minimum_duplicate_bytes: 1,
            compare_read_limit: 10, ..ScanOptions::default()
        }).unwrap();
        assert!(result.duplicate_incomplete);
        assert_eq!(result.duplicate_savings_bytes, 0);
        fs::remove_dir_all(&root).unwrap();
    }
}
