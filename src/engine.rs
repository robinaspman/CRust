//! CRust 12.0 — Engine Link. Read-only views of a sectioned Cargo workspace (the MacroCrawler engine):
//!
//! * `engine-map`: how many crates each section's build compiles, and the hub crates (workspace crates
//!   with the most workspace dependents: an edit there rebuilds the most).
//! * `predict`: changed files → their workspace crates → the crates that may rebuild, per section.
//! * `why`: a finished build's plain Cargo output → what was compiled, where the rebuild started, the
//!   "Text file busy" races and the build time.
//!
//! Which crates a build compiles is Cargo's answer, not ours: `cargo tree -p PKG -e normal,build
//! --features …` resolves the features of that one package the way `cargo build -p PKG` does. (`cargo
//! metadata` unifies features across the whole workspace, so every section looked the same there.)
//! The dependency links come from `cargo metadata --all-features`.
//!
//! Like every CRust command these are evidence only: Cargo/rustc decide what rebuilds; nothing here edits
//! a target, a fingerprint, a lockfile or a source file. Reverse-dependency closures are upper bounds.
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const MAX_INPUT: u64 = 256 * 1024 * 1024;

/// The resolved, non-dev dependency graph of one `cargo metadata --all-features` document.
pub struct Graph {
    pub names: BTreeMap<String, String>,          // id -> package name
    pub manifest_dirs: BTreeMap<String, PathBuf>, // workspace member id -> its folder
    pub members: BTreeSet<String>,
    pub deps: BTreeMap<String, BTreeSet<String>>,    // id -> ids it depends on (normal + build)
    pub reverse: BTreeMap<String, BTreeSet<String>>, // id -> ids that depend on it
    pub workspace_root: PathBuf,
    pub versions: BTreeMap<String, String>,         // id -> version
    pub libs: BTreeSet<String>,                     // ids with a library target (lib, rlib, proc-macro …)
    index: BTreeMap<(String, String), String>,     // (name, version) -> id
}

pub fn read_capped(path: &Path) -> Result<Vec<u8>, String> {
    let meta = fs::metadata(path).map_err(|e| format!("Cannot read {}: {e}", path.display()))?;
    if !meta.is_file() || meta.len() > MAX_INPUT {
        return Err(format!("{} must be a regular file <= 256 MiB", path.display()));
    }
    fs::read(path).map_err(|e| format!("Cannot read {}: {e}", path.display()))
}

/// This machine's target triple (`rustc -vV`), so other platforms' crates stay out.
fn host() -> Option<String> {
    let out = Command::new("rustc").arg("-vV").output().ok()?;
    String::from_utf8_lossy(&out.stdout).lines()
        .find_map(|l| l.strip_prefix("host:").map(|h| h.trim().to_string()))
}

/// Run a read-only cargo query offline first; cargo needs every locked crate's sources, so when some were
/// never fetched it fetches them (sources only, nothing compiles; --locked keeps Cargo.lock as it is).
fn cargo_query(args: &[String]) -> Result<Vec<u8>, String> {
    let run = |offline: bool| {
        let mut cmd = Command::new("cargo");
        cmd.args(args).arg("--locked");
        if offline { cmd.arg("--offline"); }
        cmd.output().map_err(|e| format!("Unable to run cargo {}: {e}", args.first().map_or("", String::as_str)))
    };
    let mut output = run(true)?;
    if !output.status.success() && String::from_utf8_lossy(&output.stderr).contains("--offline") {
        output = run(false)?;
    }
    if !output.status.success() {
        return Err(format!("cargo {} failed: {}", args.first().map_or("", String::as_str),
            String::from_utf8_lossy(&output.stderr)));
    }
    Ok(output.stdout)
}

/// `cargo metadata --all-features` (every link that any feature can switch on), or a saved copy.
pub fn load(metadata: Option<&Path>, manifest: &Path) -> Result<Value, String> {
    let bytes = match metadata {
        Some(path) => read_capped(path)?,
        None => {
            let mut args: Vec<String> = ["metadata", "--format-version", "1", "--all-features", "--manifest-path"]
                .iter().map(|s| s.to_string()).collect();
            args.push(manifest.display().to_string());
            if let Some(h) = host() { args.extend(["--filter-platform".to_string(), h]); }
            cargo_query(&args)?
        }
    };
    serde_json::from_slice(&bytes).map_err(|e| format!("Invalid cargo metadata JSON: {e}"))
}

/// The crates one `cargo build -p PACKAGE --features …` compiles, as `cargo tree` prints them
/// (`name vVERSION …` per line), or a saved copy of that output.
pub fn load_tree(saved: Option<&Path>, manifest: &Path, package: &str, features: &[String]) -> Result<String, String> {
    if let Some(path) = saved {
        return Ok(String::from_utf8_lossy(&read_capped(path)?).into_owned());
    }
    let mut args: Vec<String> = ["tree", "-e", "normal,build", "--prefix", "none", "--manifest-path"]
        .iter().map(|s| s.to_string()).collect();
    args.push(manifest.display().to_string());
    args.extend(["-p".to_string(), package.to_string()]);
    if let Some(h) = host() { args.extend(["--target".to_string(), h]); }
    if !features.is_empty() { args.extend(["--features".to_string(), features.join(",")]); }
    Ok(String::from_utf8_lossy(&cargo_query(&args)?).into_owned())
}

/// The `section-*` features of `package` in a metadata document (sorted).
pub fn section_features(doc: &Value, package: &str) -> Vec<String> {
    let mut out: Vec<String> = doc.get("packages").and_then(Value::as_array).into_iter().flatten()
        .filter(|p| p.get("name").and_then(Value::as_str) == Some(package))
        .filter_map(|p| p.get("features").and_then(Value::as_object))
        .flat_map(|f| f.keys().filter(|k| k.starts_with("section-")).cloned().collect::<Vec<_>>())
        .collect();
    out.sort();
    out.dedup();
    out
}

fn only_dev(dep: &Value) -> bool {
    match dep.get("dep_kinds").and_then(Value::as_array) {
        Some(kinds) if !kinds.is_empty() => kinds.iter().all(|k| k.get("kind").and_then(Value::as_str) == Some("dev")),
        _ => false,
    }
}

impl Graph {
    pub fn from_metadata(doc: Value) -> Result<Graph, String> {
        let packages = doc.get("packages").and_then(Value::as_array).ok_or("Missing packages array")?;
        let nodes = doc.pointer("/resolve/nodes").and_then(Value::as_array)
            .ok_or("Missing resolve.nodes (run cargo metadata without --no-deps)")?;
        let members: BTreeSet<String> = doc.get("workspace_members").and_then(Value::as_array)
            .ok_or("Missing workspace_members")?
            .iter().filter_map(|v| v.as_str().map(String::from)).collect();
        let mut names = BTreeMap::new();
        let mut manifest_dirs = BTreeMap::new();
        let mut index = BTreeMap::new();
        let mut versions = BTreeMap::new();
        let mut libs = BTreeSet::new();
        for pkg in packages {
            let id = pkg.get("id").and_then(Value::as_str).ok_or("Package missing id")?.to_string();
            let name = pkg.get("name").and_then(Value::as_str).ok_or("Package missing name")?.to_string();
            let version = pkg.get("version").and_then(Value::as_str).unwrap_or("").to_string();
            index.insert((name.clone(), version.clone()), id.clone());
            versions.insert(id.clone(), version);
            let has_lib = pkg.get("targets").and_then(Value::as_array).into_iter().flatten()
                .flat_map(|t| t.get("kind").and_then(Value::as_array).into_iter().flatten())
                .filter_map(Value::as_str).any(|k| matches!(k, "lib" | "rlib" | "dylib" | "cdylib" | "staticlib" | "proc-macro"));
            if has_lib { libs.insert(id.clone()); }
            names.insert(id.clone(), name);
            if members.contains(&id) {
                if let Some(dir) = pkg.get("manifest_path").and_then(Value::as_str).and_then(|m| Path::new(m).parent()) {
                    manifest_dirs.insert(id.clone(), dir.to_path_buf());
                }
            }
        }
        let mut deps: BTreeMap<String, BTreeSet<String>> = names.keys().map(|id| (id.clone(), BTreeSet::new())).collect();
        let mut reverse = deps.clone();
        for node in nodes {
            let id = node.get("id").and_then(Value::as_str).ok_or("Resolve node missing id")?;
            for dep in node.get("deps").and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[]) {
                if only_dev(dep) { continue; }
                let Some(pkg) = dep.get("pkg").and_then(Value::as_str) else { continue };
                if !names.contains_key(pkg) || !names.contains_key(id) { continue; }
                deps.entry(id.to_string()).or_default().insert(pkg.to_string());
                reverse.entry(pkg.to_string()).or_default().insert(id.to_string());
            }
        }
        let workspace_root = PathBuf::from(doc.get("workspace_root").and_then(Value::as_str).unwrap_or("."));
        Ok(Graph { names, manifest_dirs, members, deps, reverse, workspace_root, versions, libs, index })
    }

    pub fn id_of(&self, name: &str, version: &str) -> Option<&String> {
        self.index.get(&(name.to_string(), version.trim_start_matches('v').to_string()))
    }

    /// Every package reachable from `start` over `edges`, `start` included.
    pub fn closure(&self, start: &BTreeSet<String>, edges: &BTreeMap<String, BTreeSet<String>>) -> BTreeSet<String> {
        let mut seen: BTreeSet<String> = start.clone();
        let mut queue: VecDeque<String> = start.iter().cloned().collect();
        while let Some(id) = queue.pop_front() {
            for next in edges.get(&id).into_iter().flatten() {
                if seen.insert(next.clone()) { queue.push_back(next.clone()); }
            }
        }
        seen
    }

    fn label(&self, id: &str) -> String {
        self.names.get(id).cloned().unwrap_or_else(|| id.to_string())
    }
}

/// The ids of the crates in `cargo tree --prefix none` output (`name vX.Y.Z (path) (*)` per line).
pub fn tree_set(g: &Graph, tree: &str) -> BTreeSet<String> {
    tree.lines().filter_map(|line| {
        let mut parts = line.split_whitespace();
        let (name, version) = (parts.next()?, parts.next()?);
        version.starts_with('v').then(|| g.id_of(name, version).cloned()).flatten()
    }).collect()
}

/// A build: its name (a section, `(none)` or the chosen set) and the crates it compiles.
pub struct Build {
    pub name: String,
    pub crates: BTreeSet<String>,
}

pub fn engine_map(g: &Graph, plain: &Build, sections: &[Build], top: usize) -> Value {
    let mut out = Map::new();
    for s in sections {
        let workspace_added: Vec<String> = s.crates.difference(&plain.crates)
            .filter(|i| g.members.contains(*i)).map(|i| g.label(i)).collect();
        out.insert(s.name.clone(), json!({
            "crates": s.crates.len(),
            "added_to_plain": s.crates.difference(&plain.crates).count(),
            "workspace_added": workspace_added,
        }));
    }
    let mut hubs: Vec<(usize, String)> = g.members.iter().filter(|m| sections.iter().any(|s| s.crates.contains(*m)) || plain.crates.contains(*m))
        .map(|m| {
            let start: BTreeSet<String> = [m.clone()].into();
            let n = g.closure(&start, &g.reverse).iter().filter(|d| *d != m && g.members.contains(*d)).count();
            (n, m.clone())
        }).collect();
    hubs.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| g.label(&a.1).cmp(&g.label(&b.1))));
    let hub_rows: Vec<Value> = hubs.iter().take(top).map(|(n, m)| {
        let held: Vec<String> = if plain.crates.contains(m) { vec!["(every build)".into()] }
            else { sections.iter().filter(|s| s.crates.contains(m)).map(|s| s.name.clone()).collect() };
        json!({"crate": g.label(m), "workspace_dependents": n, "sections": held})
    }).collect();
    // One crate in several versions compiles and links several times (a dependency-policy lesson).
    let mut by_name = BTreeMap::<String, BTreeSet<String>>::new();
    for id in &plain.crates {
        by_name.entry(g.label(id)).or_default().insert(g.versions.get(id).cloned().unwrap_or_default());
    }
    let duplicates: Vec<Value> = by_name.into_iter().filter(|(_, v)| v.len() > 1)
        .map(|(name, v)| {
            // Who asks for each version (direct dependents inside this build): where a version bump would go.
            let pulled_by: Map<String, Value> = plain.crates.iter()
                .filter(|id| g.label(id) == name)
                .map(|id| {
                    let users: Vec<String> = g.reverse.get(id).into_iter().flatten()
                        .filter(|u| plain.crates.contains(*u))
                        .map(|u| format!("{} {}", g.label(u), g.versions.get(u).map_or("", String::as_str)))
                        .collect();
                    (g.versions.get(id).cloned().unwrap_or_default(), json!(users))
                }).collect();
            // What to do (a dependency-policy lesson): versions asked for by our own crates can be aligned here;
            // versions only outside crates ask for wait for those crates' updates.
            let ours: Vec<String> = plain.crates.iter()
                .filter(|id| g.label(id) == name)
                .filter(|id| g.reverse.get(*id).into_iter().flatten().any(|u| plain.crates.contains(u) && g.members.contains(u)))
                .map(|id| g.versions.get(id).cloned().unwrap_or_default()).collect();
            let action = if ours.len() > 1 {
                format!("align: the workspace itself asks for {} — one version range in [workspace.dependencies]", ours.join(" and "))
            } else if ours.len() == 1 {
                format!("the workspace asks only for {}; the others come from outside crates (their update, or a `cargo update -p`)", ours[0])
            } else {
                "outside crates only: wait for their updates (or `cargo update -p` within their ranges)".to_string()
            };
            json!({"crate": name, "versions": v.into_iter().collect::<Vec<_>>(), "pulled_by": pulled_by, "action": action})
        }).collect();
    json!({
        "schema_version": 12, "kind": "engine_map",
        "workspace_members": g.members.len(), "packages": g.names.len(),
        "plain_build": plain.crates.len(), "sections": out, "hub_crates": hub_rows,
        "duplicate_versions": duplicates,
        "warning": "Section crate sets are Cargo's own (cargo tree -p); dependents are upper bounds.",
    })
}

/// The workspace member that owns `file` (the deepest member folder holding it), if any.
fn owner(g: &Graph, file: &Path) -> Option<String> {
    let file = if file.is_absolute() { file.to_path_buf() } else { g.workspace_root.join(file) };
    g.manifest_dirs.iter().filter(|(_, dir)| file.starts_with(dir))
        .max_by_key(|(_, dir)| dir.components().count()).map(|(id, _)| id.clone())
}

pub fn predict(g: &Graph, chosen: &Build, sections: &[Build], changed: &[PathBuf]) -> Value {
    let mut changed_crates = BTreeSet::new();
    let mut outside = 0usize;
    let mut whole = false;
    for file in changed {
        let name = file.file_name().and_then(|n| n.to_str()).unwrap_or("");
        match owner(g, file) {
            Some(id) => { changed_crates.insert(id); }
            None => {
                outside += 1;
                if matches!(name, "Cargo.lock" | "Cargo.toml" | "rust-toolchain.toml" | "rust-toolchain" | "config.toml") {
                    whole = true;
                }
            }
        }
    }
    let affected = g.closure(&changed_crates, &g.reverse);
    let mut per_section = Map::new();
    for s in sections {
        per_section.insert(s.name.clone(), json!({"rebuilds": s.crates.intersection(&affected).count(), "crates": s.crates.len()}));
    }
    let touched: Vec<String> = sections.iter()
        .filter(|s| s.crates.iter().any(|c| changed_crates.contains(c))).map(|s| s.name.clone()).collect();
    // The tests that cover what changed: the changed crates' own unit tests. `--lib` needs a library, so a
    // binary-only package (its tests need its features) is left out of the command.
    let libs: Vec<String> = changed_crates.iter().filter(|c| g.libs.contains(*c)).map(|c| g.label(c)).collect();
    let verify = if libs.is_empty() { String::new() } else {
        format!("cargo test --lib --no-fail-fast {}", libs.iter().map(|l| format!("-p {l}")).collect::<Vec<_>>().join(" "))
    };
    json!({
        "schema_version": 12, "kind": "rebuild_prediction",
        "verify_command": verify,
        "changed_files": changed.len(),
        "changed_crates": changed_crates.iter().map(|c| g.label(c)).collect::<Vec<_>>(),
        "changed_crates_outside_build": changed_crates.iter().filter(|c| !chosen.crates.contains(*c)).map(|c| g.label(c)).collect::<Vec<_>>(),
        "files_outside_crates": outside,
        "whole_workspace_may_rebuild": whole,
        "may_rebuild_total": affected.len(),
        "chosen_build": chosen.name,
        "chosen_build_crates": chosen.crates.len(),
        "chosen_build_rebuilds": chosen.crates.intersection(&affected).count(),
        "sections": per_section,
        "sections_holding_changed_crates": touched,
        "warning": "Upper bound: Cargo may rebuild fewer (unchanged fingerprints) or more (a lockfile, profile, toolchain or flag change).",
    })
}

/// One crate's seconds per report (its units summed), then the median over the reports that built it, as
/// synthetic units for `rebuild_estimate`. One report alone was a bad guide on 2026-12-02: a build that ran beside
/// a leads campaign took 15.3 min and the next prediction said 13.5 min for a 3.8-minute build; and a report only
/// times the crates its own build compiled.
/// How many of a crate's newest timings its median takes. The reports are read newest first, so a crate rebuilt
/// rarely is still timed from the last builds that compiled it: with only the last 5 reports, the 45 crates a
/// profile edit recompiled (2026-12-02) had no time at all and `predict` said 1.6 min for a 33.7-minute build.
pub const TIMINGS_PER_CRATE: usize = 3; // backtest, 23 engine builds: 3 → 20%, 5 → 24%, 8 → 30%

/// Each crate's slowest timing in `reports`: what `predict --cold` uses. The engine's release profile is
/// incremental, so its history is mostly warm rebuilds; a [profile] edit gives every dependent a new build key and
/// they compile cold (2026-12-02: public-data-analytics-runtime 845 s against 296 s warm, the build 33.7 min against
/// 12.7 estimated). Once a cold build is on record, its times are the slowest ones.
pub fn slowest_units(reports: &[Vec<Value>]) -> Vec<Value> {
    let mut slowest: BTreeMap<String, (f64, f64)> = BTreeMap::new();
    for units in reports {
        for (name, (full, meta)) in crate_times(units) {
            let entry = slowest.entry(name).or_insert((0.0, 0.0));
            if full > entry.0 { *entry = (full, meta); }
        }
    }
    slowest.into_iter().map(|(name, (full, meta))| {
        json!({"name": name, "mode": "todo", "target": "", "duration": full, "rmeta_time": meta})
    }).collect()
}

/// Each crate's median over its own newest `per_crate` timings in `reports` (oldest first).
pub fn median_units_per_crate(reports: &[Vec<Value>], per_crate: usize) -> Vec<Value> {
    let mut per_crate_times: BTreeMap<String, (Vec<f64>, Vec<f64>)> = BTreeMap::new();
    for units in reports.iter().rev() {
        for (name, (full, meta)) in crate_times(units) {
            let entry = per_crate_times.entry(name).or_default();
            if entry.0.len() < per_crate {
                entry.0.push(full);
                entry.1.push(meta);
            }
        }
    }
    let per_crate = per_crate_times;
    let median = |mut all: Vec<f64>| {
        all.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let n = all.len();
        if n % 2 == 1 { all[n / 2] } else { (all[n / 2 - 1] + all[n / 2]) / 2.0 }
    };
    // one lib-shaped row per crate, so crate_times reads a median report as it reads a real one
    per_crate.into_iter().map(|(name, (full, meta))| {
        json!({"name": name, "mode": "todo", "target": "", "duration": median(full), "rmeta_time": median(meta)})
    }).collect()
}

/// Each crate's seconds in one timings report: (all its units, what its dependents wait for). Cargo pipelines
/// (src/compiler/job_queue: a library's dependents start once its metadata, the `.rmeta`, is written), so a
/// dependent waits for the crate's build script and its library's `rmeta_time`, not for its codegen or its
/// binaries. A crate with no timed library unit counts whole.
pub fn crate_times(units: &[Value]) -> BTreeMap<String, (f64, f64)> {
    let mut out: BTreeMap<String, (f64, f64, bool)> = BTreeMap::new();
    for unit in units {
        let (Some(name), Some(d)) = (unit["name"].as_str(), unit["duration"].as_f64()) else { continue };
        let entry = out.entry(name.to_string()).or_default();
        entry.0 += d;
        let target = unit["target"].as_str().unwrap_or("").trim();
        let mode = unit["mode"].as_str().unwrap_or("");
        if mode == "run-custom-build" || target.contains("build script") {
            entry.1 += d;
        } else if target.is_empty() || target.starts_with("lib") || target.starts_with("proc-macro") {
            entry.1 += unit["rmeta_time"].as_f64().filter(|m| *m > 0.0 && *m <= d).unwrap_or(d);
            entry.2 = true;
        }
    }
    out.into_iter().map(|(name, (full, meta, lib))| (name, (full, if lib { meta } else { full }))).collect()
}

/// How long the predicted rebuild should take, from an earlier build's own `cargo build --timings` report: each
/// crate's measured seconds (all its units: build script, lib, bin) placed as Cargo schedules them, and in total
/// (one job). Cargo pipelines: a library starts once its library dependencies' metadata is written (crate_times),
/// while a crate without a library (a binary, which links) waits for every crate it depends on to finish. The
/// critical path is the chain that ends last; each step's seconds are what it adds to that chain, so the steps sum
/// to the path. `unpipelined_seconds` keeps the old figure (whole crates summed along the longest chain): it ran
/// +48% over on the engine (2026-12-02), the lead times of public-data-discovery (662 s, metadata at 367 s) and
/// its peers counted whole. Crates the report never built (new, or another section's) count as 0 and are listed.
pub fn rebuild_estimate(g: &Graph, chosen: &Build, changed: &[PathBuf], units: &[Value]) -> Value {
    let times = crate_times(units);
    let changed_ids: BTreeSet<String> = changed.iter().filter_map(|f| owner(g, f)).collect();
    let set: BTreeSet<String> =
        g.closure(&changed_ids, &g.reverse).intersection(&chosen.crates).cloned().collect();
    // Workspace crates no report timed (never rebuilt in the window, or new): estimated from their size at the
    // median seconds per line of the timed crates in this rebuild, so a profile edit's 45-crate cascade no longer
    // reads as 1.6 min (2026-12-02). Crates outside the workspace stay unmeasured.
    let sized = size_estimates(g, &set, &times);
    let full = |id: &String| times.get(&g.label(id)).map(|t| t.0).or_else(|| sized.get(id).map(|t| t.0));
    let meta = |id: &String| times.get(&g.label(id)).map(|t| t.1).or_else(|| sized.get(id).map(|t| t.1));
    // (start, finish, the crate whose readiness set the start)
    fn place(id: &String, g: &Graph, set: &BTreeSet<String>, full: &dyn Fn(&String) -> Option<f64>,
             meta: &dyn Fn(&String) -> Option<f64>, memo: &mut BTreeMap<String, (f64, f64, Option<String>)>)
             -> (f64, f64, Option<String>) {
        if let Some(hit) = memo.get(id) { return hit.clone(); }
        let lib = g.libs.contains(id);
        let deps: Vec<String> = if lib {
            g.deps.get(id).into_iter().flatten().filter(|d| set.contains(*d)).cloned().collect()
        } else {
            // a binary links every library under it: the whole rebuilding closure must be finished
            g.closure(&BTreeSet::from([id.clone()]), &g.deps).into_iter().filter(|d| d != id && set.contains(d)).collect()
        };
        let mut start = (0.0, None);
        for d in &deps {
            let (d_start, d_finish, _) = place(d, g, set, full, meta, memo);
            let ready = if lib && g.libs.contains(d) { d_start + meta(d).unwrap_or(0.0) } else { d_finish };
            if start.1.is_none() || ready > start.0 { start = (ready, Some(d.clone())); }
        }
        let out = (start.0, start.0 + full(id).unwrap_or(0.0), start.1);
        memo.insert(id.clone(), out.clone());
        out
    }
    let mut memo = BTreeMap::new();
    let mut end: Option<(f64, String)> = None;
    for id in &set {
        let (_, finish, _) = place(id, g, &set, &full, &meta, &mut memo);
        if end.as_ref().map_or(true, |e| finish >= e.0) { end = Some((finish, id.clone())); }
    }
    let mut chain: Vec<String> = Vec::new();
    let mut at = end.as_ref().map(|e| e.1.clone());
    while let Some(id) = at {
        at = memo.get(&id).and_then(|p| p.2.clone());
        chain.push(id);
    }
    chain.reverse();
    let steps: Vec<Value> = chain.iter().enumerate().map(|(i, id)| {
        let measured = full(id).is_some();
        let adds = match chain.get(i + 1) {
            Some(next) => memo[next].0 - memo[id].0,
            None => memo[id].1 - memo[id].0,
        };
        json!({"crate": g.label(id), "seconds": measured.then(|| (adds * 10.0).round() / 10.0)})
    }).collect();
    // the old measure, kept beside it: whole crates summed along the longest chain of dependents
    fn whole(id: &String, g: &Graph, set: &BTreeSet<String>, full: &dyn Fn(&String) -> Option<f64>,
             memo: &mut BTreeMap<String, f64>) -> f64 {
        if let Some(hit) = memo.get(id) { return *hit; }
        let best = g.reverse.get(id).into_iter().flatten().filter(|d| set.contains(*d))
            .map(|d| whole(d, g, set, full, memo)).fold(0.0, f64::max);
        let out = full(id).unwrap_or(0.0) + best;
        memo.insert(id.clone(), out);
        out
    }
    let mut whole_memo = BTreeMap::new();
    let unpipelined = set.iter().map(|id| whole(id, g, &set, &full, &mut whole_memo)).fold(0.0, f64::max);
    let unmeasured: Vec<String> = set.iter().filter(|id| full(id).is_none()).map(|id| g.label(id)).collect();
    let estimated: Vec<String> = set.iter().filter(|id| sized.contains_key(*id)).map(|id| g.label(id)).collect();
    json!({
        "critical_path_seconds": ((end.map_or(0.0, |e| e.0)) * 10.0).round() / 10.0,
        "critical_path": chain.iter().map(|id| g.label(id)).collect::<Vec<_>>(),
        // what each link adds to the chain, so a live build can count down what is left of it (build_bar.py)
        "critical_path_steps": steps,
        "unpipelined_seconds": (unpipelined * 10.0).round() / 10.0,
        "serial_seconds": (set.iter().filter_map(full).sum::<f64>() * 10.0).round() / 10.0,
        "crates": set.len(),
        "unmeasured": unmeasured,
        "estimated_from_size": estimated,
    })
}

/// Lines in a crate's `src/` Rust files (tests, benches and examples are not what a dependent waits for).
fn source_lines(dir: &Path) -> u64 {
    let mut lines = 0u64;
    let mut stack = vec![dir.join("src")];
    while let Some(folder) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&folder) else { continue };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().is_some_and(|e| e == "rs") {
                if let Ok(text) = std::fs::read(&path) {
                    lines += text.iter().filter(|b| **b == b'\n').count() as u64;
                }
            }
        }
    }
    lines
}

/// (full, metadata) seconds for the rebuild's untimed workspace crates, from their source size at the median
/// seconds per line (and the median metadata share) of the rebuild's timed workspace crates.
fn size_estimates(g: &Graph, set: &BTreeSet<String>, times: &BTreeMap<String, (f64, f64)>)
    -> BTreeMap<String, (f64, f64)> {
    let untimed: Vec<&String> = set.iter()
        .filter(|id| !times.contains_key(&g.label(id)) && g.manifest_dirs.contains_key(*id))
        .collect();
    if untimed.is_empty() { return BTreeMap::new(); }
    let mut rates = Vec::new();
    let mut shares = Vec::new();
    for id in set.iter().filter(|id| g.manifest_dirs.contains_key(*id)) {
        let Some((full, meta)) = times.get(&g.label(id)) else { continue };
        let lines = source_lines(&g.manifest_dirs[id]);
        if lines >= 200 && *full > 0.0 {
            rates.push(full / lines as f64);
            shares.push(meta / full);
        }
    }
    let median = |mut v: Vec<f64>| -> Option<f64> {
        if v.is_empty() { return None; }
        v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        Some(v[v.len() / 2])
    };
    let (Some(rate), Some(share)) = (median(rates), median(shares)) else { return BTreeMap::new() };
    untimed.into_iter().map(|id| {
        let full = source_lines(&g.manifest_dirs[id]) as f64 * rate;
        (id.clone(), (full, full * share))
    }).collect()
}

/// What a finished build compiled, from its plain Cargo output (the log `api-p builds run` keeps), with hints
/// on what to do about it (docs/ECOSYSTEM_LESSONS.md).
pub fn why(log: &str, graph: Option<&Graph>) -> Value {
    let mut v = why_counts(log, graph);
    let hints = hints(&v);
    if let Some(obj) = v.as_object_mut() { obj.insert("hints".into(), json!(hints)); }
    v
}

fn hints(v: &Value) -> Vec<String> {
    let mut out = Vec::new();
    if v["fresh_target_or_toolchain"].as_bool() == Some(true) {
        out.push("Mostly external crates compiled: a fresh target folder or a toolchain/flag change (Cargo's reasons \
                  FreshBuild, RustcChanged, RustflagsChanged). Keep the target between builds, or give the compile \
                  cache a large second level so a fresh target fills from it.".to_string());
    }
    if v["text_file_busy"].as_u64().unwrap_or(0) > 0 {
        out.push("\"Text file busy\": a build script ran while its file was still open for writing (seen on USB \
                  targets). Retry the build; if it keeps happening, keep the target on a local disk.".to_string());
    }
    if let Some(top) = v["started_at"].as_array().and_then(|a| a.first()) {
        if top["pulled_in"].as_u64().unwrap_or(0) >= 20 {
            out.push(format!("{} pulled {} other crates into this rebuild: a hub crate. Splitting its stable API from \
                              its implementation would rebuild less (see `engine-map` hub crates).",
                top["crate"].as_str().unwrap_or("?"), top["pulled_in"]));
        }
    }
    if v["finished"].as_bool() == Some(true) && v["seconds"].as_f64().unwrap_or(0.0) > 120.0
        && v["compiled"].as_u64().unwrap_or(0) <= 5 {
        out.push("Few crates compiled but the build took minutes: the final link dominates. A faster linker for \
                  this target shortens every build.".to_string());
    }
    out
}

fn why_counts(log: &str, graph: Option<&Graph>) -> Value {
    let mut compiled: Vec<(String, String)> = Vec::new();
    let mut busy = 0usize;
    let mut busy_crates = BTreeSet::new();
    let mut finished_seconds: Option<f64> = None;
    let mut failed = false;
    let mut last_build_script: Option<String> = None;
    for line in log.lines() {
        let t = line.trim_start();
        if let Some(rest) = t.strip_prefix("Compiling ") {
            let mut parts = rest.split_whitespace();
            if let (Some(name), Some(ver)) = (parts.next(), parts.next()) {
                compiled.push((name.to_string(), ver.trim_start_matches('v').to_string()));
            }
        } else if t.starts_with("error: failed to run custom build command for `") {
            last_build_script = t.split('`').nth(1).map(|s| s.split_whitespace().next().unwrap_or(s).to_string());
            failed = true;
        } else if t.contains("Text file busy (os error 26)") {
            busy += 1;
            if let Some(c) = last_build_script.clone() { busy_crates.insert(c); }
        } else if t.starts_with("Finished ") {
            finished_seconds = t.rsplit(" in ").next().and_then(parse_duration);
        } else if t.starts_with("error: could not compile") || t.starts_with("error: build failed") {
            failed = true;
        }
    }
    let mut out = json!({
        "schema_version": 12, "kind": "build_why",
        "compiled": compiled.len(), "finished": finished_seconds.is_some() && !failed,
        "seconds": finished_seconds, "text_file_busy": busy,
        "text_file_busy_crates": busy_crates.into_iter().collect::<Vec<_>>(),
    });
    let Some(g) = graph else { return out };
    let rebuilt: BTreeSet<String> = compiled.iter().filter_map(|(n, v)| g.id_of(n, v).cloned()).collect();
    let workspace: BTreeSet<String> = rebuilt.iter().filter(|id| g.members.contains(*id)).cloned().collect();
    // Where the rebuild started: rebuilt workspace crates none of whose dependencies were rebuilt,
    // ranked by how many rebuilt crates depend on them.
    let mut roots: Vec<(usize, String)> = workspace.iter()
        .filter(|id| g.deps.get(*id).map_or(true, |d| d.iter().all(|x| !rebuilt.contains(x))))
        .map(|id| {
            let start: BTreeSet<String> = [id.clone()].into();
            let pulled = g.closure(&start, &g.reverse).iter().filter(|d| rebuilt.contains(*d)).count().saturating_sub(1);
            (pulled, id.clone())
        }).collect();
    roots.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    let external = rebuilt.len() - workspace.len();
    if let Some(obj) = out.as_object_mut() {
        obj.insert("workspace_compiled".into(), json!(workspace.len()));
        obj.insert("external_compiled".into(), json!(external));
        obj.insert("fresh_target_or_toolchain".into(), json!(external > 50 && external * 2 > rebuilt.len()));
        obj.insert("started_at".into(), json!(roots.iter().take(8).map(|(n, id)| json!({
            "crate": g.label(id), "pulled_in": n,
        })).collect::<Vec<_>>()));
    }
    out
}

/// Cargo's "6m 08s", "45.32s", "1h 02m 03s" → seconds.
fn parse_duration(text: &str) -> Option<f64> {
    let mut total = 0.0;
    let mut any = false;
    for part in text.split_whitespace() {
        let (num, unit) = part.split_at(part.find(|c: char| c.is_ascii_alphabetic())?);
        let value: f64 = num.parse().ok()?;
        total += match unit { "h" => value * 3600.0, "m" => value * 60.0, "s" => value, _ => return None };
        any = true;
    }
    any.then_some(total)
}

pub fn summary_line(v: &Value) -> String {
    match v["kind"].as_str() {
        Some("build_why") => {
            let roots: Vec<String> = v["started_at"].as_array().map(|a| a.iter().take(3)
                .map(|r| format!("{} (+{})", r["crate"].as_str().unwrap_or("?"), r["pulled_in"])).collect()).unwrap_or_default();
            // a log with no Compiling line and no Finished line holds no cargo build (an empty or a wrong file)
            if v["compiled"].as_u64() == Some(0) && v["seconds"].is_null() {
                return "no cargo build in this log (no Compiling or Finished line): is it a `cargo build` log?".into();
            }
            // the workspace/external split needs the crate graph (--metadata/--manifest): left out without it
            let split = match (v["workspace_compiled"].as_u64(), v["external_compiled"].as_u64()) {
                (Some(w), Some(e)) => format!(" ({w} workspace, {e} external)"),
                _ => String::new(),
            };
            format!("compiled {} crates{split}{}{}{}",
                v["compiled"],
                if v["fresh_target_or_toolchain"].as_bool() == Some(true) { " · fresh target or toolchain" } else { "" },
                if roots.is_empty() { String::new() } else { format!(" · started at {}", roots.join(", ")) },
                if v["text_file_busy"].as_u64().unwrap_or(0) > 0 { format!(" · {} text-file-busy race(s)", v["text_file_busy"]) } else { String::new() })
        }
        Some("rebuild_prediction") => format!("{} changed crate(s) → up to {} may rebuild; {} of the {} crates in the {} build",
            v["changed_crates"].as_array().map_or(0, Vec::len), v["may_rebuild_total"],
            v["chosen_build_rebuilds"], v["chosen_build_crates"], v["chosen_build"].as_str().unwrap_or("chosen"))
            + &v.get("estimate").map(|e| format!(
                "\n  estimate from the last timings: ~{} on the critical path ({}), {} if built one at a time{}",
                minutes(e["critical_path_seconds"].as_f64().unwrap_or(0.0)),
                e["critical_path"].as_array().map(|p| p.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(" → ")).unwrap_or_default(),
                minutes(e["serial_seconds"].as_f64().unwrap_or(0.0)),
                match e["unmeasured"].as_array().map_or(0, Vec::len) { 0 => String::new(), n => format!("; {n} crate(s) not in that report") },
            )).unwrap_or_default(),
        _ => v.to_string(),
    }
}

fn minutes(seconds: f64) -> String {
    if seconds >= 90.0 { format!("{:.1} min", seconds / 60.0) } else { format!("{seconds:.0} s") }
}

#[cfg(test)]
mod tests {
    use super::*;

    // bin -> core; a -> core; b -> util -> ext (build dep); testkit is a dev dependency only.
    fn graph() -> Graph {
        Graph::from_metadata(json!({
            "workspace_root": "/ws",
            "workspace_members": ["bin#1", "core#1", "a#1", "b#1", "util#1"],
            "packages": [
                {"id": "bin#1", "name": "bin", "version": "1.0.0", "manifest_path": "/ws/bin/Cargo.toml"},
                {"id": "core#1", "name": "core", "version": "1.0.0", "manifest_path": "/ws/crates/core/Cargo.toml"},
                {"id": "a#1", "name": "a", "version": "1.0.0", "manifest_path": "/ws/crates/a/Cargo.toml"},
                {"id": "b#1", "name": "b", "version": "1.0.0", "manifest_path": "/ws/crates/b/Cargo.toml"},
                {"id": "util#1", "name": "util", "version": "1.0.0", "manifest_path": "/ws/crates/util/Cargo.toml",
                 "targets": [{"kind": ["lib"]}]},
                {"id": "ext#1", "name": "ext", "version": "0.3.0", "manifest_path": "/reg/ext/Cargo.toml"},
                {"id": "testkit#1", "name": "testkit", "version": "0.1.0", "manifest_path": "/reg/testkit/Cargo.toml"}
            ],
            "resolve": {"nodes": [
                {"id": "bin#1", "deps": [
                    {"pkg": "core#1", "dep_kinds": [{"kind": null}]},
                    {"pkg": "a#1", "dep_kinds": [{"kind": null}]},
                    {"pkg": "b#1", "dep_kinds": [{"kind": null}]},
                    {"pkg": "testkit#1", "dep_kinds": [{"kind": "dev"}]}]},
                {"id": "a#1", "deps": [{"pkg": "core#1", "dep_kinds": [{"kind": null}]}]},
                {"id": "b#1", "deps": [{"pkg": "util#1", "dep_kinds": [{"kind": null}]}]},
                {"id": "util#1", "deps": [{"pkg": "ext#1", "dep_kinds": [{"kind": "build"}]}]},
                {"id": "core#1", "deps": []}, {"id": "ext#1", "deps": []}, {"id": "testkit#1", "deps": []}
            ]}
        })).unwrap()
    }
    fn build(g: &Graph, name: &str, tree: &str) -> Build { Build { name: name.into(), crates: tree_set(g, tree) } }
    const PLAIN: &str = "bin v1.0.0 (/ws/bin)\ncore v1.0.0 (/ws/crates/core)\n";
    const SEC_A: &str = "bin v1.0.0 (/ws/bin)\ncore v1.0.0 (/ws/crates/core)\na v1.0.0 (/ws/crates/a)\ncore v1.0.0 (/ws/crates/core) (*)\n";
    const SEC_B: &str = "bin v1.0.0 (/ws/bin)\ncore v1.0.0\nb v1.0.0\nutil v1.0.0\next v0.3.0\n[build-dependencies]\n";

    #[test]
    fn tree_lines_map_to_ids_and_skip_noise() {
        let g = graph();
        let set = tree_set(&g, SEC_B);
        assert_eq!(set.len(), 5);
        assert!(set.contains("ext#1") && !set.contains("testkit#1"));
        assert!(tree_set(&g, "unknown v9.9.9\n\n(*)\n").is_empty());
    }

    #[test]
    fn dev_dependencies_are_not_graph_edges() {
        let g = graph();
        assert!(!g.deps["bin#1"].contains("testkit#1"));
    }

    #[test]
    fn map_shows_sections_and_ranks_hub_crates() {
        let g = graph();
        let plain = build(&g, "(none)", PLAIN);
        let v = engine_map(&g, &plain, &[build(&g, "a", SEC_A), build(&g, "b", SEC_B)], 10);
        assert_eq!(v["sections"]["b"]["crates"], 5);
        assert_eq!(v["sections"]["b"]["workspace_added"], json!(["b", "util"]));
        assert_eq!(v["hub_crates"][0]["crate"], "core");
        assert_eq!(v["hub_crates"][0]["sections"][0], "(every build)");
    }

    #[test]
    fn why_says_so_when_the_log_holds_no_build_and_leaves_out_counts_it_lacks() {
        assert!(summary_line(&why("", None)).starts_with("no cargo build in this log"));
        let line = summary_line(&why("   Compiling serde v1.0.0\n    Finished `release` profile in 12.5s\n", None));
        assert!(line.starts_with("compiled 1 crates"), "{line}");
        assert!(!line.contains("null"), "no graph: no workspace/external split ({line})");
    }

    #[test]
    fn median_units_take_each_crates_median_over_the_reports_that_built_it() {
        let report = |pairs: &[(&str, f64)]| pairs.iter().map(|(n, d)| json!({"name": n, "duration": d})).collect::<Vec<_>>();
        // a contended build (300 s), two normal ones (60, 70); "lib" units of one crate are summed first
        let reports = vec![
            report(&[("hydra", 250.0), ("hydra", 50.0), ("core", 10.0)]),
            report(&[("hydra", 60.0)]),
            report(&[("hydra", 70.0), ("core", 12.0)]),
        ];
        let units = median_units_per_crate(&reports, usize::MAX);
        let get = |name: &str| units.iter().find(|u| u["name"] == name).unwrap()["duration"].as_f64().unwrap();
        assert_eq!(get("hydra"), 70.0);
        assert_eq!(get("core"), 11.0, "only the reports that built it");
        // a crate rebuilt rarely keeps its last timings however many reports came since
        let mut many: Vec<Vec<Value>> = vec![report(&[("rare", 300.0)])];
        many.extend((0..8).map(|_| report(&[("hydra", 60.0)])));
        let per = median_units_per_crate(&many, TIMINGS_PER_CRATE);
        let find = |name: &str| per.iter().find(|u| u["name"] == name).unwrap()["duration"].as_f64().unwrap();
        assert_eq!(find("rare"), 300.0);
        assert_eq!(find("hydra"), 60.0);
        let cold = slowest_units(&many);
        let slow = |name: &str| cold.iter().find(|u| u["name"] == name).unwrap()["duration"].as_f64().unwrap();
        assert_eq!((slow("rare"), slow("hydra")), (300.0, 60.0));
    }

    #[test]
    fn a_library_waits_for_metadata_and_a_binary_for_everything() {
        // lib1 <- lib2 <- app (a binary), plus app -> lib1: Cargo starts lib2 at lib1's rmeta (40 s), app links
        // once both are finished (lib1 at 100 s)
        let g = Graph::from_metadata(json!({
            "workspace_root": "/ws",
            "workspace_members": ["lib1#1", "lib2#1", "app#1"],
            "packages": [
                {"id": "lib1#1", "name": "lib1", "version": "1.0.0", "manifest_path": "/ws/lib1/Cargo.toml",
                 "targets": [{"kind": ["lib"]}]},
                {"id": "lib2#1", "name": "lib2", "version": "1.0.0", "manifest_path": "/ws/lib2/Cargo.toml",
                 "targets": [{"kind": ["lib"]}]},
                {"id": "app#1", "name": "app", "version": "1.0.0", "manifest_path": "/ws/app/Cargo.toml",
                 "targets": [{"kind": ["bin"]}]}
            ],
            "resolve": {"nodes": [
                {"id": "lib1#1", "deps": []},
                {"id": "lib2#1", "deps": [{"pkg": "lib1#1", "dep_kinds": [{"kind": null}]}]},
                {"id": "app#1", "deps": [{"pkg": "lib2#1", "dep_kinds": [{"kind": null}]},
                                         {"pkg": "lib1#1", "dep_kinds": [{"kind": null}]}]}
            ]}
        })).unwrap();
        let units = vec![
            json!({"name": "lib1", "mode": "todo", "target": "", "duration": 100.0, "rmeta_time": 40.0}),
            json!({"name": "lib2", "mode": "todo", "target": "", "duration": 50.0, "rmeta_time": 20.0}),
            json!({"name": "app", "mode": "todo", "target": " bin \"app\"", "duration": 10.0}),
        ];
        let all = Build { name: "all".into(), crates: g.members.clone() };
        let e = rebuild_estimate(&g, &all, &[PathBuf::from("lib1/src/lib.rs")], &units);
        assert_eq!(e["critical_path_seconds"], 110.0, "lib1 whole (app links it) + app");
        assert_eq!(e["critical_path"], json!(["lib1", "app"]));
        assert_eq!(e["unpipelined_seconds"], 160.0);
        let steps: f64 = e["critical_path_steps"].as_array().unwrap().iter().filter_map(|s| s["seconds"].as_f64()).sum();
        assert_eq!(steps, 110.0, "the steps sum to the path");
        // two libraries in a row: the second starts at the first's metadata
        let libs = Build { name: "libs".into(), crates: BTreeSet::from(["lib1#1".to_string(), "lib2#1".to_string()]) };
        let l = rebuild_estimate(&g, &libs, &[PathBuf::from("lib1/src/lib.rs")], &units);
        assert_eq!(l["critical_path_seconds"], 100.0, "lib2 ends at 40 + 50 = 90, lib1 at 100");
        let times = crate_times(&units);
        assert_eq!(times["lib1"], (100.0, 40.0));
        assert_eq!(times["app"], (10.0, 10.0), "no library: counted whole");
    }

    #[test]
    fn a_crate_no_report_timed_is_estimated_from_its_size() {
        let root = std::env::temp_dir().join(format!("crust-size-{}", std::process::id()));
        for (name, lines) in [("timed", 1000), ("fresh", 3000)] {
            std::fs::create_dir_all(root.join(name).join("src")).unwrap();
            std::fs::write(root.join(name).join("src/lib.rs"), "fn x() {}\n".repeat(lines)).unwrap();
        }
        let manifest = |n: &str| root.join(n).join("Cargo.toml").display().to_string();
        let g = Graph::from_metadata(json!({
            "workspace_root": root.display().to_string(),
            "workspace_members": ["timed#1", "fresh#1"],
            "packages": [
                {"id": "timed#1", "name": "timed", "version": "1.0.0", "manifest_path": manifest("timed"),
                 "targets": [{"kind": ["lib"]}]},
                {"id": "fresh#1", "name": "fresh", "version": "1.0.0", "manifest_path": manifest("fresh"),
                 "targets": [{"kind": ["lib"]}]}
            ],
            "resolve": {"nodes": [
                {"id": "timed#1", "deps": []},
                {"id": "fresh#1", "deps": [{"pkg": "timed#1", "dep_kinds": [{"kind": null}]}]}
            ]}
        })).unwrap();
        let units = vec![json!({"name": "timed", "mode": "todo", "target": "", "duration": 10.0, "rmeta_time": 4.0})];
        let all = Build { name: "all".into(), crates: g.members.clone() };
        let e = rebuild_estimate(&g, &all, &[root.join("timed/src/lib.rs")], &units);
        std::fs::remove_dir_all(&root).ok();
        assert_eq!(e["estimated_from_size"], json!(["fresh"]));
        assert_eq!(e["unmeasured"], json!([]));
        // fresh: 3,000 lines at 10 s per 1,000 = 30 s, starting at timed's metadata (4 s)
        assert_eq!(e["critical_path_seconds"], 34.0);
    }

    #[test]
    fn rebuild_estimate_sums_the_critical_path_from_timings() {
        let g = graph();
        let units = vec![
            json!({"name": "util", "mode": "run-custom-build", "duration": 4.0}),
            json!({"name": "util", "mode": "todo", "duration": 6.0}),
            json!({"name": "b", "mode": "todo", "duration": 20.0}),
            json!({"name": "core", "mode": "todo", "duration": 99.0}),
        ];
        let e = rebuild_estimate(&g, &build(&g, "b", SEC_B), &[PathBuf::from("crates/util/src/lib.rs")], &units);
        assert_eq!(e["crates"], 3); // util, b, bin
        assert_eq!(e["critical_path"], json!(["util", "b", "bin"]));
        assert_eq!(e["critical_path_seconds"], 30.0, "util's two units + b; bin was never timed");
        assert_eq!(e["serial_seconds"], 30.0);
        assert_eq!(e["unmeasured"], json!(["bin"]));
        assert_eq!(e["critical_path_steps"][0], json!({"crate": "util", "seconds": 10.0}));
        assert_eq!(e["critical_path_steps"][2], json!({"crate": "bin", "seconds": null}));
        // util is not in the section-a build: only bin rebuilds there, and the path starts at it
        let a = rebuild_estimate(&g, &build(&g, "a", SEC_A), &[PathBuf::from("crates/util/src/lib.rs")], &units);
        assert_eq!((a["crates"].as_u64(), a["critical_path"].clone()), (Some(1), json!(["bin"])));
    }

    #[test]
    fn predict_maps_files_to_crates_and_builds() {
        let g = graph();
        let chosen = build(&g, "a", SEC_A);
        let v = predict(&g, &chosen, &[build(&g, "a", SEC_A), build(&g, "b", SEC_B)],
                        &[PathBuf::from("crates/util/src/lib.rs")]);
        assert_eq!(v["changed_crates"], json!(["util"]));
        assert_eq!(v["may_rebuild_total"], 3); // util, b, bin
        assert_eq!(v["chosen_build_rebuilds"], 1); // only bin is in the section-a build
        assert_eq!(v["changed_crates_outside_build"], json!(["util"]));
        assert_eq!(v["sections"]["b"]["rebuilds"], 3);
        assert_eq!(v["sections_holding_changed_crates"], json!(["b"]));
        assert_eq!(v["verify_command"], "cargo test --lib --no-fail-fast -p util");
        let bin_only = predict(&g, &chosen, &[], &[PathBuf::from("bin/src/main.rs")]);
        assert_eq!(bin_only["verify_command"], ""); // a binary-only package has no --lib tests
    }

    #[test]
    fn a_lockfile_change_may_rebuild_everything() {
        let g = graph();
        let v = predict(&g, &build(&g, "x", PLAIN), &[], &[PathBuf::from("/ws/Cargo.lock")]);
        assert_eq!(v["whole_workspace_may_rebuild"], true);
        assert_eq!(v["files_outside_crates"], 1);
    }

    #[test]
    fn why_reads_compiles_races_and_time() {
        let log = "   Compiling util v1.0.0 (/ws/crates/util)\n   Compiling b v1.0.0\n   Compiling bin v1.0.0\n\
                   error: failed to run custom build command for `ext v0.3.0`\n  Text file busy (os error 26)\n\
                   Finished `release` profile [optimized] target(s) in 6m 08s\n";
        let v = why(log, Some(&graph()));
        assert_eq!(v["compiled"], 3);
        assert_eq!(v["workspace_compiled"], 3);
        assert_eq!(v["text_file_busy"], 1);
        assert_eq!(v["text_file_busy_crates"], json!(["ext"]));
        assert_eq!(v["started_at"][0]["crate"], "util");
        assert_eq!(v["started_at"][0]["pulled_in"], 2);
        assert_eq!(v["finished"], false); // a failed build script: not a finished build
        assert!(summary_line(&v).contains("started at util (+2)"));
        assert_eq!(why("   Compiling x v1\n", None)["compiled"], 1);
    }

    #[test]
    fn hints_follow_the_evidence() {
        let busy = why("error: failed to run custom build command for `ext v0.3.0`\n  Text file busy (os error 26)\n", None);
        assert!(busy["hints"][0].as_str().unwrap().contains("Text file busy"));
        let link = why("   Compiling bin v1.0.0\n    Finished `release` profile [optimized] target(s) in 4m 00s\n", None);
        assert!(link["hints"][0].as_str().unwrap().contains("link"));
        assert_eq!(why("   Compiling bin v1.0.0\n    Finished `release` profile in 3.2s\n", None)["hints"], json!([]));
    }

    #[test]
    fn map_lists_crates_in_several_versions() {
        let mut doc = serde_json::json!({
            "workspace_root": "/ws", "workspace_members": ["bin#1"],
            "packages": [{"id": "bin#1", "name": "bin", "version": "1.0.0", "manifest_path": "/ws/Cargo.toml"},
                         {"id": "s1", "name": "syn", "version": "1.0.109", "manifest_path": "/r/a"},
                         {"id": "s2", "name": "syn", "version": "2.0.90", "manifest_path": "/r/b"}],
            "resolve": {"nodes": []}});
        doc["resolve"]["nodes"] = json!([{"id": "bin#1", "deps": [{"pkg": "s2", "dep_kinds": [{"kind": null}]}]},
                                         {"id": "s1", "deps": []}, {"id": "s2", "deps": []}]);
        let g = Graph::from_metadata(doc).unwrap();
        let plain = build(&g, "(none)", "bin v1.0.0\nsyn v1.0.109\nsyn v2.0.90\n");
        let v = engine_map(&g, &plain, &[], 5);
        assert_eq!(v["duplicate_versions"][0]["crate"], "syn");
        assert_eq!(v["duplicate_versions"][0]["versions"], json!(["1.0.109", "2.0.90"]));
        assert_eq!(v["duplicate_versions"][0]["pulled_by"]["2.0.90"], json!(["bin 1.0.0"]));
        assert!(v["duplicate_versions"][0]["action"].as_str().unwrap().starts_with("the workspace asks only for 2.0.90"));
    }

    #[test]
    fn durations_parse() {
        assert_eq!(parse_duration("6m 08s"), Some(368.0));
        assert_eq!(parse_duration("45.32s"), Some(45.32));
        assert_eq!(parse_duration("1h 02m 03s"), Some(3723.0));
        assert_eq!(parse_duration("soon"), None);
    }
}
