//! CRust 12.5 — `rdr`: Relink, Don't Rebuild, measured on a workspace before the compiler has it.
//!
//! The Rust project's goal (rust-lang/goals src/2026/relink-dont-rebuild.md, accepted; implementation
//! rust-lang/rust#156940 in review, not in nightly yet): rustc computes a crate's *public API hash* and Cargo
//! recompiles dependents only when it changes; an edit that leaves the public API alone only relinks. Until it
//! lands, swapping a recompiled crate under compiled dependents is unsafe (each records the crate's exact hash:
//! E0460, or a silent miscompile), so CRust never does it. What CRust does:
//!
//! * replays the workspace's own history: for every commit (and the uncommitted work) it sorts each crate's
//!   edit into *public* (a `pub` item, a derive, an `#[inline]` or generic body, an impl, a macro: dependents
//!   must recompile) or *private only* (RDR, or an interface partition, would only relink), and adds up the
//!   lines the private-only edits made Cargo recompile for nothing;
//! * finds what keeps edits public: generic and `#[inline]` `pub fn`s with long bodies (their bodies are
//!   exported for dependents to instantiate, so any change in them is a public change). The goal's own advice:
//!   "header style" — a thin `pub fn` calling a private one.
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::Path;
use std::process::Command;

/// Does this changed line touch what dependents compile against?
pub fn is_public(line: &str) -> bool {
    let t = line.trim_start();
    // pub(crate) / pub(super) / pub(in …) are not seen by other crates
    (t.starts_with("pub ") && !t.starts_with("pub(")) || t.starts_with("pub use ")
        || ["#[inline", "#[derive", "#[macro_export", "macro_rules!", "impl ", "impl<", "unsafe impl", "#[repr"]
            .iter().any(|k| t.starts_with(k))
}

/// One commit's (or the working tree's) changed lines, as (file, line) pairs, from `git diff -U0`.
pub fn changed_lines(diff: &str) -> Vec<(String, String)> {
    let mut file = String::new();
    let mut out = Vec::new();
    for l in diff.lines() {
        if let Some(path) = l.strip_prefix("+++ b/") {
            file = path.to_string();
        } else if l.starts_with("+++") || l.starts_with("---") || l.starts_with("diff ") || l.starts_with("@@") {
            continue;
        } else if (l.starts_with('+') || l.starts_with('-')) && !file.is_empty() {
            out.push((file.clone(), l[1..].to_string()));
        }
    }
    out
}

/// A pub fn whose body is exported (generic, or `#[inline]`) and long: (name, lines).
pub fn exported_bodies(code: &str, min_lines: usize) -> Vec<(String, usize)> {
    let lines: Vec<&str> = code.lines().collect();
    let mut out = Vec::new();
    for (i, l) in lines.iter().enumerate() {
        let t = l.trim_start();
        if !t.starts_with("pub fn ") {
            continue;
        }
        let name: String = t["pub fn ".len()..].chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
        let head = &t["pub fn ".len() + name.len()..];
        let generic = head.starts_with('<') || head.contains("impl ");
        let inline = i > 0 && lines[i - 1].trim_start().starts_with("#[inline");
        if !(generic || inline) {
            continue;
        }
        let indent = l.len() - t.len();
        let end = lines[i + 1..].iter().position(|x| x.len() > indent && x[..indent] == l[..indent]
            && x[indent..].starts_with('}')).map(|p| p + 1).unwrap_or(0);
        if end >= min_lines {
            out.push((name, end));
        }
    }
    out
}

fn git(root: &Path, args: &[&str]) -> Option<String> {
    let out = Command::new("git").arg("-C").arg(root).args(args).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).to_string())
}

pub fn analyze(meta: &Value, commits: usize, top: usize) -> Result<Value, String> {
    let root = Path::new(meta["workspace_root"].as_str().ok_or("no workspace_root")?).to_path_buf();
    let costs = crate::partition::edit_costs(meta);
    // crate folders, longest first, so a file goes to the innermost crate
    let mut dirs: Vec<(String, String)> = costs.iter()
        .map(|(n, c)| (c.dir.strip_prefix(&root).unwrap_or(&c.dir).to_string_lossy().to_string() + "/", n.clone()))
        .collect();
    dirs.sort_by(|a, b| b.0.len().cmp(&a.0.len()));
    let owner = |file: &str| dirs.iter().find(|(d, _)| file.starts_with(d.as_str())).map(|(_, n)| n.clone());
    let log = git(&root, &["log", "--no-merges", "--format=%H", "-n", &commits.to_string()]).ok_or("git log failed: is the workspace a git repository?")?;
    let mut diffs: Vec<(String, String)> = log.lines().filter_map(|h| {
        git(&root, &["diff", "-U0", "--no-color", &format!("{h}^"), h, "--", "*.rs"]).map(|d| (h[..10.min(h.len())].to_string(), d))
    }).collect();
    if let Some(d) = git(&root, &["diff", "-U0", "--no-color", "HEAD", "--", "*.rs"]) {
        diffs.insert(0, ("working-tree".to_string(), d));
    }
    // crate -> (edits, private-only edits)
    let mut per: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    let (mut public_edits, mut private_edits, mut saved) = (0usize, 0usize, 0u64);
    for (_, diff) in &diffs {
        let mut touched: BTreeMap<String, bool> = BTreeMap::new(); // crate -> public?
        for (file, line) in changed_lines(diff) {
            let Some(c) = owner(&file) else { continue };
            let public = touched.entry(c).or_insert(false);
            *public |= is_public(&line);
        }
        for (c, public) in touched {
            let e = per.entry(c.clone()).or_default();
            e.0 += 1;
            if public {
                public_edits += 1;
            } else {
                e.1 += 1;
                private_edits += 1;
                saved += costs.get(&c).map(|x| x.stem_lines as u64).unwrap_or(0);
            }
        }
    }
    let mut ranked: Vec<Value> = per.iter().map(|(c, (edits, private))| {
        let stem = costs.get(c).map(|x| x.stem_lines).unwrap_or(0);
        let own = costs.get(c).map(|x| x.lines).unwrap_or(0);
        json!({"crate": c, "edits": edits, "private_only": private, "stem_lines": stem, "crate_lines": own,
               "lines_rdr_saves": (*private as u64) * stem as u64})
    }).collect();
    ranked.sort_by(|a, b| b["lines_rdr_saves"].as_u64().cmp(&a["lines_rdr_saves"].as_u64()));
    // header-style candidates in the crates RDR matters most for
    let mut header: Vec<Value> = Vec::new();
    for r in ranked.iter().take(10) {
        let Some(c) = r["crate"].as_str().and_then(|c| costs.get(c)) else { continue };
        let mut files = Vec::new();
        crate::partition::rust_files(&c.dir.join("src"), &mut files);
        for f in files {
            let Ok(code) = std::fs::read_to_string(&f) else { continue };
            for (name, n) in exported_bodies(&code, 25) {
                header.push(json!({"crate": r["crate"], "fn": name, "body_lines": n,
                    "file": f.strip_prefix(&root).unwrap_or(&f).display().to_string()}));
            }
        }
    }
    header.sort_by(|a, b| b["body_lines"].as_u64().cmp(&a["body_lines"].as_u64()));
    let total = public_edits + private_edits;
    Ok(json!({
        "kind": "rdr", "workspace": root.display().to_string(), "commits_read": diffs.len(),
        "crate_edits": total, "public_edits": public_edits, "private_only_edits": private_edits,
        "private_share_percent": if total > 0 { private_edits * 100 / total } else { 0 },
        "lines_recompiled_for_nothing": saved,
        "crates": ranked.iter().take(top).cloned().collect::<Vec<_>>(),
        "header_style_candidates": header.iter().take(top).cloned().collect::<Vec<_>>(),
        "status": "Relink Don't Rebuild: accepted Rust goal for 2026, implementation rust-lang/rust#156940 in review (not in nightly yet); until then an interface partition (`cargo crust partition`) gets the same effect on stable",
    }))
}

pub fn render(v: &Value) {
    println!("CRust 12.5 — Relink, Don't Rebuild, replayed on {} ({} commits and the working tree)",
        v["workspace"].as_str().unwrap_or("?"), v["commits_read"].as_u64().unwrap_or(1).saturating_sub(1));
    println!("{} crate edits: {} changed the public API, {} were private only ({}%): those made cargo recompile {} lines of dependents for nothing",
        v["crate_edits"], v["public_edits"], v["private_only_edits"], v["private_share_percent"], v["lines_recompiled_for_nothing"]);
    println!("Where RDR (or a partition) saves the most:");
    for c in v["crates"].as_array().into_iter().flatten() {
        println!("  {:>10} lines  {:>3}/{:<3} edits private only  {}", c["lines_rdr_saves"], c["private_only"], c["edits"], c["crate"].as_str().unwrap_or("?"));
    }
    println!("Header-style candidates (an exported body: every edit in it is public; keep the pub fn thin, move the work to a private fn):");
    for h in v["header_style_candidates"].as_array().into_iter().flatten() {
        println!("  {:>4} lines  {}  ({})", h["body_lines"], h["fn"].as_str().unwrap_or("?"), h["file"].as_str().unwrap_or("?"));
    }
    println!("{}", v["status"].as_str().unwrap_or(""));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn public_lines_are_what_other_crates_compile_against() {
        assert!(is_public("    pub fn find(x: u32) -> Lead {"));
        assert!(is_public("pub struct Lead {"));
        assert!(is_public("#[derive(Debug, Clone)]"));
        assert!(is_public("impl Display for Lead {"));
        assert!(!is_public("    pub(crate) fn helper() {"));
        assert!(!is_public("    let x = helper();"));
        assert!(!is_public("fn private_work() {"));
    }

    #[test]
    fn a_diff_gives_its_changed_lines_per_file() {
        let d = "diff --git a/c/src/lib.rs b/c/src/lib.rs\n--- a/c/src/lib.rs\n+++ b/c/src/lib.rs\n@@ -1 +1 @@\n-    let a = 1;\n+    let a = 2;\n";
        assert_eq!(changed_lines(d), vec![("c/src/lib.rs".to_string(), "    let a = 1;".to_string()),
                                          ("c/src/lib.rs".to_string(), "    let a = 2;".to_string())]);
    }

    #[test]
    fn long_generic_and_inline_pub_fns_are_found() {
        let mut code = String::from("pub fn plain() {\n");
        code.push_str(&"    x();\n".repeat(30));
        code.push_str("}\npub fn gen<T: Into<u32>>(t: T) {\n");
        code.push_str(&"    y();\n".repeat(30));
        code.push_str("}\n#[inline]\npub fn short() {\n    z();\n}\n");
        let found = exported_bodies(&code, 25);
        assert_eq!(found, vec![("gen".to_string(), 31)]);
    }
}
