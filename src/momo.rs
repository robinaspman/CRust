//! CRust 12.11 — `momo`: generic only to convert an argument, compiled once instead of once per caller type.
//!
//! `pub fn f(path: impl AsRef<Path>) -> R { let path = path.as_ref(); …work… }` is a generic function: rustc
//! compiles its whole body again for every argument type a caller passes (`&str`, `String`, `PathBuf` …), in
//! every crate that calls it, and ships the body in the crate's metadata, so an edit to the work is an edit to
//! the public API (Relink Don't Rebuild's "header style"). The fix the ecosystem uses (the `momo` crate,
//! std's own `fs::read` → `fn inner(path: &Path)`): a thin generic wrapper that converts and calls a private
//! non-generic function holding the work.
//!
//! `--apply` rewrites the functions it can prove simple: one `impl AsRef<X>` / `impl Into<X>` parameter, the
//! body's first statement `let p = p.as_ref();` (or `.into()`), no other generics or where clause, not
//! async/unsafe/const, not inside a trait or a trait impl (no room for a helper there), simple parameter
//! names, and a return type without `&` (a new reference parameter could change lifetime elision). Each file
//! is backed up first; the rest is listed.
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq)]
pub struct Candidate {
    pub name: String,
    pub line: usize,
    pub body_lines: usize,
    pub param: String,
    pub conversion: String,
}

fn indent_of(l: &str) -> &str {
    &l[..l.len() - l.trim_start().len()]
}

/// The enclosing item of line `i` (the nearest line above with less indentation), trimmed.
fn enclosing(lines: &[&str], i: usize) -> Option<String> {
    let ind = indent_of(lines[i]).len();
    if ind == 0 {
        return None;
    }
    lines[..i].iter().rev().find(|l| !l.trim().is_empty() && indent_of(l).len() < ind).map(|l| l.trim().to_string())
}

/// Splits `a: A, mut b: B<C, D>, self` at top-level commas.
fn split_params(s: &str) -> Vec<String> {
    let (mut out, mut depth, mut cur) = (Vec::new(), 0i32, String::new());
    for c in s.chars() {
        match c {
            '<' | '(' | '[' => depth += 1,
            '>' | ')' | ']' => depth -= 1,
            ',' if depth == 0 => {
                if !cur.trim().is_empty() {
                    out.push(cur.trim().to_string());
                }
                cur.clear();
                continue;
            }
            _ => {}
        }
        cur.push(c);
    }
    if !cur.trim().is_empty() {
        out.push(cur.trim().to_string());
    }
    out
}

struct Parsed {
    indent: String,
    head_lines: usize,
    name: String,
    params: Vec<String>,
    ret: String,
    body_start: usize,
    close: usize,
}

/// A function starting at line `i`: its signature (up to the `{` ending it) and the line of its closing brace.
fn parse_fn(lines: &[&str], i: usize) -> Option<Parsed> {
    let l = lines[i];
    let t = l.trim_start();
    let rest = t.strip_prefix("pub fn ").or_else(|| t.strip_prefix("pub(crate) fn ")).or_else(|| t.strip_prefix("fn "))?;
    let name: String = rest.chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
    if name.is_empty() || !rest[name.len()..].starts_with('(') {
        return None; // generics after the name (or none of this shape)
    }
    // the signature: lines until one ends with `{`
    let mut sig = String::new();
    let mut end = i;
    loop {
        sig.push_str(lines.get(end)?.trim());
        sig.push(' ');
        if lines[end].trim_end().ends_with('{') {
            break;
        }
        if end - i > 12 {
            return None;
        }
        end += 1;
    }
    if sig.contains(" where ") {
        return None;
    }
    let open = sig.find('(')?;
    let mut depth = 0i32;
    let mut close_paren = None;
    for (k, c) in sig.char_indices().skip(open) {
        match c {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    close_paren = Some(k);
                    break;
                }
            }
            _ => {}
        }
    }
    let close_paren = close_paren?;
    let params = split_params(&sig[open + 1..close_paren]);
    let ret = sig[close_paren + 1..].trim().trim_end_matches('{').trim().to_string();
    if ret.contains("where") {
        return None;
    }
    let indent = indent_of(l).to_string();
    let close = lines.iter().enumerate().skip(end + 1).find(|(_, x)| **x == format!("{indent}}}")).map(|(k, _)| k)?;
    Some(Parsed { indent, head_lines: end - i + 1, name, params, ret, body_start: end + 1, close })
}

/// The conversion parameter (`name`, `X`, "as_ref"/"into") when exactly one parameter is `impl AsRef<X>` /
/// `impl Into<X>` and every other one is a plain `name: Type` (or self).
fn conversion(params: &[String]) -> Option<(String, String, &'static str)> {
    let mut found = None;
    for p in params {
        if p == "self" || p == "&self" || p == "&mut self" || p == "mut self" {
            continue;
        }
        let (pat, ty) = p.split_once(':')?;
        let pat = pat.trim().trim_start_matches("mut ").trim();
        if !pat.chars().all(|c| c.is_alphanumeric() || c == '_') {
            return None;
        }
        let ty = ty.trim();
        for (prefix, how) in [("impl AsRef<", "as_ref"), ("impl Into<", "into")] {
            if let Some(inner) = ty.strip_prefix(prefix).and_then(|r| r.strip_suffix('>')) {
                if found.is_some() {
                    return None;
                }
                found = Some((pat.to_string(), inner.to_string(), how));
            }
        }
        if ty.contains("impl ") && found.as_ref().map_or(true, |(n, _, _)| n != pat) {
            return None;
        }
    }
    found
}

/// The functions of a file the rewrite applies to.
pub fn candidates(src: &str, min_body: usize) -> Vec<Candidate> {
    let lines: Vec<&str> = src.lines().collect();
    let mut out = Vec::new();
    for i in 0..lines.len() {
        let t = lines[i].trim_start();
        if !(t.starts_with("pub fn ") || t.starts_with("pub(crate) fn ") || t.starts_with("fn ")) {
            continue;
        }
        if let Some(enc) = enclosing(&lines, i) {
            let in_trait = enc.starts_with("trait ") || enc.starts_with("pub trait ") || enc.starts_with("pub(crate) trait ");
            let trait_impl = enc.starts_with("impl") && enc.contains(" for ");
            if in_trait || trait_impl || !(enc.starts_with("impl") || enc.starts_with("mod ") || enc.starts_with("pub mod ")) {
                continue;
            }
        }
        let Some(f) = parse_fn(&lines, i) else { continue };
        if f.ret.contains('&') {
            continue;
        }
        let Some((param, ty, how)) = conversion(&f.params) else { continue };
        let first = lines[f.body_start..f.close].iter().map(|l| l.trim()).find(|l| !l.is_empty()).unwrap_or("");
        let plain = format!("let {param} = {param}.{how}();");
        let typed = first.starts_with(&format!("let {param}: ")) && first.ends_with(&format!(" = {param}.{how}();"));
        if first != plain && !typed {
            continue;
        }
        let body = f.close - f.body_start;
        // a helper of that name exists already: the split would clash with it
        let taken = src.contains(&format!("fn {}_inner(", f.name));
        if body >= min_body && !taken {
            out.push(Candidate { name: f.name.clone(), line: i + 1, body_lines: body, param, conversion: format!("{how} {ty}") });
        }
    }
    out
}

/// The file with every candidate split into a thin wrapper and a private `<name>_inner`.
pub fn rewrite(src: &str, min_body: usize) -> (String, usize) {
    let lines: Vec<&str> = src.lines().collect();
    let found = candidates(src, min_body);
    let at: BTreeMap<usize, Candidate> = found.iter().map(|c| (c.line - 1, c.clone())).collect();
    let mut out: Vec<String> = Vec::with_capacity(lines.len() + found.len() * 8);
    let mut i = 0;
    let mut done = 0;
    while i < lines.len() {
        let Some(c) = at.get(&i) else {
            out.push(lines[i].to_string());
            i += 1;
            continue;
        };
        let f = parse_fn(&lines, i).expect("candidate parses");
        let (_, ty, how) = conversion(&f.params).expect("candidate converts");
        let inner_ty = if how == "as_ref" { format!("&{ty}") } else { ty.clone() };
        // the typed first line (`let p: &Path = p.as_ref();`) names the inner type itself
        let first = lines[f.body_start..f.close].iter().position(|l| !l.trim().is_empty()).map(|p| p + f.body_start).unwrap();
        let first_text = lines[first].trim();
        let inner_ty = first_text.strip_prefix(&format!("let {}: ", c.param))
            .and_then(|r| r.split_once(" = ")).map(|(t, _)| t.to_string()).unwrap_or(inner_ty);
        let method = f.params.iter().any(|p| p.ends_with("self"));
        let args: Vec<String> = f.params.iter().filter(|p| !p.ends_with("self")).map(|p| {
            let n = p.split_once(':').map(|(a, _)| a.trim().trim_start_matches("mut ").trim().to_string()).unwrap_or_default();
            if n == c.param { format!("{n}.{how}()") } else { n }
        }).collect();
        let inner_params: Vec<String> = f.params.iter().map(|p| {
            match p.split_once(':') {
                Some((pat, _)) if pat.trim().trim_start_matches("mut ").trim() == c.param => format!("{}: {inner_ty}", c.param),
                _ => p.clone(),
            }
        }).collect();
        let ind = &f.indent;
        // the wrapper: the original signature lines, then the call
        for l in &lines[i..i + f.head_lines] {
            out.push((*l).to_string());
        }
        // in an impl block the helper is an associated item: `self.` for a method, `Self::` without self
        let in_impl = enclosing(&lines, i).is_some_and(|e| e.starts_with("impl"));
        let path = if method { "self." } else if in_impl { "Self::" } else { "" };
        let call = format!("{path}{}_inner({})", f.name, args.join(", "));
        out.push(format!("{ind}    {call}"));
        out.push(format!("{ind}}}"));
        out.push(String::new());
        out.push(format!("{ind}// the work, compiled once (not once per caller's argument type): CRust momo"));
        let ret = if f.ret.is_empty() { String::new() } else { format!(" {}", f.ret) };
        out.push(format!("{ind}fn {}_inner({}){ret} {{", f.name, inner_params.join(", ")));
        for (k, l) in lines.iter().enumerate().take(f.close).skip(f.body_start) {
            if k != first {
                out.push((*l).to_string());
            }
        }
        out.push(format!("{ind}}}"));
        i = f.close + 1;
        done += 1;
    }
    let mut text = out.join("\n");
    if src.ends_with('\n') {
        text.push('\n');
    }
    (text, done)
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else { return };
    for e in entries.flatten() {
        let p = e.path();
        let Ok(kind) = e.file_type() else { continue };
        if kind.is_dir() {
            let n = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            if n != "target" && n != "tests" && n != "benches" && !n.starts_with('.') {
                rust_files(&p, out);
            }
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

pub fn run(root: &Path, min_body: usize, apply: bool, backup: &Path, top: usize, members: Option<&[PathBuf]>) -> Result<Value, String> {
    let mut files = Vec::new();
    rust_files(root, &mut files);
    // only code the workspace builds: an excluded or retired crate can't be checked after a rewrite
    if let Some(dirs) = members {
        let canon = |p: &Path| fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
        let dirs: Vec<PathBuf> = dirs.iter().map(|d| canon(d)).collect();
        files.retain(|f| { let f = canon(f); dirs.iter().any(|d| f.starts_with(d)) });
    }
    let mut rows = Vec::new();
    let (mut rewritten, mut lines_total) = (0usize, 0usize);
    for f in files {
        let Ok(src) = fs::read_to_string(&f) else { continue };
        let found = candidates(&src, min_body);
        if found.is_empty() {
            continue;
        }
        let rel = f.strip_prefix(root).unwrap_or(&f).display().to_string();
        for c in &found {
            lines_total += c.body_lines;
            rows.push(json!({"file": rel, "line": c.line, "fn": c.name, "body_lines": c.body_lines, "conversion": c.conversion}));
        }
        if apply {
            let keep = backup.join(&rel);
            if let Some(d) = keep.parent() {
                fs::create_dir_all(d).map_err(|e| e.to_string())?;
            }
            fs::write(&keep, &src).map_err(|e| e.to_string())?;
            let (new, n) = rewrite(&src, min_body);
            fs::write(&f, new).map_err(|e| format!("{}: {e}", f.display()))?;
            rewritten += n;
        }
    }
    rows.sort_by(|a, b| b["body_lines"].as_u64().cmp(&a["body_lines"].as_u64()));
    Ok(json!({"kind": "momo", "root": root.display().to_string(), "candidates": rows.len(), "body_lines": lines_total,
              "rewritten": rewritten, "applied": apply, "items": rows.into_iter().take(top).collect::<Vec<_>>()}))
}

pub fn render(v: &Value) {
    println!("CRust 12.11 — momo: {} functions generic only to convert an argument ({} body lines compiled per caller type){}",
        v["candidates"], v["body_lines"], if v["applied"] == true { format!("; {} rewritten", v["rewritten"]) } else { " (plan; --apply rewrites)".into() });
    for i in v["items"].as_array().into_iter().flatten() {
        println!("  {:>5} lines  {}  ({}:{}, {})", i["body_lines"], i["fn"].as_str().unwrap_or("?"),
            i["file"].as_str().unwrap_or("?"), i["line"], i["conversion"].as_str().unwrap_or(""));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FREE: &str = "use std::path::Path;\n\npub fn load(path: impl AsRef<Path>, strict: bool) -> Result<u32, String> {\n    let path = path.as_ref();\n    let a = 1;\n    let b = 2;\n    Ok(a + b)\n}\n";

    #[test]
    fn a_free_function_becomes_a_wrapper_and_a_private_inner() {
        assert_eq!(candidates(FREE, 2).len(), 1);
        let (out, n) = rewrite(FREE, 2);
        assert_eq!(n, 1);
        assert!(out.contains("pub fn load(path: impl AsRef<Path>, strict: bool) -> Result<u32, String> {\n    load_inner(path.as_ref(), strict)\n}"), "{out}");
        assert!(out.contains("fn load_inner(path: &Path, strict: bool) -> Result<u32, String> {\n    let a = 1;"), "{out}");
        assert!(!out.contains("let path = path.as_ref();"));
    }

    #[test]
    fn a_method_calls_its_inner_through_self_and_into_takes_the_owned_type() {
        let src = "impl Store {\n    pub fn put(&self, key: impl Into<String>) -> u32 {\n        let key = key.into();\n        let n = key.len();\n        n as u32\n    }\n}\n";
        let (out, n) = rewrite(src, 2);
        assert_eq!(n, 1);
        assert!(out.contains("        self.put_inner(key.into())\n    }"), "{out}");
        assert!(out.contains("    fn put_inner(&self, key: String) -> u32 {"), "{out}");
    }

    #[test]
    fn an_associated_function_calls_its_inner_through_self_type() {
        let src = "impl Lease {\n    pub fn seal(id: impl Into<String>) -> Lease {\n        let id = id.into();\n        let n = 1;\n        Lease { id, n }\n    }\n}\n";
        let (out, n) = rewrite(src, 2);
        assert_eq!(n, 1);
        assert!(out.contains("        Self::seal_inner(id.into())\n    }"), "{out}");
        assert!(out.contains("    fn seal_inner(id: String) -> Lease {"), "{out}");
    }

    #[test]
    fn what_cannot_be_split_safely_is_left_alone() {
        let trait_impl = "impl Loader for Disk {\n    fn load(&self, p: impl AsRef<Path>) -> u32 {\n        let p = p.as_ref();\n        1\n    }\n}\n";
        assert!(candidates(trait_impl, 1).is_empty(), "no helper fits in a trait impl");
        let borrowed = "pub fn name(p: impl AsRef<Path>) -> &str {\n    let p = p.as_ref();\n    \"x\"\n}\n";
        assert!(candidates(borrowed, 1).is_empty(), "a borrowed return could change lifetimes");
        let two = "pub fn f(a: impl AsRef<Path>, b: impl AsRef<Path>) -> u32 {\n    let a = a.as_ref();\n    1\n}\n";
        assert!(candidates(two, 1).is_empty());
        let late = "pub fn f(a: impl AsRef<Path>) -> u32 {\n    let x = 1;\n    let a = a.as_ref();\n    x\n}\n";
        assert!(candidates(late, 1).is_empty(), "the conversion must come first");
        let generic = "pub fn f<T: Clone>(a: impl AsRef<Path>, t: T) -> u32 {\n    let a = a.as_ref();\n    1\n}\n";
        assert!(candidates(generic, 1).is_empty());
        let clash = "pub fn f(a: impl AsRef<Path>) -> u32 {\n    let a = a.as_ref();\n    1\n}\nfn f_inner(a: &Path) -> u32 { 2 }\n";
        assert!(candidates(clash, 1).is_empty(), "an existing f_inner is not overwritten");
    }
}
