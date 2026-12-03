//! CRust 12.0 — `runs-usage`: what an engine's run data costs on disk and what would make it smaller. Read-only.
//!
//! A runs folder holds one folder per run. This reports how many runs there are, how many are GB-, MB- or
//! KB-sized, the median and the largest, which file kinds take the bytes, how much is raw page bodies older than
//! the retention window (the engine's run retention drops them after 24 h), and how much is text that compresses
//! well (JSON, JSON lines, CSV, HTML, page bodies).
//!
//! The owner's rule (2026-12-01): the engine trims a run to its essentials itself, so a compressor isn't needed.
//! So it also shows what trimmed runs still keep, by file name (`kept_after_trim`: where the next retention rule
//! is), and the files a run holds twice, byte for byte (`copies`: the same data written to two places), measured
//! the way the engine's `run_retention.rs` decides: a copy only counts when its bytes equal the other's.
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

/// Files smaller than this are not compared for copies (receipts and markers are small and many).
const COPY_MIN_BYTES: u64 = 64 << 10;
use std::time::{Duration, SystemTime};

const TEXT_KINDS: &[&str] = &["json", "jsonl", "csv", "body", "html", "htm", "txt", "md", "ndjson", "xml", "tsv"];
const ALREADY_PACKED: &[&str] = &["zst", "xz", "gz", "zip", "pcomp", "br", "bz2", "7z", "png", "jpg", "jpeg", "webp", "avif"];

#[derive(Default)]
struct RunStat { bytes: u64, old_bodies: u64, text: u64, leads_files: u64, receipts: u64, files: Vec<(PathBuf, u64)> }

/// A file's name with its folder, ids folded (`advisory_contexts/<id>/records.jsonl` → `<id>/records.jsonl`), so
/// the same file across runs adds up under one key.
fn name_key(path: &Path) -> String {
    name_key_deep(path, 1)
}

/// [`name_key`] with `folders` folders above the file (copies need more: two `exports/x.jsonl` differ by where).
fn name_key_deep(path: &Path, folders: usize) -> String {
    // every id inside a name folds: `queue-submission-c499…-consolidated` → `queue-submission-<id>-consolidated`
    let fold = |part: &str| -> String {
        let mut out = String::new();
        for (i, token) in part.split(['-', '_', '.']).enumerate() {
            if i > 0 {
                let at: usize = part.split(['-', '_', '.']).take(i).map(|t| t.len() + 1).sum::<usize>() - 1;
                out.push_str(&part[at..at + 1]);
            }
            let id = token.len() >= 8 && token.chars().all(|c| c.is_ascii_hexdigit())
                && token.chars().any(|c| c.is_ascii_digit());
            out.push_str(if id { "<id>" } else { token });
        }
        if out.matches("<id>").count() > 1 { out = "<id>".into(); }
        out
    };
    let parts: Vec<String> = path.components().rev().take(folders + 1)
        .map(|c| fold(&c.as_os_str().to_string_lossy())).collect();
    parts.into_iter().rev().collect::<Vec<_>>().join("/")
}

/// The files of one run that are byte for byte another file of the same run: (copy, kept original, bytes).
/// Of each identical group the shortest path is the original.
fn copies_in(files: &[(PathBuf, u64)]) -> Vec<(PathBuf, PathBuf, u64)> {
    let mut by_size = BTreeMap::<u64, Vec<&PathBuf>>::new();
    for (path, bytes) in files {
        if let Ok(len) = fs::metadata(path).map(|m| m.len()) {
            if *bytes >= COPY_MIN_BYTES { by_size.entry(len).or_default().push(path); }
        }
    }
    let mut out = Vec::new();
    for (_, mut group) in by_size.into_iter().filter(|(_, g)| g.len() > 1) {
        group.sort_by_key(|p| (p.as_os_str().len(), p.to_path_buf()));
        let mut originals: Vec<(&PathBuf, Vec<u8>)> = Vec::new();
        for path in group {
            let Ok(body) = fs::read(path) else { continue };
            match originals.iter().find(|(_, b)| *b == body) {
                Some((original, _)) => out.push((path.clone(), (*original).clone(), body.len() as u64)),
                None => originals.push((path, body)),
            }
        }
    }
    out
}

/// A run's retention state, from the engine's own markers (run_retention.rs): `run_retention.json` = trimmed,
/// `workflow_final_summary.json` = ended. Both may sit one level down (a workflow folder inside the run).
fn run_state(dir: &Path, keep: Duration) -> &'static str {
    let find = |name: &str| -> Option<std::path::PathBuf> {
        let direct = dir.join(name);
        if direct.exists() { return Some(direct); }
        fs::read_dir(dir).ok()?.flatten().map(|e| e.path().join(name)).find(|p| p.exists())
    };
    if find("run_retention.json").is_some() { return "trimmed"; }
    // the Loop Machine's own slimming of its client runs (APIPlanner, loop_machine.slim_quiet_runs): these runs
    // never write the workflow's final summary, so the engine's run retention never sees them
    if dir.join(".slimmed.json").exists() { return "slimmed"; }
    match find("workflow_final_summary.json").and_then(|p| fs::metadata(p).ok()).and_then(|m| m.modified().ok()) {
        Some(ended) if SystemTime::now().duration_since(ended).unwrap_or_default() >= keep => "due",
        Some(_) => "ended_recently",
        None => "not_ended",
    }
}

fn walk(dir: &Path, kinds: &mut BTreeMap<String, (u64, u64)>, stat: &mut RunStat, cutoff: SystemTime) {
    let Ok(entries) = fs::read_dir(dir) else { return };
    for e in entries.flatten() {
        let Ok(md) = fs::symlink_metadata(e.path()) else { continue };
        if md.file_type().is_symlink() { continue; }
        if md.is_dir() { walk(&e.path(), kinds, stat, cutoff); continue; }
        #[cfg(unix)]
        let bytes = { use std::os::unix::fs::MetadataExt; md.blocks() * 512 };
        #[cfg(not(unix))]
        let bytes = md.len();
        stat.files.push((e.path(), bytes));
        let kind = e.path().extension().and_then(|x| x.to_str()).map(str::to_lowercase).unwrap_or_else(|| "(none)".into());
        let k = kinds.entry(kind.clone()).or_default();
        k.0 += bytes;
        k.1 += 1;
        stat.bytes += bytes;
        if TEXT_KINDS.contains(&kind.as_str()) { stat.text += bytes; }
        let name = e.file_name().to_string_lossy().to_lowercase();
        if name.contains("lead") && (name.ends_with(".csv") || name.ends_with(".jsonl")) { stat.leads_files += 1; }
        if name.ends_with("receipt.json") || name.contains("_receipt") { stat.receipts += 1; }
        if kind == "body" && md.modified().map(|m| m < cutoff).unwrap_or(false) { stat.old_bodies += bytes; }
    }
}

fn mb(b: u64) -> f64 { (b as f64 / 1048576.0 * 10.0).round() / 10.0 }
fn gb(b: u64) -> f64 { (b as f64 / 1073741824.0 * 100.0).round() / 100.0 }

pub fn analyze(root: &Path, keep_hours: u64, top: usize) -> Result<Value, String> {
    let entries = fs::read_dir(root).map_err(|e| format!("Cannot read {}: {e}", root.display()))?;
    let cutoff = SystemTime::now() - Duration::from_secs(keep_hours * 3600);
    let mut kinds = BTreeMap::<String, (u64, u64)>::new();
    let mut runs: Vec<(u64, String, RunStat)> = Vec::new();
    let mut loose = RunStat::default();
    let mut states = BTreeMap::<&'static str, (usize, u64)>::new();
    let mut trimmed_without_leads = Vec::new();
    let mut kept = BTreeMap::<String, (u64, u64)>::new();
    let mut copies = BTreeMap::<(String, String), (u64, u64)>::new();
    let (mut trimmed_runs, mut trimmed_bytes) = (0usize, 0u64);
    for e in entries.flatten() {
        let path = e.path();
        let Ok(md) = fs::symlink_metadata(&path) else { continue };
        if md.is_dir() {
            let mut stat = RunStat::default();
            walk(&path, &mut kinds, &mut stat, cutoff);
            let state = run_state(&path, Duration::from_secs(keep_hours * 3600));
            let s = states.entry(state).or_default();
            s.0 += 1;
            s.1 += stat.bytes;
            if matches!(state, "trimmed" | "slimmed") && stat.leads_files == 0 && stat.receipts > 0 {
                trimmed_without_leads.push(e.file_name().to_string_lossy().to_string());
            }
            if matches!(state, "trimmed" | "slimmed") {
                trimmed_runs += 1;
                trimmed_bytes += stat.bytes;
                for (file, bytes) in &stat.files {
                    let k = kept.entry(name_key(file)).or_default();
                    k.0 += bytes;
                    k.1 += 1;
                }
            }
            for (copy, original, bytes) in copies_in(&stat.files) {
                // named inside the run, so the same copy in every run adds up under one key
                let inside = |file: &Path| name_key_deep(file.strip_prefix(&path).unwrap_or(file), 3);
                let c = copies.entry((inside(&copy), inside(&original))).or_default();
                c.0 += bytes;
                c.1 += 1;
            }
            stat.files = Vec::new();
            runs.push((stat.bytes, e.file_name().to_string_lossy().to_string(), stat));
        } else if md.is_file() {
            walk_file(&path, &md, &mut kinds, &mut loose);
        }
    }
    runs.sort_by(|a, b| b.0.cmp(&a.0));
    let total: u64 = runs.iter().map(|r| r.0).sum::<u64>() + loose.bytes;
    let (mut gbs, mut mbs, mut kbs) = (0, 0, 0);
    for (b, _, _) in &runs {
        if *b >= 1 << 30 { gbs += 1 } else if *b >= 1 << 20 { mbs += 1 } else { kbs += 1 }
    }
    let median = if runs.is_empty() { 0 } else { runs[runs.len() / 2].0 };
    let old_bodies: u64 = runs.iter().map(|r| r.2.old_bodies).sum();
    let text: u64 = runs.iter().map(|r| r.2.text).sum::<u64>() + loose.text;
    let packed: u64 = kinds.iter().filter(|(k, _)| ALREADY_PACKED.contains(&k.as_str())).map(|(_, v)| v.0).sum();
    let mut by_kind: Vec<(String, (u64, u64))> = kinds.into_iter().collect();
    by_kind.sort_by(|a, b| b.1 .0.cmp(&a.1 .0));
    let mut hints = Vec::new();
    if old_bodies > 64 << 20 {
        hints.push(format!("{:.1} GB of raw page bodies are older than {keep_hours} h: the engine's run retention \
            should have dropped them (is it on, and does the binary that wrote them have it?)", gb(old_bodies)));
    }
    let mut kept: Vec<(String, (u64, u64))> = kept.into_iter().collect();
    kept.sort_by(|a, b| b.1 .0.cmp(&a.1 .0));
    let mut copies: Vec<((String, String), (u64, u64))> = copies.into_iter().collect();
    copies.sort_by(|a, b| b.1 .0.cmp(&a.1 .0));
    let copy_bytes: u64 = copies.iter().map(|(_, (b, _))| b).sum();
    if copy_bytes > 32 << 20 {
        let ((copy, original), (b, n)) = &copies[0];
        hints.push(format!("{:.2} GB is the same bytes written twice inside a run; the most: {copy} = {original} \
            ({n}×, {:.0} MB): drop the copy at trim (run_retention.rs is_kept_copy), byte-checked", gb(copy_bytes), mb(*b)));
    }
    if trimmed_runs > 0 && trimmed_bytes / trimmed_runs as u64 > 1 << 20 {
        if let Some((name, (b, n))) = kept.first() {
            hints.push(format!("trimmed runs still hold {:.1} MB each; the most is {name} ({n}×, {:.0} MB): \
                essential, or the next retention rule?", mb(trimmed_bytes / trimmed_runs as u64), mb(*b)));
        }
    }
    if text > 256 << 20 && packed * 10 < total {
        hints.push(format!("{:.1} GB is uncompressed text: trim runs to their essentials first (run retention); \
            compressing what is left is optional", gb(text)));
    }
    if let Some((n, b)) = states.get("not_ended").filter(|(n, b)| *n > 0 && *b < 1 << 20) {
        hints.push(format!("{n} run folder(s) not ended hold no data ({:.0} KB in all): leftovers of runs already \
            pruned or archived, nothing to trim", *b as f64 / 1024.0));
    }
    if let Some((n, b)) = states.get("not_ended").filter(|(n, b)| *n > 0 && *b >= 1 << 20) {
        hints.push(format!("{n} run(s) ({:.2} GB) carry neither the workflow's end marker nor a slimming mark: \
            the engine's run retention (keyed on workflow_final_summary.json) never trims them; they are client \
            runs only the Loop Machine's slimming reaches", gb(*b)));
    }
    if let Some((n, b)) = states.get("due") {
        hints.push(format!("{n} ended run(s) ({:.2} GB) are past the {keep_hours} h window but not trimmed yet: run \
            retention trims them at the next queue run of a binary that has it", gb(*b)));
    }
    if !trimmed_without_leads.is_empty() {
        hints.push(format!("{} trimmed run(s) hold receipts but no leads file: check that retention kept their \
            nuggets (first: {})", trimmed_without_leads.len(), trimmed_without_leads[0]));
    }
    if gbs > 0 {
        hints.push(format!("{gbs} run(s) are GB-sized: look inside the largest for what grew"));
    }
    Ok(json!({
        "schema_version": 12, "kind": "runs_usage", "root": root.display().to_string(),
        "runs": runs.len(), "bytes": total, "gb": gb(total),
        "sizes": {"gb_sized": gbs, "mb_sized": mbs, "kb_sized": kbs, "median_mb": mb(median), "median_kb": median / 1024,
                  "largest_mb": runs.first().map_or(0.0, |r| mb(r.0))},
        "largest": runs.iter().take(top).map(|(b, n, s)| json!({"run": n, "mb": mb(*b), "text_mb": mb(s.text)})).collect::<Vec<_>>(),
        "by_kind": by_kind.iter().take(top).map(|(k, (b, c))| json!({"kind": k, "mb": mb(*b), "files": c})).collect::<Vec<_>>(),
        "retention": states.iter().map(|(k, (n, b))| (k.to_string(), json!({"runs": n, "gb": gb(*b)})))
            .collect::<serde_json::Map<_, _>>(),
        "runs_with_leads_files": runs.iter().filter(|r| r.2.leads_files > 0).count(),
        "trimmed_without_leads": trimmed_without_leads.len(),
        "old_raw_bodies_gb": gb(old_bodies), "text_gb": gb(text), "already_packed_gb": gb(packed),
        "trimmed_runs": trimmed_runs, "trimmed_mb_each": if trimmed_runs > 0 { mb(trimmed_bytes / trimmed_runs as u64) } else { 0.0 },
        "kept_after_trim": kept.iter().take(top).map(|(k, (b, c))| json!({"file": k, "mb": mb(*b), "runs": c})).collect::<Vec<_>>(),
        "copies_gb": gb(copy_bytes),
        "copies": copies.iter().take(top).map(|((c, o), (b, n))| json!({"copy": c, "of": o, "mb": mb(*b), "times": n})).collect::<Vec<_>>(),
        "hints": hints,
    }))
}

fn walk_file(path: &Path, md: &fs::Metadata, kinds: &mut BTreeMap<String, (u64, u64)>, stat: &mut RunStat) {
    let kind = path.extension().and_then(|x| x.to_str()).map(str::to_lowercase).unwrap_or_else(|| "(none)".into());
    let k = kinds.entry(kind.clone()).or_default();
    k.0 += md.len();
    k.1 += 1;
    stat.bytes += md.len();
    if TEXT_KINDS.contains(&kind.as_str()) { stat.text += md.len(); }
}

pub fn render(v: &Value) {
    let s = &v["sizes"];
    println!("CRust 12.0 — Run data in {} (read-only)", v["root"].as_str().unwrap_or("?"));
    println!("{} runs · {} GB · GB-sized {} · MB-sized {} · KB-sized {} · median {} KB · largest {} MB",
        v["runs"], v["gb"], s["gb_sized"], s["mb_sized"], s["kb_sized"], s["median_kb"], s["largest_mb"]);
    println!("text {} GB · already compressed {} GB · raw page bodies past retention {} GB",
        v["text_gb"], v["already_packed_gb"], v["old_raw_bodies_gb"]);
    let ret: Vec<String> = v["retention"].as_object().into_iter().flatten()
        .map(|(k, x)| format!("{k} {} ({} GB)", x["runs"], x["gb"])).collect();
    println!("retention: {} · runs with a leads file: {}", ret.join(", "), v["runs_with_leads_files"]);
    println!("By kind:");
    for k in v["by_kind"].as_array().into_iter().flatten() {
        println!("  .{:<10} {:>9} MB  {:>7} files", k["kind"].as_str().unwrap_or("?"), k["mb"], k["files"]);
    }
    if v["trimmed_runs"].as_u64().unwrap_or(0) > 0 {
        println!("Kept after trim ({} runs, {} MB each):", v["trimmed_runs"], v["trimmed_mb_each"]);
        for k in v["kept_after_trim"].as_array().into_iter().flatten() {
            println!("  {:>9} MB  {:>5}×  {}", k["mb"], k["runs"], k["file"].as_str().unwrap_or("?"));
        }
    }
    if v["copies"].as_array().is_some_and(|c| !c.is_empty()) {
        println!("Written twice, byte for byte ({} GB):", v["copies_gb"]);
        for c in v["copies"].as_array().into_iter().flatten() {
            println!("  {:>9} MB  {:>5}×  {} = {}", c["mb"], c["times"], c["copy"].as_str().unwrap_or("?"), c["of"].as_str().unwrap_or("?"));
        }
    }
    println!("Largest runs:");
    for r in v["largest"].as_array().into_iter().flatten() {
        println!("  {:>8} MB  {}", r["mb"], r["run"].as_str().unwrap_or("?"));
    }
    for h in v["hints"].as_array().into_iter().flatten().filter_map(Value::as_str) { println!("  hint: {h}"); }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::UNIX_EPOCH;

    #[test]
    fn runs_are_bucketed_and_kinds_counted() {
        let n = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let root = std::env::temp_dir().join(format!("crust-runs-{}-{n}", std::process::id()));
        fs::create_dir_all(root.join("run-a/pages")).unwrap();
        fs::create_dir_all(root.join("run-b")).unwrap();
        fs::write(root.join("run-a/pages/p1.body"), vec![b'x'; 2 << 20]).unwrap();
        fs::write(root.join("run-a/leads.csv"), vec![b'y'; 4096]).unwrap();
        fs::write(root.join("run-b/x.json.zst"), vec![1u8; 8192]).unwrap();
        let v = analyze(&root, 24, 5).unwrap();
        assert_eq!(v["runs"], 2);
        assert_eq!(v["sizes"]["mb_sized"], 1);
        assert_eq!(v["sizes"]["kb_sized"], 1);
        assert_eq!(v["largest"][0]["run"], "run-a");
        assert_eq!(v["by_kind"][0]["kind"], "body");
        assert_eq!(v["old_raw_bodies_gb"], 0.0); // written just now: inside the retention window
        assert_eq!(v["retention"]["not_ended"]["runs"], 2);
        assert_eq!(v["runs_with_leads_files"], 1); // run-a's leads.csv
        assert!(v["already_packed_gb"].as_f64().unwrap() >= 0.0);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn retention_markers_set_the_state() {
        let n = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let root = std::env::temp_dir().join(format!("crust-runs-state-{}-{n}", std::process::id()));
        fs::create_dir_all(root.join("trimmed/wf")).unwrap();
        fs::write(root.join("trimmed/wf/run_retention.json"), b"{}").unwrap();
        fs::write(root.join("trimmed/wf/acquisition_receipt.json"), b"{}").unwrap();
        fs::create_dir_all(root.join("ended")).unwrap();
        fs::write(root.join("ended/workflow_final_summary.json"), b"{}").unwrap();
        let v = analyze(&root, 24, 5).unwrap();
        assert_eq!(v["retention"]["trimmed"]["runs"], 1);
        assert_eq!(v["retention"]["ended_recently"]["runs"], 1);
        assert_eq!(v["trimmed_without_leads"], 1); // receipts but no leads file: flagged
        let v0 = analyze(&root, 0, 5).unwrap();
        assert_eq!(v0["retention"]["due"]["runs"], 1);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn copies_count_only_when_the_bytes_match_and_trimmed_runs_show_what_they_keep() {
        let n = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let root = std::env::temp_dir().join(format!("crust-runs-copies-{}-{n}", std::process::id()));
        let orch = root.join("run-a/orchestration");
        fs::create_dir_all(orch.join("advisory_contexts/ac58aa11bb22")).unwrap();
        fs::create_dir_all(orch.join("advisory_contexts/ff00ee11dd22")).unwrap();
        let body = vec![b'c'; 80 << 10];
        let mut other = body.clone();
        other[0] = b'd';
        fs::write(orch.join("ai_evidence_context.jsonl"), &body).unwrap();
        fs::write(orch.join("advisory_contexts/ac58aa11bb22/records.jsonl"), &body).unwrap();
        fs::write(orch.join("advisory_contexts/ff00ee11dd22/records.jsonl"), &other).unwrap(); // same size, other bytes
        fs::write(root.join("run-a/run_retention.json"), b"{}").unwrap();
        let v = analyze(&root, 24, 5).unwrap();
        assert_eq!(v["copies"].as_array().unwrap().len(), 1);
        assert_eq!(v["copies"][0]["copy"], "orchestration/advisory_contexts/<id>/records.jsonl");
        assert_eq!(v["copies"][0]["of"], "orchestration/ai_evidence_context.jsonl");
        assert_eq!(v["copies"][0]["times"], 1);
        assert_eq!(v["trimmed_runs"], 1);
        assert_eq!(v["kept_after_trim"][0]["file"], "<id>/records.jsonl"); // two files under one key
        assert_eq!(v["kept_after_trim"][0]["runs"], 2);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_missing_folder_is_an_error() {
        assert!(analyze(Path::new("/no/such/crust/runs"), 24, 5).is_err());
    }
}
