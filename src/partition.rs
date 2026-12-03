//! CRust 12.5 — `partition`: what an edit to a crate recompiles (its stem), and how to cut the crate so an edit
//! recompiles only itself and the binary at the top.
//!
//! Why the stem recompiles: every crate that depends on another records that crate's exact hash (rustc's SVH,
//! in the `.rmeta` it reads). A changed crate has a new hash, so Cargo rebuilds every crate above it, and rustc
//! would refuse an old one against the new (E0460). A finished tree can't take a recompiled crate slotted in.
//!
//! What can: an *interface partition*. The crate is cut in two:
//! * `<crate>-interface`: the types and traits the rest of the workspace actually names (measured here, from
//!   every dependent's source);
//! * `<crate>` itself, the implementation, which only the binaries at the top depend on and hand to the tree
//!   (a `Box<dyn Trait>` / generic parameter, wired in `main`).
//!
//! The tree then compiles against the interface, which rarely changes; an edit to the implementation recompiles
//! that crate and relinks the binary on top. This is dependency inversion as large Rust workspaces do it
//! (rust-analyzer's `*-api`/`base-db` crates, wasmtime's `wasmtime-environ`, cargo's `cargo-util-schemas`).
//! CRust measures and plans; it never moves code.
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

struct Member {
    ident: String,
    dir: PathBuf,
    deps: Vec<String>,
    is_bin: bool,
    lines: usize,
}

pub fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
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

fn source(dir: &Path) -> String {
    let mut files = Vec::new();
    rust_files(&dir.join("src"), &mut files);
    files.iter().filter_map(|f| fs::read_to_string(f).ok()).collect::<Vec<_>>().join("\n")
}

/// The items of crate `ident` a source names: `ident::a::B` gives `a::B`, `use ident::{a, b::C}` gives `a`, `b::C`.
pub fn items_named(code: &str, ident: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let word = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let needle = format!("{ident}::");
    for (at, _) in code.match_indices(&needle) {
        if code[..at].chars().next_back().is_some_and(word) {
            continue;
        }
        let rest = &code[at + needle.len()..];
        if let Some(group) = rest.strip_prefix('{') {
            let end = group.find('}').unwrap_or(group.len());
            for part in group[..end].split(',') {
                let path: String = part.trim().chars().take_while(|c| word(*c) || *c == ':').collect();
                let path = path.trim_end_matches(':');
                if !path.is_empty() && path != "self" {
                    out.insert(path.to_string());
                }
            }
            continue;
        }
        let path: String = rest.chars().take_while(|c| word(*c) || *c == ':').collect();
        let path = path.trim_end_matches(':');
        if !path.is_empty() {
            out.insert(path.to_string());
        }
    }
    out
}

/// Every crate that depends on `name`, directly or not (the stem an edit recompiles), nearest first.
pub fn stem(name: &str, reverse: &BTreeMap<String, Vec<String>>) -> Vec<String> {
    let (mut seen, mut order, mut queue) = (BTreeSet::new(), Vec::new(), vec![name.to_string()]);
    while let Some(next) = queue.first().cloned() {
        queue.remove(0);
        for up in reverse.get(&next).into_iter().flatten() {
            if seen.insert(up.clone()) {
                order.push(up.clone());
                queue.push(up.clone());
            }
        }
    }
    order
}

fn ram_peaks() -> BTreeMap<String, u64> {
    let profile = crate::ram::load(&crate::ram::default_profile());
    profile["crates"].as_object().map(|m| m.iter()
        .filter_map(|(k, v)| v["peak_bytes"].as_u64().map(|b| (k.clone(), b))).collect()).unwrap_or_default()
}

fn gib(b: u64) -> f64 {
    (b as f64 / 1073741824.0 * 100.0).round() / 100.0
}

fn members(meta: &Value) -> BTreeMap<String, Member> {
    let names: BTreeSet<String> = meta["packages"].as_array().into_iter().flatten()
        .filter_map(|p| p["name"].as_str().map(str::to_string)).collect();
    let mut out = BTreeMap::new();
    for p in meta["packages"].as_array().into_iter().flatten() {
        let name = p["name"].as_str().unwrap_or("?").to_string();
        let dir = Path::new(p["manifest_path"].as_str().unwrap_or(".")).parent().unwrap_or(Path::new(".")).to_path_buf();
        let deps = p["dependencies"].as_array().into_iter().flatten()
            .filter(|d| d["kind"].is_null() && names.contains(d["name"].as_str().unwrap_or("")))
            .filter_map(|d| d["name"].as_str().map(str::to_string)).collect();
        let is_bin = p["targets"].as_array().into_iter().flatten()
            .any(|t| t["kind"].as_array().is_some_and(|k| k.iter().any(|x| x == "bin")));
        let lines = source(&dir).lines().filter(|l| !l.trim().is_empty()).count();
        out.insert(name.clone(), Member { ident: name.replace('-', "_"), dir, deps, is_bin, lines });
    }
    out
}

/// One crate's folder and what an edit to it recompiles above it.
pub struct EditCost {
    pub dir: PathBuf,
    pub lines: usize,
    pub stem_lines: usize,
}

/// Every member's edit cost (its stem's lines), for `rdr`.
pub fn edit_costs(meta: &Value) -> BTreeMap<String, EditCost> {
    let all = members(meta);
    let mut reverse: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (name, m) in &all {
        for d in &m.deps {
            reverse.entry(d.clone()).or_default().push(name.clone());
        }
    }
    all.iter().map(|(name, m)| {
        let stem_lines = stem(name, &reverse).iter().filter_map(|c| all.get(c)).map(|x| x.lines).sum();
        (name.clone(), EditCost { dir: m.dir.clone(), lines: m.lines, stem_lines })
    }).collect()
}

/// The cost of an edit to each crate (its stem: crates, lines, RAM), ranked, or one crate's partition plan.
pub fn analyze(meta: &Value, only: Option<&str>, top: usize) -> Result<Value, String> {
    let all = members(meta);
    let mut reverse: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (name, m) in &all {
        for d in &m.deps {
            reverse.entry(d.clone()).or_default().push(name.clone());
        }
    }
    let ram = ram_peaks();
    let cost = |name: &str| -> (Vec<String>, usize, u64) {
        let s = stem(name, &reverse);
        let lines = s.iter().filter_map(|c| all.get(c)).map(|m| m.lines).sum();
        let peak = s.iter().filter_map(|c| all.get(c)).filter_map(|m| ram.get(&m.ident)).copied().max().unwrap_or(0);
        (s, lines, peak)
    };
    if let Some(name) = only {
        let m = all.get(name).ok_or_else(|| format!("{name} is not a workspace member"))?;
        let (s, stem_lines, _) = cost(name);
        let direct: Vec<&String> = reverse.get(name).map(|v| v.iter().collect()).unwrap_or_default();
        let mut used: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for d in &direct {
            if let Some(dm) = all.get(d.as_str()) {
                for item in items_named(&source(&dm.dir), &m.ident) {
                    used.entry(item).or_default().push((*d).clone());
                }
            }
        }
        let own = source(&m.dir);
        let pub_items = own.lines().map(str::trim_start)
            .filter(|l| ["pub fn ", "pub struct ", "pub enum ", "pub trait ", "pub type ", "pub const ", "pub mod "]
                .iter().any(|k| l.starts_with(k))).count();
        let tops: Vec<&String> = s.iter().filter(|c| all.get(c.as_str()).is_some_and(|m| m.is_bin)).collect();
        let tops_lines: usize = tops.iter().filter_map(|c| all.get(c.as_str())).map(|m| m.lines).sum();
        let mut by_use: Vec<(&String, &Vec<String>)> = used.iter().collect();
        by_use.sort_by(|a, b| b.1.len().cmp(&a.1.len()).then(a.0.cmp(b.0)));
        return Ok(json!({
            "kind": "partition_plan", "crate": name, "lines": m.lines,
            "today": {"stem_crates": s.len(), "stem_lines": stem_lines,
                      "recompiled_lines_per_edit": m.lines + stem_lines},
            "interface": {"items_used_by_the_tree": used.len(), "pub_items_in_crate": pub_items,
                          "direct_dependents": direct.len(),
                          "most_used": by_use.iter().take(top).map(|(i, who)| json!({"item": i, "dependents": who.len()})).collect::<Vec<_>>()},
            "after": {"interface_crate": format!("{name}-interface"),
                      "an_edit_recompiles": format!("{name} ({} lines) and relinks {} binar{}", m.lines, tops.len(), if tops.len() == 1 { "y" } else { "ies" }),
                      "recompiled_lines_per_edit": m.lines + tops_lines,
                      "binaries_on_top": tops},
            "steps": [
                format!("1. new crate {name}-interface: move the {} items the tree names (below) there, as types and traits; keep their behaviour in {name}", used.len()),
                format!("2. {name} implements those traits and re-exports the interface (`pub use {}_interface::*`), so nothing breaks on the way", m.ident),
                format!("3. point the {} direct dependents at {name}-interface instead of {name}, one at a time (cargo check after each)", direct.len()),
                "4. the binaries on top depend on both and hand the implementation to the tree (a Box<dyn Trait> or a generic parameter, built in main)".to_string(),
                format!("5. check with `cargo crust partition --crate {name}`: the stem of {name} is then the binaries alone"),
            ],
        }));
    }
    let mut ranked: Vec<Value> = all.iter().filter(|(_, m)| !m.is_bin).map(|(name, m)| {
        let (s, lines, peak) = cost(name);
        json!({"crate": name, "lines": m.lines, "stem_crates": s.len(), "stem_lines": lines,
               "recompiled_lines_per_edit": m.lines + lines, "stem_peak_ram_gib": gib(peak)})
    }).collect();
    ranked.sort_by(|a, b| b["recompiled_lines_per_edit"].as_u64().cmp(&a["recompiled_lines_per_edit"].as_u64()));
    // big and with a big stem: where a partition saves the most per edit
    let mut gain: Vec<&Value> = ranked.iter().filter(|r| r["lines"].as_u64().unwrap_or(0) >= 20_000).collect();
    gain.sort_by(|a, b| {
        let w = |r: &Value| r["lines"].as_u64().unwrap_or(0) as u128 * r["stem_lines"].as_u64().unwrap_or(0) as u128;
        w(b).cmp(&w(a))
    });
    Ok(json!({
        "kind": "partition", "members": all.len(),
        "costliest_edits": ranked.iter().take(top).cloned().collect::<Vec<_>>(),
        "partition_first": gain.iter().take(5).map(|r| r["crate"].clone()).collect::<Vec<_>>(),
        "why": "an edit recompiles the crate and every crate above it (rustc records each dependency's hash); an interface partition leaves only the crate and the binaries on top",
    }))
}

pub fn render(v: &Value) {
    if v["kind"] == "partition_plan" {
        let (t, i, a) = (&v["today"], &v["interface"], &v["after"]);
        println!("CRust 12.5 — partition plan for {} ({} lines)", v["crate"].as_str().unwrap_or("?"), v["lines"]);
        println!("today: an edit recompiles it and {} crates above it ({} lines), {} lines in all",
            t["stem_crates"], t["stem_lines"], t["recompiled_lines_per_edit"]);
        println!("the tree names {} of its items ({} pub items in it), from {} direct dependents",
            i["items_used_by_the_tree"], i["pub_items_in_crate"], i["direct_dependents"]);
        println!("after: an edit recompiles {}: {} lines", a["an_edit_recompiles"].as_str().unwrap_or(""), a["recompiled_lines_per_edit"]);
        println!("Most used items (they go into {}):", a["interface_crate"].as_str().unwrap_or("?"));
        for u in i["most_used"].as_array().into_iter().flatten() {
            println!("  {:>3} dependents  {}", u["dependents"], u["item"].as_str().unwrap_or("?"));
        }
        for s in v["steps"].as_array().into_iter().flatten().filter_map(Value::as_str) {
            println!("  {s}");
        }
        return;
    }
    println!("CRust 12.5 — what an edit recompiles ({} crates); {}", v["members"], v["why"].as_str().unwrap_or(""));
    for r in v["costliest_edits"].as_array().into_iter().flatten() {
        println!("  {:>8} lines per edit  {:>3} crates above  {:>5} GiB peak  {}", r["recompiled_lines_per_edit"],
            r["stem_crates"], r["stem_peak_ram_gib"], r["crate"].as_str().unwrap_or("?"));
    }
    let first: Vec<&str> = v["partition_first"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    println!("Partition first (big crate, big stem): {} — `cargo crust partition --crate NAME` for the plan", first.join(", "));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_items_a_dependent_names_are_found() {
        let code = "use core_types::{Lead, net::Url, self};\nfn f(x: core_types::Score) -> core_types::net::Host { my_core_types::X }";
        let items = items_named(code, "core_types");
        let want: BTreeSet<String> = ["Lead", "net::Url", "Score", "net::Host"].iter().map(|s| s.to_string()).collect();
        assert_eq!(items, want);
    }

    #[test]
    fn the_stem_is_every_crate_above_nearest_first() {
        let mut r = BTreeMap::new();
        r.insert("types".to_string(), vec!["core".to_string()]);
        r.insert("core".to_string(), vec!["http".to_string(), "app".to_string()]);
        r.insert("http".to_string(), vec!["app".to_string()]);
        assert_eq!(stem("types", &r), vec!["core", "http", "app"]);
        assert!(stem("app", &r).is_empty());
    }

    #[test]
    fn a_plan_names_the_interface_and_the_cost_before_and_after() {
        let n = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let root = std::env::temp_dir().join(format!("crust-part-{}-{n}", std::process::id()));
        for (c, code) in [("disco", "pub struct Lead;\npub fn find() {}\npub fn helper() {}\n"),
                          ("leads", "use disco::Lead;\nfn a() { disco::find(); }\n"),
                          ("app", "fn main() { leads_x(); }\n")] {
            fs::create_dir_all(root.join(c).join("src")).unwrap();
            fs::write(root.join(c).join("src/lib.rs"), code).unwrap();
        }
        let pkg = |name: &str, deps: &[&str], bin: bool| json!({"name": name, "manifest_path": root.join(name).join("Cargo.toml"),
            "targets": [{"kind": [if bin { "bin" } else { "lib" }]}],
            "dependencies": deps.iter().map(|d| json!({"name": d, "kind": null})).collect::<Vec<_>>()});
        let meta = json!({"packages": [pkg("disco", &[], false), pkg("leads", &["disco"], false), pkg("app", &["leads"], true)]});
        let v = analyze(&meta, Some("disco"), 10).unwrap();
        assert_eq!(v["today"]["stem_crates"], 2);
        assert_eq!(v["interface"]["items_used_by_the_tree"], 2, "Lead and find, not helper");
        assert_eq!(v["after"]["binaries_on_top"][0], "app");
        let ranked = analyze(&meta, None, 10).unwrap();
        assert_eq!(ranked["costliest_edits"][0]["crate"], "disco");
        assert!(analyze(&meta, Some("nope"), 10).is_err());
        fs::remove_dir_all(&root).unwrap();
    }
}
