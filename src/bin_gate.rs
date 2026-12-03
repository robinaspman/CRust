//! CRust 12.9 — `gate-bins`: a crate's tool binaries built only when asked for.
//!
//! Cargo builds and links every binary of a package for `cargo build -p` and before running the package's
//! integration tests (they may run a binary through `CARGO_BIN_EXE_<name>`). A crate with fifteen operator
//! tools in `src/bin/` relinks fifteen programs, each against the package's whole dependency graph, on every
//! test run, although no test touches them. `required-features` is Cargo's own switch for this: a `[[bin]]`
//! with `required-features = ["tools"]` is skipped unless the feature is on (`--features tools`).
//!
//! This writes an explicit `[[bin]]` entry (name, path, required-features) for every `src/bin/*.rs` and adds
//! the feature. Left alone: a crate whose tests name a binary (`CARGO_BIN_EXE_`), a crate with `[[bin]]`
//! entries already (a person chose them), and a bin used by a default build (the package's own `src/main.rs`
//! is never gated). The manifest is backed up first.
use serde_json::{json, Value};
use std::fs;
use std::path::Path;

/// `src/bin/*.rs` files (and `src/bin/<name>/main.rs` folders) as (name, path relative to the crate).
fn tool_bins(dir: &Path) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = fs::read_dir(dir.join("src/bin")).map(|d| d.flatten().filter_map(|e| {
        let p = e.path();
        if p.is_file() && p.extension().is_some_and(|x| x == "rs") {
            let name = p.file_stem()?.to_str()?.to_string();
            Some((name.clone(), format!("src/bin/{name}.rs")))
        } else if p.is_dir() && p.join("main.rs").is_file() {
            let name = p.file_name()?.to_str()?.to_string();
            Some((name.clone(), format!("src/bin/{name}/main.rs")))
        } else {
            None
        }
    }).collect()).unwrap_or_default();
    out.sort();
    out
}

fn tests_name_a_bin(dir: &Path) -> bool {
    let mut stack = vec![dir.join("tests"), dir.join("src")];
    while let Some(d) = stack.pop() {
        let Ok(entries) = fs::read_dir(&d) else { continue };
        for e in entries.flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else if p.extension().is_some_and(|x| x == "rs")
                && fs::read_to_string(&p).is_ok_and(|t| t.contains("CARGO_BIN_EXE_"))
            {
                return true;
            }
        }
    }
    false
}

/// The manifest with the feature added (in `[features]`, made when missing) and a `[[bin]]` per tool.
pub fn gated_manifest(manifest: &str, bins: &[(String, String)], feature: &str) -> String {
    let note = format!("# Operator tools (src/bin): built only with `--features {feature}`, so `cargo build -p` and\n# `cargo test` don't relink each of them (CRust gate-bins).\n");
    let line = format!("{feature} = []\n");
    let mut text = String::new();
    let mut added = false;
    for l in manifest.split_inclusive('\n') {
        text.push_str(l);
        if !added && l.trim() == "[features]" {
            text.push_str(&note);
            text.push_str(&line);
            added = true;
        }
    }
    if !text.ends_with('\n') {
        text.push('\n');
    }
    if !added {
        text.push_str(&format!("\n[features]\n{note}{line}"));
    }
    for (name, path) in bins {
        text.push_str(&format!("\n[[bin]]\nname = \"{name}\"\npath = \"{path}\"\nrequired-features = [\"{feature}\"]\n"));
    }
    text
}

pub fn plan(dir: &Path, min_bins: usize) -> Value {
    let manifest = fs::read_to_string(dir.join("Cargo.toml")).unwrap_or_default();
    let bins = tool_bins(dir);
    let skip = |why: &str| json!({"crate_dir": dir.display().to_string(), "bins": bins.len(), "gate": false, "why": why});
    if bins.len() < min_bins {
        return skip("few tool binaries");
    }
    if manifest.contains("[[bin]]") {
        return skip("Cargo.toml has [[bin]] entries already: a person chose them");
    }
    if tests_name_a_bin(dir) {
        return skip("a test runs one of its binaries (CARGO_BIN_EXE_): they must build for tests");
    }
    json!({"crate_dir": dir.display().to_string(), "bins": bins.len(), "gate": true,
           "names": bins.iter().map(|b| b.0.clone()).collect::<Vec<_>>()})
}

pub fn run(meta: &Value, only: Option<&str>, feature: &str, apply: bool, backup: &Path, min_bins: usize) -> Result<Value, String> {
    let mut rows = Vec::new();
    for p in meta["packages"].as_array().into_iter().flatten() {
        let name = p["name"].as_str().unwrap_or("");
        if only.is_some_and(|o| o != name) {
            continue;
        }
        let dir = Path::new(p["manifest_path"].as_str().unwrap_or(".")).parent().unwrap_or(Path::new(".")).to_path_buf();
        let mut row = plan(&dir, if only.is_some() { 1 } else { min_bins });
        if row["bins"].as_u64().unwrap_or(0) == 0 {
            continue;
        }
        if apply && row["gate"] == true {
            let path = dir.join("Cargo.toml");
            let text = fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
            let keep = backup.join(name);
            fs::create_dir_all(&keep).map_err(|e| e.to_string())?;
            fs::write(keep.join("Cargo.toml"), &text).map_err(|e| e.to_string())?;
            fs::write(&path, gated_manifest(&text, &tool_bins(&dir), feature)).map_err(|e| e.to_string())?;
            row["gated"] = json!(true);
            row["backup"] = json!(keep.join("Cargo.toml").display().to_string());
        }
        row["crate"] = json!(name);
        if row["gate"] == true || only.is_some() {
            rows.push(row);
        }
    }
    let links: u64 = rows.iter().filter(|r| r["gate"] == true).map(|r| r["bins"].as_u64().unwrap_or(0)).sum();
    Ok(json!({"kind": "gate_bins", "feature": feature, "applied": apply, "crates": rows,
              "links_skipped_per_test_run": links}))
}

pub fn render(v: &Value) {
    let f = v["feature"].as_str().unwrap_or("tools");
    println!("CRust 12.9 — gate-bins: tool binaries behind `--features {f}`; {} links skipped per build/test of these crates{}",
        v["links_skipped_per_test_run"], if v["applied"] == true { "" } else { " (plan; --apply writes it)" });
    for r in v["crates"].as_array().into_iter().flatten() {
        let c = r["crate"].as_str().unwrap_or("?");
        match (r["gate"] == true, r["gated"] == true) {
            (true, true) => println!("  gated  {c}: {} binaries (backup {})", r["bins"], r["backup"].as_str().unwrap_or("")),
            (true, false) => println!("  ready  {c}: {} binaries", r["bins"]),
            _ => println!("  left   {c}: {}", r["why"].as_str().unwrap_or("")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_feature_and_one_bin_entry_per_tool_are_written() {
        let m = "[package]\nname = \"a\"\n\n[features]\ndefault = []\n\n[lints]\nworkspace = true\n";
        let bins = vec![("tool-a".to_string(), "src/bin/tool-a.rs".to_string()), ("x".to_string(), "src/bin/x/main.rs".to_string())];
        let out = gated_manifest(m, &bins, "ai-tools");
        assert!(out.contains("[features]\n# Operator tools"));
        assert!(out.contains("ai-tools = []\ndefault = []"));
        assert!(out.contains("[[bin]]\nname = \"tool-a\"\npath = \"src/bin/tool-a.rs\"\nrequired-features = [\"ai-tools\"]"));
        assert!(out.contains("path = \"src/bin/x/main.rs\""));
        let none = gated_manifest("[package]\nname = \"b\"\n", &bins[..1], "tools");
        assert!(none.contains("\n[features]\n# Operator tools") && none.contains("tools = []"));
    }

    #[test]
    fn a_crate_whose_tests_run_a_bin_is_left_alone() {
        let n = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let root = std::env::temp_dir().join(format!("crust-gate-{}-{n}", std::process::id()));
        fs::create_dir_all(root.join("src/bin")).unwrap();
        fs::create_dir_all(root.join("tests")).unwrap();
        fs::write(root.join("Cargo.toml"), "[package]\nname = \"c\"\n").unwrap();
        for b in ["a", "b", "c"] {
            fs::write(root.join(format!("src/bin/{b}.rs")), "fn main() {}").unwrap();
        }
        assert_eq!(plan(&root, 3)["gate"], true);
        fs::write(root.join("tests/run.rs"), "const B: &str = env!(\"CARGO_BIN_EXE_a\");").unwrap();
        assert_eq!(plan(&root, 3)["gate"], false);
        fs::remove_dir_all(&root).unwrap();
    }
}
