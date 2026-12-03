//! CRust 12.2 — `weak-spots`: where rustc and cargo are weak as tools, measured on a workspace, each with the
//! fix the Rust projects themselves use. Read-only, from `cargo metadata --no-deps` and the source files: nothing
//! is compiled.
//!
//! | weakness | where the fix comes from (rust-repos on the KINGSTON drive) |
//! |---|---|
//! | rustc never warns about a dependency nothing uses (the lint is allow-by-default) | rust-lang/rust `compiler/rustc_lint_defs/src/builtin.rs` (UNUSED_CRATE_DEPENDENCIES, Allow) |
//! | every `tests/*.rs` file is its own binary, each linking the whole crate graph | rust-lang/cargo `tests/testsuite/main.rs`, rust-analyzer `tests/slow-tests/main.rs`: one test binary |
//! | before edition 2024 every doctest is compiled and linked as its own binary | rust-lang/rust `src/librustdoc/doctest.rs` (merged doctests, edition 2024) |
//! | cargo unifies features per build, so `-p` builds of different members rebuild a shared dependency | nextest-rs/nextest `workspace-hack/` (cargo hakari): one feature set for the workspace |
//! | build scripts and proc-macros must finish before their dependents can start | dtolnay/syn's feature flags; bevy `.cargo/config_fast_builds.toml` (`cache-proc-macros`) |
//! | generics instantiated again in every crate; a single-threaded front end | bevy `config_fast_builds.toml`: `-Zshare-generics`, `-Zthreads` (nightly) |
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// `cargo metadata --no-deps` for the workspace: members, their targets and declared dependencies (no resolve,
/// no network).
pub fn metadata(manifest: &Path) -> Result<Value, String> {
    let out = Command::new("cargo")
        .args(["metadata", "--no-deps", "--format-version", "1", "--offline", "--manifest-path"])
        .arg(manifest)
        .output()
        .map_err(|e| format!("cargo metadata did not run: {e}"))?;
    if !out.status.success() {
        return Err(format!("cargo metadata failed: {}", String::from_utf8_lossy(&out.stderr).trim()));
    }
    serde_json::from_slice(&out.stdout).map_err(|e| format!("cargo metadata: {e}"))
}

/// A crate past this many non-empty lines (its own src/) is a compile bottleneck of its own.
pub const BIG_CRATE_LINES: usize = 40_000;

/// The longest chain of workspace crates, each depending on the next (normal dependencies only).
pub fn longest_chain(edges: &BTreeMap<String, Vec<String>>) -> Vec<String> {
    fn walk(n: &str, edges: &BTreeMap<String, Vec<String>>, memo: &mut BTreeMap<String, Vec<String>>,
            path: &mut BTreeSet<String>) -> Vec<String> {
        if let Some(found) = memo.get(n) {
            return found.clone();
        }
        if !path.insert(n.to_string()) {
            return Vec::new(); // a cycle (dev-dependencies aside, cargo forbids it): stop here
        }
        let mut best: Vec<String> = Vec::new();
        for next in edges.get(n).into_iter().flatten() {
            let tail = walk(next, edges, memo, path);
            if tail.len() > best.len() {
                best = tail;
            }
        }
        path.remove(n);
        let mut chain = vec![n.to_string()];
        chain.extend(best);
        memo.insert(n.to_string(), chain.clone());
        chain
    }
    let mut memo = BTreeMap::new();
    let mut best = Vec::new();
    for n in edges.keys() {
        let c = walk(n, edges, &mut memo, &mut BTreeSet::new());
        if c.len() > best.len() {
            best = c;
        }
    }
    best
}

/// For each link of the longest chain, the longest chain once that link is cut: only cuts that make it
/// shorter are worth a refactor (another path of the same length otherwise takes its place).
pub fn chain_cuts(edges: &BTreeMap<String, Vec<String>>) -> Vec<(String, String, usize)> {
    let chain = longest_chain(edges);
    let mut out = Vec::new();
    for pair in chain.windows(2) {
        let mut cut = edges.clone();
        if let Some(deps) = cut.get_mut(&pair[0]) {
            deps.retain(|d| d != &pair[1]);
        }
        let after = longest_chain(&cut).len();
        if after < chain.len() {
            out.push((pair[0].clone(), pair[1].clone(), after));
        }
    }
    out.sort_by_key(|c| c.2);
    out
}

/// `a/b/../c` → `a/c`, without touching the disk.
pub fn lexical(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            std::path::Component::ParentDir => { out.pop(); }
            std::path::Component::CurDir => {}
            other => out.push(other.as_os_str()),
        }
    }
    out
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else { return };
    for e in entries.flatten() {
        let path = e.path();
        let Ok(kind) = e.file_type() else { continue };
        if kind.is_dir() {
            if path.file_name().is_some_and(|n| n == "target") {
                continue;
            }
            rust_files(&path, out);
        } else if path.extension().is_some_and(|x| x == "rs") {
            out.push(path);
        }
    }
}

/// The text with `//` comments dropped (doc comments too: a crate named only in a doc example is not used).
fn code_only(text: &str) -> String {
    text.lines().map(|l| l.split("//").next().unwrap_or("")).collect::<Vec<_>>().join("\n")
}

/// `ident` as a whole word (letters, digits and `_` on neither side).
pub fn mentions(code: &str, ident: &str) -> bool {
    let word = |c: char| c.is_ascii_alphanumeric() || c == '_';
    code.match_indices(ident).any(|(at, _)| {
        let before = code[..at].chars().next_back();
        let after = code[at + ident.len()..].chars().next();
        !before.is_some_and(word) && !after.is_some_and(word)
    })
}

/// Doctests rustdoc compiles: opening ``` fences in `///` or `//!` comments whose language is Rust (none, `rust`,
/// or rustdoc's attributes), not `ignore` or another language.
pub fn doctests(text: &str) -> usize {
    let (mut count, mut open) = (0, false);
    for line in text.lines() {
        let t = line.trim_start();
        let Some(doc) = t.strip_prefix("///").or_else(|| t.strip_prefix("//!")) else { continue };
        let Some(lang) = doc.trim().strip_prefix("```") else { continue };
        if open {
            open = false;
            continue;
        }
        open = true;
        let attrs: Vec<&str> = lang.split(',').map(str::trim).filter(|a| !a.is_empty()).collect();
        let rustdoc = ["rust", "no_run", "should_panic", "compile_fail", "edition2015", "edition2018", "edition2021"];
        let compiled = !attrs.contains(&"ignore")
            && attrs.iter().all(|a| rustdoc.contains(a) || a.starts_with("edition"));
        if compiled {
            count += 1;
        }
    }
    count
}

fn edition_before_2024(edition: &str) -> bool {
    edition.parse::<u32>().map(|y| y < 2024).unwrap_or(false)
}

/// Why a dependency no code names may still be needed, or None: crates linked for what they do at link time
/// (`-sys` crates, allocators, `links`), and derives a re-export brings in (serde's generated code names `serde`).
pub fn doubt(dep: &str, code: &str) -> Option<&'static str> {
    if dep.ends_with("-sys") || dep.ends_with("_sys") {
        return Some("a -sys crate links a native library: it can be needed without being named");
    }
    if ["alloc", "jemalloc", "mimalloc", "openssl", "native-tls", "rustls"].iter().any(|w| dep.contains(w)) {
        return Some("an allocator or TLS backend can be chosen by being linked, not named");
    }
    let derives = |names: &[&str]| names.iter().any(|n| code.contains(n));
    // serde's derive names `serde` in the code it writes; serde_json is never needed by a derive
    if matches!(dep, "serde" | "serde_derive") && derives(&["Serialize", "Deserialize"]) {
        return Some("the crate derives Serialize/Deserialize through a re-export: serde's generated code needs serde");
    }
    if dep.contains("thiserror") && derives(&["Error)]", "Error,"]) {
        return Some("a derived Error may come through a re-export of thiserror");
    }
    None
}

/// `manifest` with the dependency lines of `remove` (dependency names) taken out: only one-line entries
/// (`x = "1"`, `x.workspace = true`, `x = { … }`) inside a dependencies section; anything else stays, so the
/// patch never guesses. Returns the new text and the names it removed.
pub fn without_dependencies(manifest: &str, remove: &[String]) -> (String, Vec<String>) {
    let mut in_deps = false;
    let mut removed = Vec::new();
    let mut out = Vec::new();
    for line in manifest.lines() {
        let t = line.trim();
        if t.starts_with('[') {
            let section = t.trim_matches(|c| c == '[' || c == ']');
            in_deps = section.ends_with("dependencies") && !section.contains("dependencies.");
        }
        if in_deps && !t.starts_with('#') && !t.starts_with('[') {
            let key = t.split(['=', '.', ' ']).next().unwrap_or("").trim_matches('"');
            let one_line = t.contains('=') && (!t.contains('{') || t.ends_with('}'));
            if one_line && remove.iter().any(|r| r == key) && !removed.contains(&key.to_string()) {
                removed.push(key.to_string());
                continue;
            }
        }
        out.push(line);
    }
    let mut text = out.join("\n");
    if manifest.ends_with('\n') {
        text.push('\n');
    }
    (text, removed)
}

/// A unified diff removing every high-confidence unused dependency, one manifest at a time (`diff -u`), for a
/// person to read and apply with `git apply` or `patch -p0`. Nothing is changed here.
pub fn patch(report: &Value) -> Result<(String, usize), String> {
    let spot = report["spots"].as_array().and_then(|s| s.iter().find(|s| s["id"] == "unused-deps"))
        .ok_or("no unused-deps spot in the report")?;
    let mut by_manifest: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for item in spot["all"].as_array().into_iter().flatten().filter(|i| i["confidence"] == "high") {
        if let (Some(m), Some(d)) = (item["manifest"].as_str(), item["dependency"].as_str()) {
            by_manifest.entry(m.to_string()).or_default().push(d.to_string());
        }
    }
    let root = report["workspace"].as_str().unwrap_or("");
    let (mut diff, mut count) = (String::new(), 0);
    let scratch = std::env::temp_dir().join(format!("crust-patch-{}", std::process::id()));
    fs::create_dir_all(&scratch).map_err(|e| e.to_string())?;
    for (manifest, deps) in &by_manifest {
        let Ok(old) = fs::read_to_string(manifest) else { continue };
        let (new, removed) = without_dependencies(&old, deps);
        if removed.is_empty() {
            continue;
        }
        count += removed.len();
        let rel = manifest.strip_prefix(root).unwrap_or(manifest).trim_start_matches('/');
        let after = scratch.join("after.toml");
        fs::write(&after, &new).map_err(|e| e.to_string())?;
        let out = Command::new("diff").args(["-u", "--label", &format!("a/{rel}"), "--label", &format!("b/{rel}")])
            .arg(manifest).arg(&after).output().map_err(|e| format!("diff did not run: {e}"))?;
        diff.push_str(&String::from_utf8_lossy(&out.stdout));
    }
    let _ = fs::remove_dir_all(&scratch);
    Ok((diff, count))
}

/// The names `[workspace.dependencies]` declares, from the root manifest's text.
pub fn workspace_dependency_names(root_manifest: &str) -> BTreeSet<String> {
    let mut inside = false;
    let mut out = BTreeSet::new();
    for line in root_manifest.lines() {
        let t = line.trim();
        if t.starts_with('[') {
            inside = t == "[workspace.dependencies]";
            continue;
        }
        if inside && !t.starts_with('#') && t.contains('=') {
            let key = t.split(['=', '.', ' ']).next().unwrap_or("").trim_matches('"');
            if !key.is_empty() {
                out.insert(key.to_string());
            }
        }
    }
    out
}

/// One member's dependency lines that name a workspace dependency without inheriting it (`x = "1"`).
pub fn not_inherited(member_manifest: &str, workspace: &BTreeSet<String>) -> Vec<String> {
    let mut inside = false;
    let mut out = Vec::new();
    for line in member_manifest.lines() {
        let t = line.trim();
        if t.starts_with('[') {
            let s = t.trim_matches(|c| c == '[' || c == ']');
            inside = s.ends_with("dependencies") && !s.contains("dependencies.");
            continue;
        }
        if inside && !t.starts_with('#') && t.contains('=') && !t.contains("workspace") && !t.contains("path") {
            let key = t.split(['=', '.', ' ']).next().unwrap_or("").trim_matches('"');
            if workspace.contains(key) {
                out.push(key.to_string());
            }
        }
    }
    out
}

/// Removes every high-confidence unused dependency (one-line entries only, as `patch` writes them), the
/// original manifests kept under `backup` by their path in the workspace. Returns (manifests, entries) changed.
pub fn remove_unused(report: &Value, backup: &Path) -> Result<(usize, usize), String> {
    let spot = report["spots"].as_array().and_then(|s| s.iter().find(|s| s["id"] == "unused-deps"))
        .ok_or("no unused-deps spot in the report")?;
    let mut by_manifest: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for item in spot["all"].as_array().into_iter().flatten().filter(|i| i["confidence"] == "high") {
        if let (Some(m), Some(d)) = (item["manifest"].as_str(), item["dependency"].as_str()) {
            by_manifest.entry(m.to_string()).or_default().push(d.to_string());
        }
    }
    let root = report["workspace"].as_str().unwrap_or("");
    let (mut files, mut entries) = (0, 0);
    for (manifest, deps) in &by_manifest {
        let old = fs::read_to_string(manifest).map_err(|e| format!("{manifest}: {e}"))?;
        let (new, removed) = without_dependencies(&old, deps);
        if removed.is_empty() {
            continue;
        }
        let keep = backup.join(manifest.strip_prefix(root).unwrap_or(manifest).trim_start_matches('/'));
        if let Some(dir) = keep.parent() {
            fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        fs::write(&keep, &old).map_err(|e| e.to_string())?;
        fs::write(manifest, new).map_err(|e| format!("{manifest}: {e}"))?;
        files += 1;
        entries += removed.len();
    }
    Ok((files, entries))
}

/// The weak spots of the workspace `meta` describes. `read_sources` = false skips the source scans (unused
/// dependencies, doctests): for tests of the manifest-only checks.
/// Build scripts whose recorded `rerun-if-changed` paths make cargo rerun them on every build: a path that does
/// not exist (always stale), a `.git` directory (cargo scans a watched directory recursively, and `.git/index`
/// changes on every `git status`). Generated files in the target folder are fine (a script depending on another
/// script's output). Only each crate's newest run is judged. Read from the `output` file cargo keeps
/// per build-script run (target/<profile>/build/<crate>-<hash>/output), so it is what the script printed, not a
/// guess from its source. The MacroCrawler engine's local-agent watched `.git` and recompiled 10 crates (~5 min)
/// on every build (2026-12-02).
/// `package_dirs` maps a package name to its folder: cargo reads a relative watch path against it.
pub fn churning_watches(target_dir: &Path, package_dirs: &BTreeMap<String, PathBuf>) -> Vec<(String, String, &'static str)> {
    let mut found: BTreeSet<(String, String, &'static str)> = BTreeSet::new();
    for profile in ["release", "debug"] {
        let Ok(entries) = fs::read_dir(target_dir.join(profile).join("build")) else { continue };
        // only each crate's newest run counts: older hash folders are what the script printed before a fix
        let mut newest: BTreeMap<String, (std::time::SystemTime, PathBuf)> = BTreeMap::new();
        for entry in entries.flatten() {
            let output = entry.path().join("output");
            let Ok(modified) = fs::metadata(&output).and_then(|m| m.modified()) else { continue };
            let dir = entry.file_name().to_string_lossy().to_string();
            // "<crate>-<16 hex>": the crate is everything before the hash
            let krate = dir.rsplit_once('-').map_or(dir.as_str(), |(name, _)| name).to_string();
            if newest.get(&krate).map_or(true, |(seen, _)| modified > *seen) {
                newest.insert(krate, (modified, output));
            }
        }
        for (krate, (_, output)) in newest {
            let Ok(text) = fs::read_to_string(&output) else { continue };
            for line in text.lines() {
                let Some(path) = line.strip_prefix("cargo::rerun-if-changed=")
                    .or_else(|| line.strip_prefix("cargo:rerun-if-changed=")) else { continue };
                let path = path.trim();
                if path.is_empty() {
                    continue;
                }
                // relative: against the package's folder, as cargo does; a package we can't place is not judged
                let watched = if Path::new(path).is_absolute() {
                    PathBuf::from(path)
                } else if let Some(dir) = package_dirs.get(&krate) {
                    dir.join(path)
                } else {
                    continue;
                };
                let why = if !watched.exists() {
                    "missing: cargo counts a watched path that does not exist as changed, every build"
                } else if watched.is_dir() && watched.file_name().is_some_and(|n| n == ".git") {
                    "the .git directory: scanned recursively, and .git/index changes on every git status"
                } else {
                    continue;
                };
                found.insert((krate.clone(), watched.display().to_string(), why));
            }
        }
    }
    found.into_iter().collect()
}

/// The filesystem type a path lives on, by the longest mount point in /proc/mounts that holds it (Linux only;
/// `None` elsewhere or when unreadable). Symlinks resolved first: a target/ that links to a USB drive is that drive.
pub fn filesystem_of(path: &Path, mounts: &str) -> Option<String> {
    let real = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    mounts
        .lines()
        .filter_map(|line| {
            let mut parts = line.split_whitespace();
            let (_, point, kind) = (parts.next()?, parts.next()?, parts.next()?);
            // /proc/mounts writes a space in a mount point as \040
            let point = point.replace("\\040", " ");
            real.starts_with(&point).then(|| (point.len(), kind.to_string()))
        })
        .max_by_key(|(len, _)| *len)
        .map(|(_, kind)| kind)
}

/// Profiles of the workspace manifest that turn `incremental = true` on (a plain read of the [profile.*] tables).
pub fn incremental_profiles(manifest: &str) -> Vec<String> {
    let mut current: Option<String> = None;
    let mut found = Vec::new();
    for line in manifest.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            current = line.trim_matches(|c| c == '[' || c == ']').strip_prefix("profile.").map(str::to_string);
        } else if let Some(profile) = &current {
            let compact: String = line.split('#').next().unwrap_or("").chars().filter(|c| !c.is_whitespace()).collect();
            if compact == "incremental=true" && !found.contains(profile) {
                found.push(profile.clone());
            }
        }
    }
    found
}

pub fn analyze(meta: &Value, read_sources: bool, top: usize) -> Value {
    let members: Vec<&Value> = meta["packages"].as_array().map(|p| p.iter().collect()).unwrap_or_default();
    let names: BTreeSet<String> = members.iter().filter_map(|p| p["name"].as_str().map(str::to_string)).collect();
    let mut unused: Vec<Value> = Vec::new();
    let mut tests: Vec<(String, usize)> = Vec::new();
    let mut docs: Vec<(String, usize, String)> = Vec::new();
    let mut variants: BTreeMap<String, BTreeMap<String, Vec<String>>> = BTreeMap::new();
    let (mut build_scripts, mut proc_macros) = (Vec::new(), Vec::new());
    let mut sizes: Vec<(String, usize)> = Vec::new();
    let mut derives: Vec<(String, usize)> = Vec::new();
    let mut eager_scripts: Vec<String> = Vec::new();
    let mut full_features: Vec<Value> = Vec::new();
    let mut tool_bins: Vec<(String, usize)> = Vec::new();
    let root_manifest = meta["workspace_root"].as_str()
        .and_then(|r| fs::read_to_string(Path::new(r).join("Cargo.toml")).ok()).unwrap_or_default();
    let workspace_deps = workspace_dependency_names(&root_manifest);
    let mut uninherited: Vec<Value> = Vec::new();
    let mut edges: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for p in &members {
        let name = p["name"].as_str().unwrap_or("?").to_string();
        let dir = Path::new(p["manifest_path"].as_str().unwrap_or(".")).parent().unwrap_or(Path::new(".")).to_path_buf();
        let targets = p["targets"].as_array().cloned().unwrap_or_default();
        let kinds = |t: &Value| t["kind"].as_array().cloned().unwrap_or_default();
        let has = |t: &Value, k: &str| kinds(t).iter().any(|x| x == k);
        let test_bins = targets.iter().filter(|t| has(t, "test")).count();
        if let Ok(own) = fs::read_to_string(p["manifest_path"].as_str().unwrap_or("")) {
            for dep in not_inherited(&own, &workspace_deps) {
                uninherited.push(json!({"crate": name, "dependency": dep}));
            }
        }
        // tool binaries every `cargo build -p` / `cargo test` links, unless required-features gates them
        let ungated = targets.iter().filter(|t| has(t, "bin")
            && t["required-features"].as_array().map_or(true, |f| f.is_empty())
            && t["src_path"].as_str().is_some_and(|s| s.contains("/src/bin/"))).count();
        // explicit [[bin]] entries are a person's choice (the product's own binaries), as gate-bins sees it
        let chosen = fs::read_to_string(p["manifest_path"].as_str().unwrap_or("")).is_ok_and(|m| m.contains("[[bin]]"));
        if ungated >= 3 && !chosen {
            tool_bins.push((name.clone(), ungated));
        }
        if test_bins >= 2 {
            tests.push((name.clone(), test_bins));
        }
        if targets.iter().any(|t| has(t, "custom-build")) {
            build_scripts.push(name.clone());
            // without a rerun-if line, cargo reruns the script when any file of the package changes
            let script = targets.iter().find(|t| has(t, "custom-build")).and_then(|t| t["src_path"].as_str())
                .and_then(|s| fs::read_to_string(s).ok()).unwrap_or_default();
            if !script.is_empty() && !script.contains("rerun-if-changed") && !script.contains("rerun-if-env-changed") {
                eager_scripts.push(name.clone());
            }
        }
        for d in p["dependencies"].as_array().into_iter().flatten() {
            let dep = d["name"].as_str().unwrap_or("").to_string();
            if names.contains(&dep) && d["kind"].is_null() {
                edges.entry(name.clone()).or_default().push(dep.clone());
            }
            let asks_all = d["features"].as_array().into_iter().flatten()
                .any(|f| matches!(f.as_str(), Some("full" | "all")));
            if asks_all {
                full_features.push(json!({"crate": name, "dependency": dep}));
            }
        }
        if targets.iter().any(|t| has(t, "proc-macro")) {
            proc_macros.push(name.clone());
        }
        for d in p["dependencies"].as_array().into_iter().flatten() {
            if !d["kind"].is_null() || names.contains(d["name"].as_str().unwrap_or("")) {
                continue; // feature variants: normal registry dependencies only
            }
            let mut features: Vec<String> =
                d["features"].as_array().into_iter().flatten().filter_map(|f| f.as_str().map(str::to_string)).collect();
            features.sort();
            // workspace inheritance lists a feature twice (the workspace's and the member's): one request
            features.dedup();
            let key = format!("default-features={} [{}]", d["uses_default_features"].as_bool().unwrap_or(true), features.join(","));
            variants.entry(d["name"].as_str().unwrap_or("?").to_string()).or_default().entry(key).or_default().push(name.clone());
        }
        if !read_sources {
            continue;
        }
        // the crate's folder, and every folder a target's source sits in: a target may keep its code elsewhere
        // (`[[bin]] path = "../other/src/main.rs"`), and the dependencies it uses are this crate's
        let mut roots: Vec<PathBuf> = vec![dir.clone()];
        for t in &targets {
            // cargo reports `…/crate/../other/src/main.rs`: resolved first, or it seems to sit inside the crate
            if let Some(parent) = t["src_path"].as_str().map(|s| lexical(Path::new(s))).and_then(|p| p.parent().map(Path::to_path_buf)) {
                if !parent.starts_with(&dir) && !roots.iter().any(|r| parent.starts_with(r)) {
                    roots.push(parent);
                }
            }
        }
        let mut files = Vec::new();
        for root in &roots {
            rust_files(root, &mut files);
        }
        files.sort();
        files.dedup();
        let texts: Vec<(PathBuf, String)> =
            files.into_iter().filter_map(|f| fs::read_to_string(&f).ok().map(|t| (f, t))).collect();
        let code: String = texts.iter().map(|(_, t)| code_only(t)).collect::<Vec<_>>().join("\n");
        let own_lines: usize = texts.iter().filter(|(f, _)| f.starts_with(dir.join("src")))
            .map(|(_, t)| t.lines().filter(|l| !l.trim().is_empty()).count()).sum();
        sizes.push((name.clone(), own_lines));
        let serde_derives = code.lines()
            .filter(|l| l.contains("derive(") && (l.contains("Serialize") || l.contains("Deserialize"))).count();
        if serde_derives > 0 {
            derives.push((name.clone(), serde_derives));
        }
        let via_features: String = p["features"].as_object().map(|f| f.values().map(|v| v.to_string()).collect::<Vec<_>>().join(" ")).unwrap_or_default();
        for d in p["dependencies"].as_array().into_iter().flatten() {
            let dep = d["name"].as_str().unwrap_or("");
            let ident = d["rename"].as_str().unwrap_or(dep).replace('-', "_");
            // an optional dependency a feature forwards ("dep:x", "x/feature") is wired, even when no code names it
            // a dependency a feature names ("dep:x", "x/f", "x?/f", or plain "x") must stay: the manifest needs it
            let forwarded = via_features.contains(&format!("dep:{dep}"))
                || via_features.contains(&format!("\"{dep}/"))
                || via_features.contains(&format!("\"{dep}?/"))
                || via_features.contains(&format!("\"{dep}\""));
            if forwarded || mentions(&code, &ident) {
                continue;
            }
            let doubt = doubt(dep, &code);
            unused.push(json!({"crate": name, "dependency": dep, "kind": d["kind"].as_str().unwrap_or("normal"),
                "confidence": if doubt.is_some() { "low" } else { "high" }, "why_low": doubt,
                "manifest": p["manifest_path"]}));
        }
        let edition = p["edition"].as_str().unwrap_or("2021");
        let has_lib = targets.iter().any(|t| has(t, "lib") && t["doctest"].as_bool().unwrap_or(true));
        if has_lib && edition_before_2024(edition) {
            let n: usize = texts.iter().filter(|(f, _)| f.starts_with(dir.join("src"))).map(|(_, t)| doctests(t)).sum();
            if n > 0 {
                docs.push((name.clone(), n, edition.to_string()));
            }
        }
    }
    tests.sort_by(|a, b| b.1.cmp(&a.1));
    docs.sort_by(|a, b| b.1.cmp(&a.1));
    sizes.sort_by(|a, b| b.1.cmp(&a.1));
    derives.sort_by(|a, b| b.1.cmp(&a.1));
    let big: Vec<&(String, usize)> = sizes.iter().filter(|s| s.1 >= BIG_CRATE_LINES).collect();
    let chain = longest_chain(&edges);
    let cuts = chain_cuts(&edges);
    let all_derives: usize = derives.iter().map(|d| d.1).sum();
    let mut churn: Vec<(String, BTreeMap<String, Vec<String>>)> =
        variants.into_iter().filter(|(_, v)| v.len() > 1).collect();
    churn.sort_by(|a, b| b.1.len().cmp(&a.1.len()).then(a.0.cmp(&b.0)));
    let extra_test_bins: usize = tests.iter().map(|t| t.1 - 1).sum();
    let doctest_bins: usize = docs.iter().map(|d| d.1).sum();
    let spots = vec![
        json!({
            "id": "unused-deps", "found": unused.len(), "measured": read_sources,
            "weakness": "rustc never warns about a dependency nothing uses: the unused_crate_dependencies lint is allow-by-default, so each one is compiled (and linked) for nothing",
            "evidence": "rust-lang/rust compiler/rustc_lint_defs/src/builtin.rs: UNUSED_CRATE_DEPENDENCIES, Allow",
            "fix": "remove each from its Cargo.toml (check a feature or macro doesn't need it first); keep them out with `#![warn(unused_crate_dependencies)]` in the crate root",
            "high_confidence": unused.iter().filter(|u| u["confidence"] == "high").count(),
            "items": unused.iter().take(top).cloned().collect::<Vec<_>>(),
            "all": unused,
        }),
        json!({
            "id": "test-binaries", "found": extra_test_bins,
            "weakness": "every file in tests/ is its own test binary, and each links the crate's whole dependency graph: N files cost N links",
            "evidence": "rust-lang/cargo tests/testsuite/main.rs and rust-analyzer crates/rust-analyzer/tests/slow-tests/main.rs: one binary with modules",
            "fix": "move the files into tests/it/ as modules of one tests/it/main.rs (`mod a; mod b;`): one link per crate",
            "items": tests.iter().take(top).map(|(c, n)| json!({"crate": c, "test_binaries": n})).collect::<Vec<_>>(),
        }),
        json!({
            "id": "doctest-binaries", "found": doctest_bins, "measured": read_sources,
            "weakness": "before edition 2024 rustdoc compiles and links every doctest as its own binary",
            "evidence": "rust-lang/rust src/librustdoc/doctest.rs: merged doctests (one binary per crate) from edition 2024",
            "fix": "edition = \"2024\" for the crate (cargo fix --edition first), or mark examples that needn't run `no_run`/`ignore`; `cargo test --lib --tests` skips them in the build loop",
            "items": docs.iter().take(top).map(|(c, n, e)| json!({"crate": c, "doctests": n, "edition": e})).collect::<Vec<_>>(),
        }),
        json!({
            "id": "feature-churn", "found": churn.len(),
            "weakness": "cargo unifies a dependency's features per build: members that ask for different features make every `-p` build of a different member compile that dependency again",
            "evidence": "nextest-rs/nextest workspace-hack/ (generated by cargo hakari): one feature set for the whole workspace",
            "fix": "declare the dependency once in [workspace.dependencies] with the union of features, or keep a workspace-hack crate (cargo hakari)",
            "items": churn.iter().take(top).map(|(dep, v)| json!({"dependency": dep, "variants": v.len(),
                "asked": v.iter().map(|(k, m)| json!({"features": k, "members": m.len()})).collect::<Vec<_>>()})).collect::<Vec<_>>(),
        }),
        json!({
            "id": "build-order", "found": build_scripts.len() + proc_macros.len(),
            "weakness": "a build script or proc-macro crate must be compiled and run before any crate that uses it can start: they serialize the start of the build",
            "evidence": "dtolnay/syn (features decide how much of syn every derive pulls); bevy .cargo/config_fast_builds.toml (cache-proc-macros)",
            "fix": "keep build scripts small and dependency-free, put generated code in the source tree when it rarely changes, and keep proc-macro crates on syn's smallest feature set",
            "items": json!({"build_scripts": build_scripts.iter().take(top).collect::<Vec<_>>(),
                            "proc_macros": proc_macros.iter().take(top).collect::<Vec<_>>()}),
        }),
        json!({
            "id": "not-inherited", "found": uninherited.len(),
            "weakness": "a member that declares its own version and features of a dependency the workspace already defines asks for a different feature set: cargo compiles that dependency again for its -p builds",
            "evidence": "rust-lang/cargo: [workspace.dependencies] with `x.workspace = true` (cargo's own workspace, Cargo.toml) keeps one declaration",
            "fix": "replace the member's line with `x.workspace = true` (keep optional = true / extra features there); version requirements compatible with the workspace's change nothing in Cargo.lock",
            "items": uninherited.iter().take(top).cloned().collect::<Vec<_>>(),
        }),
        json!({
            "id": "bin-links", "found": tool_bins.iter().map(|t| t.1).sum::<usize>(),
            "weakness": "cargo links every binary of a package for `cargo build -p` and before the package's integration tests run, used by a test or not",
            "evidence": "rust-lang/cargo: integration tests get CARGO_BIN_EXE_<name>, so the package's binaries are built first; [[bin]] required-features is the switch",
            "fix": "`cargo crust gate-bins --crate NAME --feature tools --apply`: tool binaries only with --features tools",
            "items": tool_bins.iter().take(top).map(|(c, n)| json!({"crate": c, "tool_binaries": n})).collect::<Vec<_>>(),
        }),
        json!({
            "id": "crate-size", "found": big.len(), "measured": read_sources,
            "weakness": "the crate is rustc's unit of work: one big crate is parsed, type-checked and borrow-checked mostly on one thread, and every crate after it waits",
            "evidence": "rust-lang/rust-analyzer: 36 crates for one program; rustc's parallel front end is nightly-only (bevy config_fast_builds.toml, -Zthreads)",
            "fix": format!("split crates over {BIG_CRATE_LINES} lines along their modules (types and contracts in one crate, the work in others), so they compile side by side and a change rebuilds less"),
            "items": big.iter().take(top).map(|(c, n)| json!({"crate": c, "lines": n})).collect::<Vec<_>>(),
        }),
        json!({
            "id": "dependency-chain", "found": chain.len(),
            "weakness": "a crate can only start when every crate it depends on is done: the longest chain of workspace crates is the least a full build can take, however many cores",
            "evidence": "rust-lang/cargo's job queue (src/core/compiler/job_queue): a unit waits for its dependencies; cargo --timings shows the chain",
            "fix": if cuts.is_empty() {
                "no single cut shortens it: other paths of the same length run beside it; shorten the shared tail (its crates are the ones every path passes)".to_string()
            } else {
                format!("cut a link that shortens it (cuts below, measured): the best brings it from {} to {} crates", chain.len(), cuts[0].2)
            },
            "cuts": cuts.iter().map(|(a, b, n)| json!({"from": a, "to": b, "chain_after": n})).collect::<Vec<_>>(),
            "items": chain.iter().enumerate().map(|(i, c)| json!({"step": i + 1, "crate": c})).collect::<Vec<_>>(),
        }),
        {
            // incremental caches hard-link files between sessions; exFAT/FAT/NTFS can't, so rustc copies them
            let target = meta["target_directory"].as_str().map(PathBuf::from);
            let fs_kind = target.as_deref().and_then(|t| {
                fs::read_to_string("/proc/mounts").ok().and_then(|m| filesystem_of(t, &m))
            });
            let no_links = fs_kind.as_deref()
                .is_some_and(|k| matches!(k, "exfat" | "vfat" | "msdos" | "ntfs" | "ntfs3" | "fuseblk"));
            let profiles = meta["workspace_root"].as_str()
                .and_then(|root| fs::read_to_string(Path::new(root).join("Cargo.toml")).ok())
                .map(|m| incremental_profiles(&m)).unwrap_or_default();
            let hits: Vec<&String> = if no_links { profiles.iter().collect() } else { Vec::new() };
            json!({
                "id": "incremental-without-hardlinks", "found": hits.len(),
                "weakness": "incremental compilation hard-links its cache between sessions; on a filesystem without hard links (exFAT, FAT, NTFS) rustc copies the files instead, every session, for every crate it touches",
                "evidence": "rustc_incremental/src/persist/fs.rs: 'hard linking files in the incremental compilation cache failed. copying files instead'",
                "fix": format!("put the target folder (or at least its incremental caches) on a filesystem with hard links (ext4, btrfs, xfs){}",
                               fs_kind.as_deref().map(|k| format!("; it is on {k} now")).unwrap_or_default()),
                "items": hits.iter().map(|p| json!({"profile": p, "filesystem": fs_kind})).collect::<Vec<_>>(),
            })
        },
        {
            let package_dirs: BTreeMap<String, PathBuf> = meta["packages"].as_array().into_iter().flatten()
                .filter_map(|p| Some((p["name"].as_str()?.to_string(),
                                      Path::new(p["manifest_path"].as_str()?).parent()?.to_path_buf())))
                .collect();
            let watches = meta["target_directory"].as_str()
                .map(|t| churning_watches(Path::new(t), &package_dirs)).unwrap_or_default();
            json!({
                "id": "build-script-watch", "found": watches.len(),
                "weakness": "a build script watching a path that is always 'changed' reruns on every build, and every crate after it recompiles, though no source changed",
                "evidence": "rust-lang/cargo src/core/compiler/fingerprint/mod.rs (LocalFingerprint::RerunIfChanged: a missing path is stale; a directory is compared by its newest file); read from target/<profile>/build/*/output",
                "fix": "watch the files the script reads (.git/HEAD, the branch ref, packed-refs), never .git or target paths; print a watch only for a file that exists",
                "items": watches.iter().take(top).map(|(c, p, w)| json!({"crate": c, "path": p, "why": w})).collect::<Vec<_>>(),
            })
        },
        json!({
            "id": "build-script-rerun", "found": eager_scripts.len(),
            "weakness": "a build script that prints no rerun-if line is rerun when any file of its package changes (cargo's 'old style' fingerprint), and every crate after it recompiles",
            "evidence": "rust-lang/cargo src/compiler/fingerprint/mod.rs: 'an mtime change of *any* file in the package will cause the build script to be re-run'",
            "fix": "print `cargo::rerun-if-changed=<the files it reads>` (and rerun-if-env-changed for its variables) from the script",
            "items": eager_scripts.iter().take(top).map(|c| json!({"crate": c})).collect::<Vec<_>>(),
        }),
        json!({
            "id": "full-features", "found": full_features.len(),
            "weakness": "a dependency's \"full\" feature compiles every part of it, used or not: cargo can't tell which parts the code needs",
            "evidence": "tokio-rs/tokio tokio/Cargo.toml: full = [fs, io-util, io-std, macros, net, parking_lot, process, rt, rt-multi-thread, signal, sync, time]",
            "fix": "list only the features the crate uses (tokio: often rt-multi-thread, macros, sync, time)",
            "items": full_features.iter().take(top).cloned().collect::<Vec<_>>(),
        }),
        json!({
            "id": "derive-weight", "found": all_derives, "measured": read_sources,
            "weakness": "every serde derive expands into generated code rustc then type-checks and optimises: thousands of derives weigh like a big crate of hand-written code",
            "evidence": "rust-lang/rustc-perf collector/compile-benchmarks: serde_derive and derive-stress are benchmarks of their own",
            "fix": "derive Serialize/Deserialize only on types that cross a boundary (files, the wire), not on internal ones; keep derive-heavy contract types in their own crate so a change elsewhere doesn't recompile them",
            "items": derives.iter().take(top).map(|(c, n)| json!({"crate": c, "serde_derives": n})).collect::<Vec<_>>(),
        }),
        json!({
            "id": "nightly-only", "found": 0,
            "weakness": "stable rustc instantiates generics again in every crate of an optimised build, and its front end (parsing, type checking, borrow checking) runs on one thread",
            "evidence": "bevyengine/bevy .cargo/config_fast_builds.toml: -Zshare-generics=y, -Zthreads=0, -Zcache-proc-macros, -Zno-embed-metadata",
            "fix": "only on a nightly toolchain: RUSTFLAGS=\"-Zshare-generics=y -Zthreads=8\" for a local build loop; never for the shipped binary",
            "items": [],
        }),
    ];
    json!({
        "schema_version": 12, "kind": "weak_spots", "members": members.len(),
        "workspace": meta["workspace_root"], "sources_read": read_sources,
        "spots": spots,
    })
}

pub fn render(v: &Value) {
    println!("CRust 12.3 — where rustc and cargo are weak, on {} ({} members)", v["workspace"].as_str().unwrap_or("?"), v["members"]);
    for s in v["spots"].as_array().into_iter().flatten() {
        let sure = s["high_confidence"].as_u64().map(|n| format!(" ({n} high confidence)")).unwrap_or_default();
        println!("\n[{}] {} found{sure}", s["id"].as_str().unwrap_or("?"), s["found"]);
        println!("  weak:  {}", s["weakness"].as_str().unwrap_or(""));
        println!("  fix:   {}", s["fix"].as_str().unwrap_or(""));
        println!("  from:  {}", s["evidence"].as_str().unwrap_or(""));
        match &s["items"] {
            Value::Array(items) => {
                for i in items.iter().take(8) {
                    let line: Vec<String> = i.as_object().into_iter().flatten()
                        .filter(|(k, x)| !["asked", "manifest"].contains(&k.as_str()) && !x.is_null())
                        .map(|(k, x)| format!("{k} {}", x.as_str().map(str::to_string).unwrap_or_else(|| x.to_string()))).collect();
                    println!("    · {}", line.join(" · "));
                }
            }
            Value::Object(o) => {
                for (k, x) in o {
                    let n = x.as_array().map(|a| a.len()).unwrap_or(0);
                    println!("    · {k}: {n} ({})", x.as_array().into_iter().flatten().take(6).filter_map(Value::as_str).collect::<Vec<_>>().join(", "));
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_counts_only_as_a_whole_word_in_code() {
        let code = code_only("use serde_json::Value;\n// tokio is mentioned in a comment\nlet x = regex_lite::Regex::new(\"\");");
        assert!(mentions(&code, "serde_json"));
        assert!(!mentions(&code, "serde"), "serde_json is not serde");
        assert!(!mentions(&code, "tokio"), "a comment is not use");
        assert!(mentions(&code, "regex_lite"));
        assert!(!mentions(&code, "regex"));
    }

    #[test]
    fn code_kept_outside_the_crate_folder_and_feature_names_count_as_use() {
        let n = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let root = std::env::temp_dir().join(format!("crust-weak-{}-{n}", std::process::id()));
        fs::create_dir_all(root.join("proof/src")).unwrap();
        fs::create_dir_all(root.join("proof-hydra/src")).unwrap();
        fs::write(root.join("proof/src/main.rs"), "fn main() { let _ = csv::Reader::from_path(\"x\"); }").unwrap();
        fs::write(root.join("proof-hydra/src/lib.rs"), "").unwrap();
        let meta = json!({"workspace_root": root, "packages": [{
            "name": "proof-hydra", "edition": "2021",
            "manifest_path": root.join("proof-hydra/Cargo.toml"),
            "targets": [{"kind": ["bin"], "src_path": root.join("proof-hydra/../proof/src/main.rs")}],
            "features": {"fleet": ["browser-engine/public-fleet"]},
            "dependencies": [
                {"name": "csv", "kind": null, "features": [], "uses_default_features": true},
                {"name": "browser-engine", "kind": null, "features": [], "uses_default_features": true},
                {"name": "hex", "kind": null, "features": [], "uses_default_features": true}]}]});
        let v = analyze(&meta, true, 10);
        let unused = v["spots"][0]["all"].as_array().unwrap();
        let names: Vec<&str> = unused.iter().filter_map(|u| u["dependency"].as_str()).collect();
        assert_eq!(names, vec!["hex"], "csv is used by the bin kept in ../proof, browser-engine by a feature");
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn the_longest_chain_of_workspace_crates_is_found() {
        let mut e = BTreeMap::new();
        e.insert("app".to_string(), vec!["core".to_string(), "http".to_string()]);
        e.insert("http".to_string(), vec!["core".to_string()]);
        e.insert("core".to_string(), vec!["types".to_string()]);
        assert_eq!(longest_chain(&e), vec!["app", "http", "core", "types"]);
        assert!(longest_chain(&BTreeMap::new()).is_empty());
    }

    #[test]
    fn only_cuts_that_shorten_the_chain_are_listed() {
        let mut e = BTreeMap::new();
        // app → a → core → types, and app → b → core: cutting a→core leaves an equally long path
        e.insert("app".to_string(), vec!["a".to_string(), "b".to_string()]);
        e.insert("a".to_string(), vec!["core".to_string()]);
        e.insert("b".to_string(), vec!["core".to_string()]);
        e.insert("core".to_string(), vec!["types".to_string()]);
        let cuts = chain_cuts(&e);
        assert_eq!(cuts, vec![("core".to_string(), "types".to_string(), 3)], "only the shared tail's link shortens it");
    }

    #[test]
    fn incremental_profiles_and_the_filesystem_under_a_path_are_read() {
        let manifest = "[package]\nname='x'\n[profile.dev]\nincremental = true\n[profile.release]\nopt-level = 2\nincremental = true # fast\n[profile.release-max]\nincremental = false\n";
        assert_eq!(incremental_profiles(manifest), vec!["dev".to_string(), "release".to_string()]);
        let mounts = "/dev/sda2 / ext4 rw 0 0\n/dev/sdh2 /media/robin/\\040build exfat rw 0 0\n";
        assert_eq!(filesystem_of(Path::new("/media/robin/ build/target"), mounts).as_deref(), Some("exfat"));
        assert_eq!(filesystem_of(Path::new("/home/x"), mounts).as_deref(), Some("ext4"));
    }

    #[test]
    fn build_scripts_watching_git_or_missing_paths_are_found() {
        let n = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let root = std::env::temp_dir().join(format!("crust-watch-{}-{n}", std::process::id()));
        let target = root.join("target");
        fs::create_dir_all(root.join(".git")).unwrap();
        fs::write(root.join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
        let out = |krate: &str, text: String| {
            let dir = target.join("release/build").join(format!("{krate}-0123456789abcdef"));
            fs::create_dir_all(&dir).unwrap();
            fs::write(dir.join("output"), text).unwrap();
        };
        out("agent", format!("cargo:rerun-if-changed={}\ncargo:rerun-if-changed={}\ncargo:rustc-env=X=1\n",
            root.join(".git").display(), root.join(".git/HEAD").display()));
        out("gone", format!("cargo::rerun-if-changed={}\n", root.join("nope.txt").display()));
        // an older run of the same crate (before a fix) is not judged
        let old = target.join("release/build/fine-fedcba9876543210");
        fs::create_dir_all(&old).unwrap();
        fs::write(old.join("output"), format!("cargo:rerun-if-changed={}\n", root.join(".git").display())).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        out("fine", format!("cargo:rerun-if-changed={}\n", root.join(".git/HEAD").display()));
        // relative paths are the package's own (registry crates write "build.rs"); unknown packages are skipped
        fs::create_dir_all(root.join("reg")).unwrap();
        fs::write(root.join("reg/build.rs"), "").unwrap();
        out("reg", "cargo:rerun-if-changed=build.rs\ncargo:rerun-if-changed=\n".to_string());
        out("unplaced", "cargo:rerun-if-changed=build.rs\n".to_string());
        let dirs: BTreeMap<String, PathBuf> = [("reg".to_string(), root.join("reg"))].into();
        let found = churning_watches(&target, &dirs);
        let crates: Vec<&str> = found.iter().map(|(c, _, _)| c.as_str()).collect();
        assert_eq!(crates, vec!["agent", "gone"], "{found:?}");
        assert!(found[0].2.contains(".git"));
        assert!(found[1].2.starts_with("missing"));
        let meta = json!({"workspace_root": root, "target_directory": target,
                          "packages": [{"name": "reg", "manifest_path": root.join("reg/Cargo.toml")}]});
        let v = analyze(&meta, false, 10);
        let spot = v["spots"].as_array().unwrap().iter().find(|s| s["id"] == "build-script-watch").unwrap().clone();
        assert_eq!(spot["found"], 2);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn eager_build_scripts_full_features_and_derives_are_counted() {
        let n = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let root = std::env::temp_dir().join(format!("crust-weak2-{}-{n}", std::process::id()));
        fs::create_dir_all(root.join("a/src")).unwrap();
        fs::write(root.join("a/build.rs"), "fn main() { println!(\"cargo:rustc-cfg=x\"); }").unwrap();
        fs::write(root.join("a/src/lib.rs"), "#[derive(Debug, serde::Serialize)]\nstruct A;\n#[derive(Deserialize)]\nstruct B;\nfn t() { tokio::spawn(async {}); }").unwrap();
        let meta = json!({"workspace_root": root, "packages": [{
            "name": "a", "edition": "2021", "manifest_path": root.join("a/Cargo.toml"), "features": {},
            "targets": [{"kind": ["lib"], "src_path": root.join("a/src/lib.rs")},
                        {"kind": ["custom-build"], "src_path": root.join("a/build.rs")}],
            "dependencies": [{"name": "tokio", "kind": null, "features": ["full"], "uses_default_features": true}]}]});
        let v = analyze(&meta, true, 10);
        let spot = |id: &str| v["spots"].as_array().unwrap().iter().find(|s| s["id"] == id).unwrap().clone();
        assert_eq!(spot("build-script-rerun")["found"], 1);
        assert_eq!(spot("full-features")["items"][0]["dependency"], "tokio");
        assert_eq!(spot("derive-weight")["found"], 2);
        assert_eq!(spot("crate-size")["found"], 0);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_crate_needed_for_its_link_or_derive_is_doubted() {
        assert!(doubt("openssl-sys", "").is_some());
        assert!(doubt("mimalloc", "").is_some());
        assert!(doubt("serde", "#[derive(Serialize)] struct A;").is_some());
        assert!(doubt("serde", "struct A;").is_none());
        assert!(doubt("serde_json", "#[derive(Serialize)] struct A;").is_none(), "no derive needs serde_json");
        assert!(doubt("psl", "").is_none());
    }

    #[test]
    fn removing_keeps_the_original_and_takes_only_high_confidence() {
        let n = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let root = std::env::temp_dir().join(format!("crust-rm-{}-{n}", std::process::id()));
        fs::create_dir_all(root.join("c")).unwrap();
        let m = root.join("c/Cargo.toml");
        fs::write(&m, "[dependencies]\nhex.workspace = true\nopenssl-sys = \"0.9\"\n").unwrap();
        let report = json!({"workspace": root, "spots": [{"id": "unused-deps", "all": [
            {"manifest": m, "dependency": "hex", "confidence": "high"},
            {"manifest": m, "dependency": "openssl-sys", "confidence": "low"}]}]});
        assert_eq!(remove_unused(&report, &root.join("backup")).unwrap(), (1, 1));
        assert_eq!(fs::read_to_string(&m).unwrap(), "[dependencies]\nopenssl-sys = \"0.9\"\n");
        assert!(fs::read_to_string(root.join("backup/c/Cargo.toml")).unwrap().contains("hex"));
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn only_one_line_dependency_entries_are_removed() {
        let toml = "[package]\nname = \"a\"\npsl = \"x\"\n\n[dependencies]\npsl.workspace = true\nserde = { version = \"1\", features = [\n  \"derive\"] }\nhex = { version = \"0.4\" }\n# psl = old\n\n[dependencies.url]\nversion = \"2\"\n\n[dev-dependencies]\ntempfile = \"3\"\n";
        let remove: Vec<String> = ["psl", "serde", "hex", "url", "tempfile"].iter().map(|s| s.to_string()).collect();
        let (new, removed) = without_dependencies(toml, &remove);
        assert_eq!(removed, vec!["psl", "hex", "tempfile"]);
        assert!(new.contains("name = \"a\"\npsl = \"x\""), "a key outside a dependencies section stays");
        assert!(new.contains("serde = { version"), "a multi-line entry stays");
        assert!(new.contains("[dependencies.url]\nversion"), "a table entry stays");
        assert!(new.contains("# psl = old"));
        assert!(new.ends_with('\n'));
    }

    #[test]
    fn doctests_are_rust_fences_that_rustdoc_compiles() {
        let src = "/// ```\n/// let a = 1;\n/// ```\n/// ```ignore\n/// x\n/// ```\n/// ```text\n/// x\n/// ```\n//! ```no_run\n//! y\n//! ```\n// ```\n";
        assert_eq!(doctests(src), 2);
    }

    fn package(name: &str, edition: &str, targets: Value, deps: Value) -> Value {
        json!({"name": name, "edition": edition, "manifest_path": format!("/nowhere/{name}/Cargo.toml"),
               "targets": targets, "dependencies": deps, "features": {}})
    }

    #[test]
    fn a_dependency_declared_beside_the_workspace_is_found() {
        let root = "[workspace]\nmembers = []\n\n[workspace.dependencies]\nurl = { version = \"2.4\" }\nzeroize.version = \"1\"\n\n[profile.release]\nlto = false\n";
        let ws = workspace_dependency_names(root);
        assert!(ws.contains("url") && ws.contains("zeroize") && !ws.contains("lto"));
        let member = "[dependencies]\nurl = \"2\"\nzeroize.workspace = true\nown = { path = \"../own\" }\n\n[dev-dependencies]\nzeroize = \"1\"\n";
        assert_eq!(not_inherited(member, &ws), vec!["url", "zeroize"]);
    }

    #[test]
    fn a_feature_listed_twice_by_inheritance_is_one_request() {
        let meta = json!({"workspace_root": "/w", "packages": [
            package("a", "2021", json!([]), json!([{"name": "uuid", "kind": null, "features": ["serde", "v4", "v4"], "uses_default_features": true}])),
            package("b", "2021", json!([]), json!([{"name": "uuid", "kind": null, "features": ["v4", "serde"], "uses_default_features": true}]))]});
        let v = analyze(&meta, false, 10);
        let churn = v["spots"].as_array().unwrap().iter().find(|s| s["id"] == "feature-churn").unwrap().clone();
        assert_eq!(churn["found"], 0);
    }

    #[test]
    fn test_binaries_feature_churn_and_build_order_come_from_the_manifests() {
        let meta = json!({"workspace_root": "/w", "packages": [
            package("a", "2021",
                json!([{"kind": ["lib"]}, {"kind": ["test"]}, {"kind": ["test"]}, {"kind": ["test"]}, {"kind": ["custom-build"]}]),
                json!([{"name": "tokio", "kind": null, "features": ["rt"], "uses_default_features": true},
                       {"name": "b", "kind": null, "features": [], "uses_default_features": true}])),
            package("b", "2024", json!([{"kind": ["proc-macro"]}]),
                json!([{"name": "tokio", "kind": null, "features": ["rt", "macros"], "uses_default_features": true},
                       {"name": "serde", "kind": null, "features": [], "uses_default_features": true}])),
            package("c", "2021", json!([{"kind": ["lib"]}]),
                json!([{"name": "serde", "kind": null, "features": [], "uses_default_features": true}])),
        ]});
        let v = analyze(&meta, false, 10);
        let spot = |id: &str| v["spots"].as_array().unwrap().iter().find(|s| s["id"] == id).unwrap().clone();
        assert_eq!(spot("test-binaries")["found"], 2, "three test files: two links too many");
        let churn = spot("feature-churn");
        assert_eq!(churn["found"], 1, "tokio is asked two ways, serde one, the member b not at all");
        assert_eq!(churn["items"][0]["dependency"], "tokio");
        assert_eq!(spot("build-order")["found"], 2);
    }
}
