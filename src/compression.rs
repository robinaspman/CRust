//! Reversible OFFLINE compression experiments on a single explicitly selected file.
//! Cargo build artifacts are NEVER modified. Requires a locally installed `zstd` CLI.
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Instant, SystemTime, UNIX_EPOCH};
use crate::util::{format_size, json_escape};

pub struct Experiment {
    pub source: PathBuf,
    pub levels: Vec<u8>,
    pub maximum_bytes: u64,
}

#[derive(Debug)]
pub struct ResultRow {
    pub level: u8,
    pub original_bytes: u64,
    pub compressed_bytes: u64,
    pub compression_ms: u128,
    pub decompression_ms: u128,
    pub verified: bool,
}

struct OwnedTemporary { path: PathBuf }
impl OwnedTemporary {
    fn new() -> Result<Self, String> {
        let base = std::env::temp_dir();
        for attempt in 0..100u32 {
            let nonce = SystemTime::now().duration_since(UNIX_EPOCH)
                .map_err(|e| e.to_string())?.as_nanos();
            let path = base.join(format!("crust-owned-{}-{nonce}-{attempt}", std::process::id()));
            match fs::create_dir(&path) {
                Ok(()) => return Ok(Self { path }),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(format!("Cannot create experimental temporary directory: {e}")),
            }
        }
        Err("Unable to allocate unique temporary directory".into())
    }
}
impl Drop for OwnedTemporary {
    fn drop(&mut self) {
        // Only a directory newly created by this process is ever removed.
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn compare_bytes(first: &Path, second: &Path) -> io::Result<bool> {
    let mut a = File::open(first)?;
    let mut b = File::open(second)?;
    let first_size = a.metadata()?.len();
    if first_size != b.metadata()?.len() { return Ok(false); }
    let mut x = [0u8; 64 * 1024];
    let mut y = [0u8; 64 * 1024];
    let mut remaining = first_size;
    while remaining > 0 {
        let n = remaining.min(x.len() as u64) as usize;
        a.read_exact(&mut x[..n])?;
        b.read_exact(&mut y[..n])?;
        if x[..n] != y[..n] { return Ok(false); }
        remaining -= n as u64;
    }
    let mut tail_a = [0u8;1]; let mut tail_b = [0u8;1];
    Ok(a.read(&mut tail_a)? == 0 && b.read(&mut tail_b)? == 0)
}

fn run_zstd(args: &[&str], path: &Path, dest: &Path) -> Result<u128, String> {
    let out = OpenOptions::new().create_new(true).write(true).open(dest)
        .map_err(|e| format!("Cannot create experimental output: {e}"))?;
    let started = Instant::now();
    let result = Command::new("zstd")
        .args(args).arg("--").arg(path)
        .stdin(Stdio::null()).stdout(Stdio::from(out)).stderr(Stdio::piped())
        .output().map_err(|e| format!("Cannot run local zstd (install zstd): {e}"))?;
    let duration = started.elapsed().as_millis();
    if !result.status.success() {
        return Err(format!("zstd returned {}: {}", result.status,
            String::from_utf8_lossy(&result.stderr).chars().take(500).collect::<String>()));
    }
    Ok(duration)
}

pub fn run(config: &Experiment) -> Result<Vec<ResultRow>, String> {
    let meta = fs::symlink_metadata(&config.source).map_err(|e| format!("Invalid input file: {e}"))?;
    if !meta.file_type().is_file() { return Err("Input must be an ordinary file, not a symlink or directory".into()); }
    if meta.len() > config.maximum_bytes { return Err(format!("Input file {} exceeds the experiment size limit {}", format_size(meta.len()), format_size(config.maximum_bytes))); }
    if config.levels.is_empty() { return Err("Specify at least one zstd compression level".into()); }
    let temp = OwnedTemporary::new()?;
    let mut results = Vec::new();
    for &level in &config.levels {
        if !(1..=19).contains(&level) { return Err("Supported zstd levels are 1..19".into()); }
        let compressed = temp.path.join(format!("level-{level}.zst"));
        let decompressed = temp.path.join(format!("level-{level}.roundtrip"));
        let level_arg = format!("-{level}");
        let compression_ms = run_zstd(&["-q", "-c", &level_arg], &config.source, &compressed)?;
        let compressed_bytes = fs::metadata(&compressed).map_err(|e| e.to_string())?.len();
        let decompression_ms = run_zstd(&["-q", "-d", "-c"], &compressed, &decompressed)?;
        let verified = compare_bytes(&config.source, &decompressed).map_err(|e| e.to_string())?;
        if !verified { return Err(format!("Compression roundtrip verification FAILED for level {level}")); }
        // Detect straightforward source mutation during benchmarking.
        let end = fs::metadata(&config.source).map_err(|e| e.to_string())?;
        if end.len() != meta.len() || end.modified().ok() != meta.modified().ok() {
            return Err("Input changed during experiment; discard results and rerun while builds are idle".into());
        }
        results.push(ResultRow { level, original_bytes: meta.len(), compressed_bytes,
            compression_ms, decompression_ms, verified });
    }
    Ok(results)
}

pub fn render_text(source: &Path, results: &[ResultRow]) {
    println!("CRust 4.0 — Verified zstd Compression Lab");
    println!("Input: {}\nAll temporary data was stored outside the Cargo build tree.", source.display());
    println!("  Level | Raw size    | Zstd size   | Saving | Compress | Restore | Verified");
    for r in results {
        let saving = if r.original_bytes == 0 { 0.0 } else { 100.0 * (1.0 - r.compressed_bytes as f64 / r.original_bytes as f64) };
        println!("  {:>5} | {:>11} | {:>11} | {:>5.1}% | {:>5} ms | {:>5} ms | {}",
            r.level, format_size(r.original_bytes), format_size(r.compressed_bytes), saving,
            r.compression_ms, r.decompression_ms, r.verified);
    }
    println!("WARNING: These are individual file experiments, NOT real Cargo savings or build-speed gains.");
}

pub fn render_json(source: &Path, results: &[ResultRow]) {
    let entries = results.iter().map(|r| format!(
        "{{\"level\":{},\"original_bytes\":{},\"compressed_bytes\":{},\"compression_ms\":{},\"decompression_ms\":{},\"byte_verified\":{}}}",
        r.level, r.original_bytes, r.compressed_bytes, r.compression_ms, r.decompression_ms, r.verified
    )).collect::<Vec<_>>().join(",");
    println!("{{\"schema_version\":4,\"type\":\"compression_experiment\",\"source\":\"{}\",\"artifact_mutated\":false,\"results\":[{}]}}",
        json_escape(&source.display().to_string()), entries);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn compare_bytes_detects_differences_even_with_equal_lengths() {
        let temp = OwnedTemporary::new().unwrap();
        let a = temp.path.join("a"); let b = temp.path.join("b");
        fs::write(&a, b"rust-123").unwrap();
        fs::write(&b, b"rust-123").unwrap();
        assert!(compare_bytes(&a, &b).unwrap());
        fs::write(&b, b"rust-124").unwrap();
        assert!(!compare_bytes(&a, &b).unwrap());
    }
    #[test]
    fn rejects_symlinks_and_directories_without_writing() {
        let temp = OwnedTemporary::new().unwrap();
        assert!(run(&Experiment { source: temp.path.clone(), levels: vec![1], maximum_bytes: 4096 }).is_err());
        #[cfg(unix)] {
            let file = temp.path.join("real"); fs::write(&file,b"ok").unwrap();
            let link = temp.path.join("link");
            std::os::unix::fs::symlink(&file,&link).unwrap();
            assert!(run(&Experiment { source: link, levels: vec![1], maximum_bytes: 4096 }).is_err());
        }
    }
    #[test]
    fn zstd_roundtrip_when_available() {
        if Command::new("zstd").arg("--version").output().is_err() { return; }
        let temp = OwnedTemporary::new().unwrap();
        let path = temp.path.join("sample.bin");
        fs::write(&path, "cargo build optimization ".repeat(1000)).unwrap();
        let results = run(&Experiment { source: path.clone(), levels: vec![1,3], maximum_bytes: 1_000_000 }).unwrap();
        assert_eq!(results.len(), 2);
        assert!(results.iter().all(|r| r.verified && r.compressed_bytes < r.original_bytes));
        assert_eq!(fs::read(path).unwrap().len(), "cargo build optimization ".repeat(1000).len());
    }
}
