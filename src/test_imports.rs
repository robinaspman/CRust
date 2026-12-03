//! CRust 12.0 — `test-imports`: test modules that call a function of their own file without importing it.
//!
//! A release build never compiles `#[cfg(test)]` code, so a test module with an explicit `use super::{a, b}`
//! list that calls a third function `c(` of the same file only fails when someone runs the tests. The engine
//! had four such modules on 2026-12-01 (field_hygiene, deep_keyword_research, lead_synthesis,
//! business_intelligence), each hiding a fix's tests. This is a text check, no compiler: it reads each
//! `#[cfg(test)] mod … {` block, its `use super::…` names, the functions the file defines outside the block, and
//! reports calls `name(` (not `.name(`, `::name(` or `name!(`) to such a function that the block neither imports
//! nor defines. A module with `use super::*` is fine by definition.
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::path::Path;

/// Functions every module has without a `use` (the std prelude): a file's own `fn drop` (a Drop impl) is not them.
const PRELUDE: &[&str] = &["drop", "Some", "None", "Ok", "Err", "Box", "Vec", "String"];

fn ident_char(c: char) -> bool { c.is_ascii_alphanumeric() || c == '_' }

/// Byte range of the brace block opened at `open` (index of '{'), skipping strings, chars and comments.
fn block_end(src: &str, open: usize) -> Option<usize> {
    let b = src.as_bytes();
    let (mut depth, mut i) = (0i64, open);
    while i < b.len() {
        match b[i] {
            b'/' if b.get(i + 1) == Some(&b'/') => { while i < b.len() && b[i] != b'\n' { i += 1; } }
            b'/' if b.get(i + 1) == Some(&b'*') => { i += 2; while i + 1 < b.len() && !(b[i] == b'*' && b[i + 1] == b'/') { i += 1; } i += 1; }
            b'r' if b.get(i + 1) == Some(&b'#') || (b.get(i + 1) == Some(&b'"') && (i == 0 || !ident_char(b[i - 1] as char))) => {
                // raw string r"…" / r#"…"#
                let mut j = i + 1;
                let mut hashes = 0;
                while b.get(j) == Some(&b'#') { hashes += 1; j += 1; }
                if b.get(j) == Some(&b'"') {
                    let close: String = std::iter::once('"').chain(std::iter::repeat('#').take(hashes)).collect();
                    match src[j + 1..].find(&close) { Some(k) => i = j + 1 + k + close.len() - 1, None => return None }
                }
            }
            b'"' => { i += 1; while i < b.len() && b[i] != b'"' { if b[i] == b'\\' { i += 1; } i += 1; } }
            b'\'' if b.get(i + 2) == Some(&b'\'') || (b.get(i + 1) == Some(&b'\\') && b.get(i + 3) == Some(&b'\'')) => {
                i += if b.get(i + 1) == Some(&b'\\') { 3 } else { 2 };
            }
            b'{' => depth += 1,
            b'}' => { depth -= 1; if depth == 0 { return Some(i); } }
            _ => {}
        }
        i += 1;
    }
    None
}

fn defined_fns(text: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let mut rest = text;
    while let Some(k) = rest.find("fn ") {
        let before_ok = k == 0 || !ident_char(rest[..k].chars().next_back().unwrap_or(' '));
        let after = &rest[k + 3..];
        let name: String = after.chars().take_while(|c| ident_char(*c)).collect();
        if before_ok && !name.is_empty() { out.insert(name); }
        rest = &rest[k + 3..];
    }
    out
}

fn called(text: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if ident_char(chars[i]) && (i == 0 || !ident_char(chars[i - 1])) {
            let start = i;
            while i < chars.len() && ident_char(chars[i]) { i += 1; }
            if chars.get(i) == Some(&'(') {
                let prev = if start > 0 { chars[start - 1] } else { ' ' };
                let prev2 = if start > 1 { chars[start - 2] } else { ' ' };
                let is_method = prev == '.' || (prev == ':' && prev2 == ':');
                let name: String = chars[start..i].iter().collect();
                if !is_method && !name.chars().next().is_some_and(|c| c.is_ascii_digit()) { out.insert(name); }
            }
        } else { i += 1; }
    }
    out
}

fn imported(block: &str) -> (BTreeSet<String>, bool) {
    let mut names = BTreeSet::new();
    let mut glob = false;
    let mut rest = block;
    // Every `use` in the block counts (super::, crate::, self::, a crate's path): only the last segment matters.
    while let Some(k) = rest.find("use ") {
        let before_ok = k == 0 || !ident_char(rest[..k].chars().next_back().unwrap_or(' '));
        let tail = &rest[k + "use ".len()..];
        if !before_ok { rest = tail; continue; }
        let end = tail.find(';').unwrap_or(tail.len());
        let list = &tail[..end];
        if list.trim() == "*" || list.contains("*") { glob = true; }
        for part in list.split(|c: char| c == ',' || c == '{' || c == '}' || c.is_whitespace()) {
            let name = part.rsplit("::").next().unwrap_or("").trim();
            if !name.is_empty() && name.chars().all(ident_char) { names.insert(name.to_string()); }
        }
        rest = &tail[end..];
    }
    (names, glob)
}

pub fn check_source(src: &str) -> Vec<Value> {
    let mut findings = Vec::new();
    let mut search = 0;
    while let Some(k) = src[search..].find("#[cfg(test)]") {
        let at = search + k;
        search = at + 1;
        let after = &src[at..];
        let Some(m) = after.find("mod ") else { continue };
        if after[..m].contains(';') || after[..m].contains("fn ") { continue; } // not a module right after
        let Some(open_rel) = after[m..].find('{') else { continue };
        let open = at + m + open_rel;
        let name: String = after[m + 4..].chars().take_while(|c| ident_char(*c)).collect();
        let Some(close) = block_end(src, open) else { continue };
        let block = &src[open..=close];
        let (imports, glob) = imported(block);
        if glob { continue; }
        let outside: String = format!("{}{}", &src[..open], &src[close + 1..]);
        let file_fns = defined_fns(&outside);
        let own_fns = defined_fns(block);
        let line = src[..open].matches('\n').count() + 1;
        let missing: Vec<String> = called(block).into_iter()
            .filter(|n| file_fns.contains(n) && !imports.contains(n) && !own_fns.contains(n) && !PRELUDE.contains(&n.as_str()))
            .collect();
        if !missing.is_empty() {
            findings.push(json!({"module": name, "line": line, "not_imported": missing}));
        }
    }
    findings
}

pub fn run(files: &[std::path::PathBuf], json_mode: bool) -> Result<i32, String> {
    let mut report = Vec::new();
    for f in files {
        if f.extension().and_then(|e| e.to_str()) != Some("rs") { continue; }
        let text = String::from_utf8_lossy(&crate::engine::read_capped(Path::new(f))?).into_owned();
        for finding in check_source(&text) {
            report.push(json!({"file": f.display().to_string(), "module": finding["module"],
                               "line": finding["line"], "not_imported": finding["not_imported"]}));
        }
    }
    if json_mode {
        println!("{}", json!({"schema_version": 12, "kind": "test_imports", "files": files.len(), "findings": report}));
    } else {
        println!("CRust 12.0 — Test modules calling functions they do not import ({} files)", files.len());
        for r in &report {
            let names: Vec<&str> = r["not_imported"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
            println!("  {}:{} mod {}: {}", r["file"].as_str().unwrap_or("?"), r["line"], r["module"].as_str().unwrap_or("?"), names.join(", "));
        }
        if report.is_empty() { println!("  none found"); }
    }
    Ok(if report.is_empty() { 0 } else { 2 })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SRC: &str = r#"
use regex::Regex;
fn helper(x: u8) -> u8 { x }
fn other() -> &'static str { "}{" }
pub fn imported_one() {}

#[cfg(test)]
mod broken_tests {
    use super::{imported_one, other};
    fn local() {}
    #[test]
    fn t() {
        imported_one();
        local();
        let _ = helper(1); // not imported
        let s = String::from("helper(2)");
        let _ = s.len();
        assert!(other().len() > 0);
        let _ = Regex::new("a").unwrap();
    }
}

#[cfg(test)]
mod glob_tests {
    use super::*;
    #[test]
    fn t() { helper(1); }
}
"#;

    #[test]
    fn a_missing_import_is_named_and_others_are_not() {
        let found = check_source(SRC);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0]["module"], "broken_tests");
        assert_eq!(found[0]["not_imported"], json!(["helper"]));
    }

    #[test]
    fn crate_paths_globs_and_the_prelude_count_as_in_scope() {
        let src = "fn resolve() {}\nfn drop(_x: u8) {}\nfn g() {}\n#[cfg(test)]\nmod m {\n    use crate::frontier::resolve;\n    #[test]\n    fn t() { resolve(); drop(1u8); }\n}\n#[cfg(test)]\nmod n {\n    use crate::x::*;\n    fn t() { g(); }\n}\n";
        assert!(check_source(src).is_empty());
    }

    #[test]
    fn braces_inside_strings_do_not_end_a_block() {
        let src = "fn a() {}\n#[cfg(test)]\nmod m {\n    use super::{b};\n    fn t() { let _ = \"}\"; a(); }\n}\nfn b() {}\n";
        let found = check_source(src);
        assert_eq!(found[0]["not_imported"], json!(["a"]));
    }
}
