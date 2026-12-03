//! CRust 12.6 — `test-drift`: test code that no longer compiles because the types moved on, sorted and, where
//! rustc already knows the fix, fixed.
//!
//! The weakness: `cargo fix` applies rustc's suggestions only when the code compiles, so a test module that fell
//! behind its types (a renamed field, a new field, a missing import) stays broken until someone edits it by hand,
//! although rustc printed the fix ("consider importing this struct", "consider changing this to be mutable").
//! And a release build never compiles tests, so nobody sees it.
//!
//! This reads cargo's JSON messages (`cargo check --tests --message-format=json`), sorts the errors by kind, and
//! with `--apply` writes rustc's own suggestion where there is exactly one, only in test code (a file under
//! `tests/`, or after a `#[cfg(test)]` line), the original kept under `--backup DIR` (outside the source tree). Everything else
//! is listed with what a person has to decide.
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

/// One edit: replace bytes `start..end` of `file` with `text`.
#[derive(Debug, Clone, PartialEq)]
pub struct Edit {
    pub file: PathBuf,
    pub start: usize,
    pub end: usize,
    pub text: String,
}

/// What a kind of error usually means in a test that fell behind.
fn meaning(code: &str) -> &'static str {
    match code {
        "E0063" => "the struct gained fields: give them values (or `..Default::default()` when it has Default)",
        "E0560" | "E0609" => "a field was renamed or removed: use the type's current field",
        "E0599" => "a variant or method was renamed or removed: use the current one",
        "E0425" | "E0422" | "E0412" | "E0433" => "a name is not in scope: an import is missing, or the item was renamed",
        "E0618" => "a type is called like a function: its constructor became a struct literal or a builder",
        "E0308" => "a type changed: the test passes or expects the old one",
        "E0596" => "a binding needs `mut`",
        "E0061" => "a function's arguments changed",
        _ => "read the error: the test and the code disagree",
    }
}

/// The single replacement rustc suggests for an error, when there is exactly one (all its parts in one file).
fn suggestion(msg: &Value, root: &Path) -> Option<Vec<Edit>> {
    let mut found: Vec<Vec<Edit>> = Vec::new();
    for child in msg["children"].as_array().into_iter().flatten() {
        // rustc's own confidence: MachineApplicable is safe; an import with one candidate is too; a field "with a
        // similar name" (scenario_digest → scenario_id) and a placeholder (`.expect("REASON")`) are a person's call
        let import = child["message"].as_str().is_some_and(|m| m.starts_with("consider importing"));
        let parts: Vec<Edit> = child["spans"].as_array().into_iter().flatten()
            .filter(|s| s["suggested_replacement"].is_string())
            .filter(|s| match s["suggestion_applicability"].as_str() {
                Some("MachineApplicable") => true,
                Some("MaybeIncorrect") => import,
                _ => false,
            })
            .filter_map(|s| Some(Edit {
                file: root.join(s["file_name"].as_str()?),
                start: s["byte_start"].as_u64()? as usize,
                end: s["byte_end"].as_u64()? as usize,
                text: s["suggested_replacement"].as_str()?.to_string(),
            }))
            .collect();
        if !parts.is_empty() {
            // "consider importing one of these": one child, several spans each a different candidate
            let candidates = parts.iter().map(|p| (p.start, p.end)).collect::<std::collections::BTreeSet<_>>().len();
            if candidates < parts.len() {
                return None;
            }
            found.push(parts);
        }
    }
    (found.len() == 1).then(|| found.remove(0))
}

/// Is byte `at` of this file test code: under a `tests` folder, or after a `#[cfg(test)]` line?
pub fn in_test_code(path: &Path, text: &str, at: usize) -> bool {
    path.components().any(|c| c.as_os_str() == "tests")
        || text.get(..at.min(text.len())).is_some_and(|before| before.contains("#[cfg(test)]"))
}

pub fn analyze(messages: &str, root: &Path, apply: bool, backup: &Path) -> Result<Value, String> {
    let mut by_code: BTreeMap<String, Vec<Value>> = BTreeMap::new();
    let mut edits: Vec<Edit> = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    for line in messages.lines() {
        let Ok(v) = serde_json::from_str::<Value>(line) else { continue };
        if v["reason"] != "compiler-message" || v["message"]["level"] != "error" {
            continue;
        }
        let msg = &v["message"];
        let code = msg["code"]["code"].as_str().unwrap_or("other").to_string();
        let span = msg["spans"].as_array().and_then(|s| s.iter().find(|x| x["is_primary"] == true)).cloned()
            .unwrap_or(Value::Null);
        let file = span["file_name"].as_str().unwrap_or("?").to_string();
        let key = (file.clone(), span["byte_start"].as_u64().unwrap_or(0), code.clone());
        if !seen.insert(key) {
            continue; // the same error from the lib and the test target
        }
        let fix = suggestion(msg, root);
        let fixable = fix.as_ref().is_some_and(|parts| parts.iter().all(|e| {
            fs::read_to_string(&e.file).map(|t| in_test_code(&e.file, &t, e.start)).unwrap_or(false)
        }));
        if fixable {
            edits.extend(fix.clone().unwrap_or_default());
        }
        by_code.entry(code.clone()).or_default().push(json!({
            "file": file, "line": span["line_start"], "message": msg["message"],
            "fix": if fixable { "rustc's suggestion" } else { "by hand" },
        }));
    }
    let mut applied = 0usize;
    let mut per_file: BTreeMap<PathBuf, Vec<Edit>> = BTreeMap::new();
    for e in &edits {
        per_file.entry(e.file.clone()).or_default().push(e.clone());
    }
    if apply {
        for (file, mut list) in per_file.clone() {
            let mut text = fs::read_to_string(&file).map_err(|e| format!("{}: {e}", file.display()))?;
            // the original goes outside the source tree, under its own relative path
            let orig = backup.join(file.strip_prefix(root).unwrap_or(&file));
            if !orig.exists() {
                if let Some(dir) = orig.parent() {
                    fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
                }
                fs::write(&orig, &text).map_err(|e| format!("{}: {e}", orig.display()))?;
            }
            // last first, so earlier offsets stay right; one edit per place
            list.sort_by(|a, b| b.start.cmp(&a.start));
            list.dedup_by(|a, b| a.start == b.start && a.end == b.end);
            let mut floor = usize::MAX;
            for e in list {
                if e.end > floor || e.end > text.len() || !text.is_char_boundary(e.start) || !text.is_char_boundary(e.end) {
                    continue; // overlaps an edit already made, or the file changed: left for a person
                }
                // a line inserted at an indented position ("use …;\n" before `    use super::…`) keeps the
                // line it pushes down at its indentation
                let mut insert = e.text.clone();
                let line_start = text[..e.start].rfind('\n').map(|i| i + 1).unwrap_or(0);
                let indent = &text[line_start..e.start];
                if e.start == e.end && insert.ends_with('\n') && !indent.is_empty() && indent.chars().all(|c| c == ' ' || c == '\t') {
                    insert.push_str(indent);
                }
                text.replace_range(e.start..e.end, &insert);
                floor = e.start;
                applied += 1;
            }
            fs::write(&file, text).map_err(|e| format!("{}: {e}", file.display()))?;
        }
    }
    let total: usize = by_code.values().map(Vec::len).sum();
    Ok(json!({
        "kind": "test_drift", "errors": total, "fixable": edits.len(), "applied": applied,
        "files_with_fixes": per_file.keys().map(|p| p.strip_prefix(root).unwrap_or(p).display().to_string()).collect::<Vec<_>>(),
        "by_code": by_code.iter().map(|(code, list)| json!({"code": code, "count": list.len(),
            "means": meaning(code), "errors": list})).collect::<Vec<_>>(),
    }))
}

pub fn render(v: &Value) {
    println!("CRust 12.6 — test drift: {} errors in test code, {} with rustc's own single fix ({} applied)",
        v["errors"], v["fixable"], v["applied"]);
    for c in v["by_code"].as_array().into_iter().flatten() {
        println!("\n{} ×{}: {}", c["code"].as_str().unwrap_or("?"), c["count"], c["means"].as_str().unwrap_or(""));
        for e in c["errors"].as_array().into_iter().flatten() {
            println!("  [{}] {}:{}  {}", e["fix"].as_str().unwrap_or(""), e["file"].as_str().unwrap_or("?"), e["line"],
                e["message"].as_str().unwrap_or("").chars().take(110).collect::<String>());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_import_inserted_on_an_indented_line_keeps_the_next_line_indented() {
        let n = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let root = std::env::temp_dir().join(format!("crust-drift-ind-{}-{n}", std::process::id()));
        fs::create_dir_all(root.join("c/src")).unwrap();
        let text = "#[cfg(test)]\nmod tests {\n    use super::A;\n}\n";
        fs::write(root.join("c/src/lib.rs"), text).unwrap();
        let at = text.find("use super").unwrap();
        let msg = json!({"reason": "compiler-message", "message": {"level": "error", "code": {"code": "E0422"},
            "message": "cannot find struct `B`",
            "spans": [{"is_primary": true, "file_name": "c/src/lib.rs", "byte_start": at, "byte_end": at + 3, "line_start": 3}],
            "children": [{"message": "consider importing this struct", "spans": [{"file_name": "c/src/lib.rs",
                "byte_start": at, "byte_end": at, "suggested_replacement": "use crate::b::B;\n", "suggestion_applicability": "MaybeIncorrect"}]}]}});
        analyze(&msg.to_string(), &root, true, &root.join("backup")).unwrap();
        let after = fs::read_to_string(root.join("c/src/lib.rs")).unwrap();
        assert!(after.contains("    use crate::b::B;\n    use super::A;"), "{after}");
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn test_code_is_a_tests_folder_or_after_cfg_test() {
        let text = "fn a() {}\n#[cfg(test)]\nmod tests {\n    fn b() {}\n}\n";
        assert!(!in_test_code(Path::new("src/lib.rs"), text, 3));
        assert!(in_test_code(Path::new("src/lib.rs"), text, text.find("fn b").unwrap()));
        assert!(in_test_code(Path::new("crate/tests/it.rs"), "fn x() {}", 0));
    }

    #[test]
    fn a_single_suggestion_is_applied_in_test_code_and_the_original_kept() {
        let n = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let root = std::env::temp_dir().join(format!("crust-drift-{}-{n}", std::process::id()));
        fs::create_dir_all(root.join("c/src")).unwrap();
        let text = "pub fn f() {}\n#[cfg(test)]\nmod tests {\n    #[test]\n    fn t() {\n        let v = 1;\n        v += 1;\n    }\n}\n";
        fs::write(root.join("c/src/lib.rs"), text).unwrap();
        let at = text.find("let v").unwrap() + 4;
        let one = json!({"reason": "compiler-message", "message": {"level": "error", "code": {"code": "E0384"},
            "message": "cannot assign twice to immutable variable `v`",
            "spans": [{"is_primary": true, "file_name": "c/src/lib.rs", "byte_start": at, "byte_end": at + 1, "line_start": 6}],
            "children": [{"message": "consider changing this to be mutable", "spans": [{"file_name": "c/src/lib.rs",
                "byte_start": at, "byte_end": at, "suggested_replacement": "mut ", "suggestion_applicability": "MachineApplicable"}]}]}});
        let guess = json!({"reason": "compiler-message", "message": {"level": "error", "code": {"code": "E0609"},
            "message": "no field `scenario_digest`",
            "spans": [{"is_primary": true, "file_name": "c/src/lib.rs", "byte_start": 2, "byte_end": 3, "line_start": 1}],
            "children": [{"message": "a field with a similar name exists", "spans": [{"file_name": "c/src/lib.rs",
                "byte_start": 2, "byte_end": 3, "suggested_replacement": "scenario_id", "suggestion_applicability": "MaybeIncorrect"}]}]}});
        let many = json!({"reason": "compiler-message", "message": {"level": "error", "code": {"code": "E0425"},
            "message": "cannot find value `x`",
            "spans": [{"is_primary": true, "file_name": "c/src/lib.rs", "byte_start": 0, "byte_end": 1, "line_start": 1}],
            "children": [{"message": "consider importing one of these items", "spans": [
                {"file_name": "c/src/lib.rs", "byte_start": 0, "byte_end": 0, "suggested_replacement": "use a::x;\n", "suggestion_applicability": "MaybeIncorrect"},
                {"file_name": "c/src/lib.rs", "byte_start": 0, "byte_end": 0, "suggested_replacement": "use b::x;\n", "suggestion_applicability": "MaybeIncorrect"}]}]}});
        let lines = format!("{one}\n{many}\n{one}\n{guess}\n");
        let v = analyze(&lines, &root, true, &root.join("backup")).unwrap();
        assert_eq!(v["errors"], 3, "the repeated error counts once");
        assert_eq!(v["fixable"], 1, "two import candidates, and a guessed field name: left for a person");
        assert_eq!(v["applied"], 1);
        let after = fs::read_to_string(root.join("c/src/lib.rs")).unwrap();
        assert!(after.contains("let mut v = 1;"));
        assert_eq!(fs::read_to_string(root.join("backup/c/src/lib.rs")).unwrap(), text);
        fs::remove_dir_all(&root).unwrap();
    }
}
