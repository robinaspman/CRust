//! CRust 12.8 — `merge-tests`: one test binary per crate instead of one per `tests/*.rs` file.
//!
//! Cargo makes every file directly in `tests/` its own test crate, and each one links the package's whole
//! dependency graph: N files, N links (and N binaries on disk). cargo and rust-analyzer keep theirs as one
//! binary — `tests/testsuite/main.rs`, `tests/slow-tests/main.rs` — with the files as modules. This moves a
//! crate's test files into `tests/it/` and writes `tests/it/main.rs` (`mod a; mod b;`). Cargo finds
//! `tests/it/main.rs` by itself as the test target `it`.
//!
//! Left alone (said why): a crate with `[[test]]` entries (a custom harness or names), test files that declare
//! modules of their own (`mod common;` would then look in the wrong folder), and a crate whose tests/ has an
//! `it/` already. Moved safely: relative `include_str!`/`include_bytes!`/`include!` paths get one more `../`;
//! crate-only attributes (`#![recursion_limit]`, `#![feature]`, `#![no_std]`) go to main.rs, while module-level
//! ones (`#![cfg(unix)]`, `#![forbid(…)]`, `#![allow(…)]`) stay in their file, where they still apply. Every
//! file is copied under `--backup` first. Test names change: `cargo test --test a` becomes `--test it a::`.
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};

const CRATE_ONLY: &[&str] = &["#![recursion_limit", "#![feature", "#![no_std", "#![no_main", "#![type_length_limit"];

/// One file's text, moved one folder deeper: relative include paths get `../`; crate-only attributes come out.
/// Returns the new text and the attributes taken out.
pub fn moved(text: &str) -> (String, Vec<String>) {
    let mut taken = Vec::new();
    let mut kept = String::with_capacity(text.len() + 64);
    for line in text.split_inclusive('\n') {
        let t = line.trim_start();
        if CRATE_ONLY.iter().any(|a| t.starts_with(a)) {
            taken.push(t.trim_end().to_string());
            continue;
        }
        kept.push_str(line);
    }
    // over the whole text: rustfmt puts a long path on the line after `include_bytes!(`
    (relink_includes(&kept), taken)
}

/// `include_str!("fixtures/a.json")` → `include_str!("../fixtures/a.json")`; absolute paths and paths built
/// with concat!/env! stay as they are.
fn relink_includes(line: &str) -> String {
    let mut out = String::new();
    let mut rest = line;
    loop {
        let at = ["include_str!(", "include_bytes!(", "include!("].iter()
            .filter_map(|m| rest.find(m).map(|i| (i, m.len()))).min();
        let Some((i, len)) = at else {
            out.push_str(rest);
            return out;
        };
        out.push_str(&rest[..i + len]);
        rest = &rest[i + len..];
        // the path string may follow on the next line; anything else (concat!, env!) is left as it is
        let gap = rest.len() - rest.trim_start().len();
        out.push_str(&rest[..gap]);
        rest = &rest[gap..];
        if let Some(path) = rest.strip_prefix('"') {
            out.push('"');
            rest = path;
            if !rest.starts_with('/') {
                out.push_str("../");
            }
        }
    }
}

/// Module names the moved files take (`tests/a_b.rs` → `a_b`); None when the name can't be a module.
fn module_name(file: &Path) -> Option<String> {
    let stem = file.file_stem()?.to_str()?.to_string();
    let ok = !stem.is_empty() && stem != "main" && stem != "it"
        && stem.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        && !stem.chars().next().is_some_and(|c| c.is_ascii_digit());
    ok.then_some(stem)
}

/// Does this test file declare a module of its own (`mod common;`)? Inline modules (`mod x { … }`) are fine.
fn declares_file_modules(text: &str) -> bool {
    text.lines().map(str::trim_start).any(|l| {
        let l = l.strip_prefix("pub ").unwrap_or(l);
        l.starts_with("mod ") && l.trim_end().ends_with(';')
    })
}

/// The plan for one crate folder: which files move, or why it's left alone.
pub fn plan(crate_dir: &Path) -> Value {
    let tests = crate_dir.join("tests");
    let manifest = fs::read_to_string(crate_dir.join("Cargo.toml")).unwrap_or_default();
    let mut files: Vec<PathBuf> = fs::read_dir(&tests).map(|d| d.flatten().map(|e| e.path())
        .filter(|p| p.is_file() && p.extension().is_some_and(|x| x == "rs")).collect()).unwrap_or_default();
    files.sort();
    let skip = |why: &str| json!({"crate_dir": crate_dir.display().to_string(), "files": files.len(), "merge": false, "why": why});
    if files.len() < 2 {
        return skip("fewer than two test files: one binary already");
    }
    if manifest.contains("[[test]]") {
        return skip("Cargo.toml has [[test]] entries (a custom harness or names): left to a person");
    }
    if tests.join("it").exists() {
        return skip("tests/it/ exists already");
    }
    let mut names = Vec::new();
    for f in &files {
        let Some(name) = module_name(f) else {
            return skip(&format!("{} can't be a module name", f.display()));
        };
        let text = fs::read_to_string(f).unwrap_or_default();
        if declares_file_modules(&text) {
            return skip(&format!("{} declares modules of its own (`mod x;`): their paths would move", f.display()));
        }
        names.push(name);
    }
    json!({"crate_dir": crate_dir.display().to_string(), "files": files.len(), "merge": true,
           "modules": names, "links_saved": files.len() - 1})
}

/// Moves the files of a mergeable plan, backing each up under `backup/<crate folder name>/tests/`.
pub fn apply(crate_dir: &Path, backup: &Path) -> Result<Value, String> {
    let p = plan(crate_dir);
    if p["merge"] != true {
        return Ok(p);
    }
    let tests = crate_dir.join("tests");
    let it = tests.join("it");
    let name = crate_dir.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let keep = backup.join(&name).join("tests");
    fs::create_dir_all(&keep).map_err(|e| format!("{}: {e}", keep.display()))?;
    fs::create_dir_all(&it).map_err(|e| format!("{}: {e}", it.display()))?;
    let mut attrs: Vec<String> = Vec::new();
    let mut mods = Vec::new();
    for m in p["modules"].as_array().into_iter().flatten().filter_map(Value::as_str) {
        let from = tests.join(format!("{m}.rs"));
        let text = fs::read_to_string(&from).map_err(|e| format!("{}: {e}", from.display()))?;
        fs::write(keep.join(format!("{m}.rs")), &text).map_err(|e| e.to_string())?;
        let (new, taken) = moved(&text);
        for a in taken {
            if !attrs.contains(&a) {
                attrs.push(a);
            }
        }
        fs::write(it.join(format!("{m}.rs")), new).map_err(|e| e.to_string())?;
        fs::remove_file(&from).map_err(|e| format!("{}: {e}", from.display()))?;
        mods.push(format!("mod {m};"));
    }
    let mut main = String::from("//! The crate's integration tests as one binary (CRust merge-tests): each file is a module,\n//! so the package's dependency graph is linked once, not once per file.\n");
    for a in &attrs {
        main.push_str(a);
        main.push('\n');
    }
    main.push('\n');
    main.push_str(&mods.join("\n"));
    main.push('\n');
    fs::write(it.join("main.rs"), main).map_err(|e| e.to_string())?;
    Ok(json!({"crate_dir": crate_dir.display().to_string(), "merged": mods.len(), "attributes_moved": attrs,
              "backup": keep.display().to_string(), "run_one": "cargo test --test it <file>::"}))
}

/// Every workspace member with test files: the plans (or, with `apply`, the merges).
pub fn run(meta: &Value, only: Option<&str>, apply_it: bool, backup: &Path) -> Result<Value, String> {
    let mut rows = Vec::new();
    for p in meta["packages"].as_array().into_iter().flatten() {
        let name = p["name"].as_str().unwrap_or("");
        if only.is_some_and(|o| o != name) {
            continue;
        }
        let dir = Path::new(p["manifest_path"].as_str().unwrap_or(".")).parent().unwrap_or(Path::new(".")).to_path_buf();
        if !dir.join("tests").is_dir() {
            continue;
        }
        let mut row = if apply_it { apply(&dir, backup)? } else { plan(&dir) };
        row["crate"] = json!(name);
        if row["files"].as_u64().unwrap_or(0) >= 2 || row.get("merged").is_some() {
            rows.push(row);
        }
    }
    let saved: u64 = rows.iter().map(|r| r["links_saved"].as_u64().or_else(|| r["merged"].as_u64().map(|m| m.saturating_sub(1))).unwrap_or(0)).sum();
    Ok(json!({"kind": "merge_tests", "applied": apply_it, "crates": rows, "links_saved": saved}))
}

pub fn render(v: &Value) {
    let verb = if v["applied"] == true { "merged" } else { "would merge" };
    println!("CRust 12.8 — merge-tests: one test binary per crate; {verb}, {} test links saved", v["links_saved"]);
    for r in v["crates"].as_array().into_iter().flatten() {
        let c = r["crate"].as_str().unwrap_or("?");
        if let Some(n) = r["merged"].as_u64() {
            println!("  merged   {c}: {n} files → tests/it/ (backup {})", r["backup"].as_str().unwrap_or(""));
        } else if r["merge"] == true {
            println!("  ready    {c}: {} files → one binary", r["files"]);
        } else {
            println!("  left     {c}: {}", r["why"].as_str().unwrap_or(""));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_moved_file_reaches_its_fixtures_and_gives_up_crate_attributes() {
        let text = "#![recursion_limit = \"256\"]\n#![cfg(unix)]\nconst A: &str = include_str!(\"fixtures/a.json\");\nconst B: &[u8] = include_bytes!(\"/abs/b\");\n";
        let (new, taken) = moved(text);
        assert_eq!(taken, vec!["#![recursion_limit = \"256\"]"]);
        assert!(new.contains("#![cfg(unix)]"), "a module-level attribute stays");
        assert!(new.contains("include_str!(\"../fixtures/a.json\")"));
        assert!(new.contains("include_bytes!(\"/abs/b\")"));
        let wrapped = "let t = include_bytes!(\n    \"../../config/x.json\"\n);\nlet c = include_str!(concat!(env!(\"OUT_DIR\"), \"/g.rs\"));\n";
        let (new, _) = moved(wrapped);
        assert!(new.contains("include_bytes!(\n    \"../../../config/x.json\""), "{new}");
        assert!(new.contains("include_str!(concat!(env!"), "a built path is left as it is");
    }

    #[test]
    fn a_crate_is_merged_once_with_a_backup_and_left_alone_when_it_has_its_own_modules() {
        let n = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let root = std::env::temp_dir().join(format!("crust-merge-{}-{n}", std::process::id()));
        let c = root.join("c");
        fs::create_dir_all(c.join("tests")).unwrap();
        fs::write(c.join("Cargo.toml"), "[package]\nname = \"c\"\n").unwrap();
        fs::write(c.join("tests/alpha.rs"), "#![forbid(unsafe_code)]\n#[test]\nfn a() {}\n").unwrap();
        fs::write(c.join("tests/beta.rs"), "#[test]\nfn b() { let _ = include_str!(\"data.txt\"); }\n").unwrap();
        let v = apply(&c, &root.join("backup")).unwrap();
        assert_eq!(v["merged"], 2);
        assert_eq!(fs::read_to_string(c.join("tests/it/main.rs")).unwrap().lines().filter(|l| l.starts_with("mod ")).count(), 2);
        assert!(fs::read_to_string(c.join("tests/it/beta.rs")).unwrap().contains("../data.txt"));
        assert!(!c.join("tests/alpha.rs").exists());
        assert!(root.join("backup/c/tests/alpha.rs").exists());
        assert_eq!(plan(&c)["merge"], false, "tests/it exists now: never merged twice");

        let d = root.join("d");
        fs::create_dir_all(d.join("tests")).unwrap();
        fs::write(d.join("Cargo.toml"), "[package]\nname = \"d\"\n").unwrap();
        fs::write(d.join("tests/x.rs"), "mod common;\n#[test]\nfn x() {}\n").unwrap();
        fs::write(d.join("tests/y.rs"), "#[test]\nfn y() {}\n").unwrap();
        assert_eq!(plan(&d)["merge"], false);
        fs::remove_dir_all(&root).unwrap();
    }
}
