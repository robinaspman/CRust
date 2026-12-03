//! CRust 12.0 — `setup`: a workspace's build setup checked against docs/ECOSYSTEM_LESSONS.md. Read-only: it reads
//! the workspace Cargo.toml's profiles, Cargo's config files (`~/.cargo/config.toml`, `<workspace>/.cargo/
//! config.toml`), the environment, PATH and /proc/mounts, and says what is fine, what to consider and what is a
//! risk. It changes nothing. The TOML reading is a small line reader (table headers and `key = value`), enough
//! for these files; it never guesses a value it cannot read.
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

/// `table -> key -> raw value` for simple TOML (headers, `key = value`, `#` comments; multi-line arrays joined).
pub fn read_toml_lines(text: &str) -> BTreeMap<String, BTreeMap<String, String>> {
    let mut out: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
    let mut table = String::new();
    let mut pending: Option<(String, String)> = None;
    for raw in text.lines() {
        let line = strip_comment(raw).trim().to_string();
        if let Some((key, mut value)) = pending.take() {
            value.push(' ');
            value.push_str(&line);
            if brackets_closed(&value) { out.entry(table.clone()).or_default().insert(key, value); }
            else { pending = Some((key, value)); }
            continue;
        }
        if line.is_empty() { continue; }
        // A key never starts with '[', so such a line is a table header, even one whose quoted part holds an
        // '=' (`[target.'cfg(all(target_arch = "x86_64"))']`, the engine's own config).
        if line.starts_with('[') {
            table = line.trim_matches(|c| c == '[' || c == ']').trim().to_string();
            continue;
        }
        if let Some((k, v)) = line.split_once('=') {
            let (key, value) = (k.trim().trim_matches('"').to_string(), v.trim().to_string());
            if brackets_closed(&value) { out.entry(table.clone()).or_default().insert(key, value); }
            else { pending = Some((key, value)); }
        }
    }
    out
}

fn strip_comment(line: &str) -> &str {
    let mut in_str = false;
    for (i, c) in line.char_indices() {
        match c {
            '"' => in_str = !in_str,
            '#' if !in_str => return &line[..i],
            _ => {}
        }
    }
    line
}

fn brackets_closed(v: &str) -> bool {
    v.matches('[').count() <= v.matches(']').count()
}

fn unquote(v: &str) -> String { v.trim().trim_matches('"').to_string() }

/// The filesystem type a path lives on, from /proc/mounts (the longest mount point that holds it).
pub fn fs_type(path: &Path, mounts: &str) -> Option<(String, String)> {
    let path = path.to_string_lossy().to_string();
    mounts.lines().filter_map(|l| {
        let mut parts = l.split_whitespace();
        let (_dev, point, kind) = (parts.next()?, parts.next()?, parts.next()?);
        let point = point.replace("\\040", " ");
        (path == point || path.starts_with(&format!("{}/", point.trim_end_matches('/'))) || point == "/")
            .then(|| (point, kind.to_string()))
    }).max_by_key(|(p, _)| p.len())
}

fn on_path(name: &str) -> Option<PathBuf> {
    std::env::var_os("PATH").and_then(|paths| std::env::split_paths(&paths).map(|d| d.join(name)).find(|p| p.is_file()))
}

pub struct Inputs {
    pub workspace: BTreeMap<String, BTreeMap<String, String>>,
    pub config: BTreeMap<String, BTreeMap<String, String>>, // user config merged under the workspace's own
    pub wrapper_env: Option<String>,
    pub target: Option<PathBuf>,
    pub target_fs: Option<(String, String)>,
    pub linkers_found: Vec<String>,
    pub cpus: usize,
}

pub fn gather(manifest: &Path) -> Result<Inputs, String> {
    let ws_text = fs::read_to_string(manifest).map_err(|e| format!("Cannot read {}: {e}", manifest.display()))?;
    let root = manifest.parent().map(Path::to_path_buf).unwrap_or_else(|| PathBuf::from("."));
    let mut config = BTreeMap::new();
    let home = std::env::var_os("HOME").map(PathBuf::from);
    for file in home.iter().map(|h| h.join(".cargo/config.toml")).chain([root.join(".cargo/config.toml")]) {
        if let Ok(text) = fs::read_to_string(&file) {
            for (table, keys) in read_toml_lines(&text) {
                config.entry(table).or_insert_with(BTreeMap::new).extend(keys); // later (the workspace) wins
            }
        }
    }
    let target_dir = config.get("build").and_then(|b| b.get("target-dir")).map(|v| unquote(v)).unwrap_or_else(|| "target".into());
    let target = fs::canonicalize(root.join(&target_dir)).ok();
    let mounts = fs::read_to_string("/proc/mounts").unwrap_or_default();
    let target_fs = target.as_deref().and_then(|t| fs_type(t, &mounts));
    let linkers_found = ["mold", "wild", "ld.lld", "lld"].iter().filter(|n| on_path(n).is_some()).map(|n| n.to_string()).collect();
    Ok(Inputs {
        workspace: read_toml_lines(&ws_text), config, wrapper_env: std::env::var("RUSTC_WRAPPER").ok(),
        target, target_fs, linkers_found,
        cpus: std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1),
    })
}

fn finding(area: &str, status: &str, text: String) -> Value { json!({"area": area, "status": status, "text": text}) }

pub fn check(i: &Inputs) -> Value {
    let mut out = Vec::new();
    let release = i.workspace.get("profile.release").cloned().unwrap_or_default();
    let wrapper = i.wrapper_env.clone().or_else(|| i.config.get("build").and_then(|b| b.get("rustc-wrapper")).map(|v| unquote(v)));
    let incremental = release.get("incremental").map(|v| v.trim() == "true").unwrap_or(false);
    match (&wrapper, incremental) {
        (Some(w), true) => out.push(finding("cache", "hint", format!(
            "`{w}` is the rustc wrapper and [profile.release] has incremental = true: the wrapper's cache never stores \
             incremental compiles, so every workspace crate compiles outside the cache (external crates still hit it). \
             A trade-off, not an error: rustc's incremental reuse vs. the shared cache."))),
        (Some(w), false) => out.push(finding("cache", "ok", format!("`{w}` caches the release build's crates (not incremental)."))),
        (None, _) => out.push(finding("cache", "hint", "No rustc wrapper: a shared compile cache would serve unchanged crates across target folders.".into())),
    }
    let mut flags = String::new();
    for (table, keys) in &i.config {
        if table.starts_with("target") || table == "build" {
            for k in ["rustflags", "linker"] { if let Some(v) = keys.get(k) { flags.push_str(v); flags.push(' '); } }
        }
    }
    if let Some(ld) = flags.split(|c: char| c == '"' || c.is_whitespace()).find_map(|t| t.strip_prefix("link-arg=-fuse-ld=")) {
        out.push(finding("linker", "ok", format!("Links with {ld} (-fuse-ld={ld}).")));
    } else if let Some(fast) = i.linkers_found.first() {
        out.push(finding("linker", "hint", format!(
            "{fast} is installed but not used: `rustflags = [\"-C\", \"link-arg=-fuse-ld={fast}\"]` for this target would \
             shorten every final link.")));
    } else {
        out.push(finding("linker", "hint", "The system linker is used; a faster linker shortens every final link.".into()));
    }
    match (&i.target, &i.target_fs) {
        (Some(t), Some((point, kind))) if matches!(kind.as_str(), "exfat" | "vfat" | "msdos" | "fuseblk" | "ntfs" | "ntfs3") => {
            let extra = if matches!(kind.as_str(), "vfat" | "msdos") {
                " FAT also keeps 2-second timestamps and 4 GiB files at most."
            } else { "" };
            out.push(finding("target", "risk", format!(
                "The target folder {} is on {kind} ({point}): no Unix permissions or symlinks, build scripts racing \
                 (\"Text file busy\"), and Cargo's freshness works by timestamps that a copy without them resets.{extra}",
                t.display())));
        }
        (Some(t), Some((point, kind))) => out.push(finding("target", "ok", format!("The target folder {} is on {kind} ({point}).", t.display()))),
        _ => out.push(finding("target", "hint", "The target folder does not exist yet.".into())),
    }
    let lto = release.get("lto").map(|v| unquote(v)).unwrap_or_else(|| "false".into());
    let cgu = release.get("codegen-units").cloned().unwrap_or_else(|| "16 (default)".into());
    out.push(finding("profile", "ok", format!(
        "[profile.release]: lto = {lto}, codegen-units = {cgu}, opt-level = {}, debug = {}.",
        release.get("opt-level").map(|v| unquote(v)).unwrap_or_else(|| "3".into()),
        release.get("debug").map(|v| unquote(v)).unwrap_or_else(|| "false".into()))));
    if let Some(jobs) = i.config.get("build").and_then(|b| b.get("jobs")).and_then(|j| j.trim().parse::<usize>().ok()) {
        let status = if jobs > i.cpus { "hint" } else { "ok" };
        out.push(finding("jobs", status, format!("build.jobs = {jobs} on {} CPU threads.", i.cpus)));
    }
    let risks = out.iter().filter(|f| f["status"] == "risk").count();
    let hints = out.iter().filter(|f| f["status"] == "hint").count();
    json!({"schema_version": 12, "kind": "build_setup", "risks": risks, "hints": hints, "findings": out})
}

pub fn run(manifest: &Path, json_mode: bool) -> Result<(), String> {
    let v = check(&gather(manifest)?);
    if json_mode { println!("{v}"); return Ok(()); }
    println!("CRust 12.0 — Build setup of {} (read-only): {} risk(s), {} hint(s)", manifest.display(), v["risks"], v["hints"]);
    for f in v["findings"].as_array().into_iter().flatten() {
        println!("  [{:<4}] {:<8} {}", f["status"].as_str().unwrap_or("?"), f["area"].as_str().unwrap_or("?"), f["text"].as_str().unwrap_or(""));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const WS: &str = "[workspace]\nmembers = [\n  \"a\",\n  \"b\",\n]\n\n[profile.release]\nopt-level = 2 # fast\nincremental = true\nlto = false\n";
    const CFG: &str = "[build]\nrustc-wrapper = \"sccache\"\njobs = 8\n[target.'cfg(all(target_arch = \"x86_64\"))']\nlinker = \"clang\"\nrustflags = [\"-C\", \"link-arg=-fuse-ld=mold\"]\n";

    fn inputs(cfg: &str, fs: &str) -> Inputs {
        Inputs { workspace: read_toml_lines(WS), config: read_toml_lines(cfg), wrapper_env: None,
                 target: Some(PathBuf::from("/media/x/target")), target_fs: Some(("/media/x".into(), fs.into())),
                 linkers_found: vec!["mold".into()], cpus: 8 }
    }

    #[test]
    fn the_line_reader_handles_comments_tables_and_multiline_arrays() {
        let t = read_toml_lines(WS);
        assert_eq!(t["profile.release"]["opt-level"], "2");
        assert_eq!(t["profile.release"]["incremental"], "true");
        assert!(t["workspace"]["members"].contains("\"b\""));
        assert_eq!(strip_comment("a = \"x#y\" # c"), "a = \"x#y\" ");
    }

    #[test]
    fn incremental_with_a_wrapper_mold_and_an_exfat_target_are_named() {
        let v = check(&inputs(CFG, "exfat"));
        let by_area = |a: &str| v["findings"].as_array().unwrap().iter().find(|f| f["area"] == a).unwrap().clone();
        assert_eq!(by_area("cache")["status"], "hint");
        assert_eq!(by_area("linker")["status"], "ok");
        assert!(by_area("linker")["text"].as_str().unwrap().contains("mold"));
        assert_eq!(by_area("target")["status"], "risk");
        assert_eq!(v["risks"], 1);
    }

    #[test]
    fn an_installed_unused_fast_linker_and_fat_limits_are_hinted() {
        let v = check(&inputs("[build]\njobs = 16\n", "vfat"));
        let text = v.to_string();
        assert!(text.contains("mold is installed but not used"));
        assert!(text.contains("4 GiB"));
        assert!(text.contains("build.jobs = 16 on 8"));
    }

    #[test]
    fn a_table_header_with_an_equals_sign_inside_its_quotes_is_still_a_header() {
        let t = read_toml_lines(CFG);
        let target = "target.'cfg(all(target_arch = \"x86_64\"))'";
        assert!(t[target]["rustflags"].contains("-fuse-ld=mold"));
        assert!(!t["build"].contains_key("rustflags"));
    }

    #[test]
    fn mount_points_pick_the_longest_match() {
        let mounts = "/dev/a / ext4 rw 0 0\n/dev/b /media/robin/X\\040Y exfat rw 0 0\n";
        assert_eq!(fs_type(Path::new("/media/robin/X Y/t"), mounts), Some(("/media/robin/X Y".into(), "exfat".into())));
        assert_eq!(fs_type(Path::new("/home/r"), mounts).unwrap().1, "ext4");
    }
}
