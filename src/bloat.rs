//! CRust 12.15 — `bloat BINARY`: which crates make a binary big, read from its ELF symbol table (the method of
//! cargo-bloat and twiggy, both among the 116 repositories; no code taken from them). No dependency: the ELF64
//! little-endian header, section table, `.symtab`/`.strtab` are read directly. A stripped binary has no `.symtab`;
//! then only section sizes are given.
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::Path;

fn u16le(b: &[u8], o: usize) -> Option<u64> {
    b.get(o..o + 2).map(|s| u16::from_le_bytes([s[0], s[1]]) as u64)
}
fn u32le(b: &[u8], o: usize) -> Option<u64> {
    b.get(o..o + 4).map(|s| u32::from_le_bytes(s.try_into().unwrap()) as u64)
}
fn u64le(b: &[u8], o: usize) -> Option<u64> {
    b.get(o..o + 8).map(|s| u64::from_le_bytes(s.try_into().unwrap()))
}

struct Section {
    name: String,
    kind: u64,
    offset: u64,
    size: u64,
    link: u64,
    entsize: u64,
}

fn cstr(b: &[u8], at: usize) -> String {
    let end = b[at.min(b.len())..].iter().position(|&c| c == 0).map_or(b.len(), |p| at + p);
    String::from_utf8_lossy(&b[at.min(b.len())..end]).into_owned()
}

fn sections(b: &[u8]) -> Result<Vec<Section>, String> {
    if b.get(0..4) != Some(b"\x7fELF") {
        return Err("not an ELF file".into());
    }
    if b.get(4) != Some(&2) || b.get(5) != Some(&1) {
        return Err("only 64-bit little-endian ELF is read".into());
    }
    let shoff = u64le(b, 0x28).ok_or("truncated header")? as usize;
    let shentsize = u16le(b, 0x3A).ok_or("truncated header")? as usize;
    let shnum = u16le(b, 0x3C).ok_or("truncated header")? as usize;
    let shstrndx = u16le(b, 0x3E).ok_or("truncated header")? as usize;
    let mut raw = Vec::with_capacity(shnum);
    for i in 0..shnum {
        let o = shoff + i * shentsize;
        raw.push((
            u32le(b, o).ok_or("truncated section table")?,
            u32le(b, o + 4).ok_or("truncated section table")?,
            u64le(b, o + 0x18).ok_or("truncated section table")?,
            u64le(b, o + 0x20).ok_or("truncated section table")?,
            u32le(b, o + 0x28).ok_or("truncated section table")?,
            u64le(b, o + 0x38).ok_or("truncated section table")?,
        ));
    }
    let names_at = raw.get(shstrndx).map(|r| r.2 as usize).ok_or("no section-name table")?;
    Ok(raw
        .into_iter()
        .map(|(name, kind, offset, size, link, entsize)| Section {
            name: cstr(b, names_at + name as usize),
            kind,
            offset,
            size,
            link,
            entsize,
        })
        .collect())
}

/// The crate a symbol belongs to: the first path segment of a legacy (`_ZN…`) or v0 (`_R…`) Rust mangled name;
/// `<impl …>` blocks (`_ZN<len>_$LT$…`) take the crate of the implementing type; anything else is C/C++/std-sys.
pub fn crate_of(symbol: &str) -> String {
    if let Some(rest) = symbol.strip_prefix("_ZN") {
        // Legacy mangling: <len><segment>… with `$LT$`, `$RF$`, `$u20$` … escapes. The crate is the first
        // `name..` path in the decoded first segment: `<&mut serde_json..Value as core..fmt..Debug>` → serde_json.
        let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
        if let Ok(len) = digits.parse::<usize>() {
            let seg = rest
                .get(digits.len()..digits.len() + len)
                .unwrap_or_else(|| rest.get(digits.len()..).unwrap_or(""));
            if let Some(name) = first_path_crate(&decode_legacy(seg)) {
                return name;
            }
            let plain: String = seg.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
            if !plain.is_empty() && !plain.starts_with('_') {
                return plain;
            }
        }
        return "[rust]".into();
    }
    if let Some(rest) = symbol.strip_prefix("_R") {
        // v0: …C<disambiguator>?<len><ident>; take the first crate root
        if let Some(pos) = rest.find('C') {
            let tail = &rest[pos + 1..];
            let tail = tail.strip_prefix('s').map(|t| t.trim_start_matches(|c: char| c.is_ascii_alphanumeric() && c != '_').trim_start_matches('_')).unwrap_or(tail);
            let digits: String = tail.chars().take_while(char::is_ascii_digit).collect();
            if let Ok(len) = digits.parse::<usize>() {
                if let Some(name) = tail.get(digits.len()..digits.len() + len) {
                    return name.to_string();
                }
            }
        }
        return "[rust]".into();
    }
    "[C/C++ and runtime]".into()
}

/// `…17h0123456789abcdefE` → `…` (the legacy symbol hash that tells monomorphised copies apart).
fn strip_hash(sym: &str) -> String {
    // LLVM renames local copies after the hash (`…17h<hash>E.llvm.1234`, `.cold`, `.lto_priv.0`): the hash is the
    // part before the first '.' that follows it, so those suffixes are dropped first.
    let sym = match sym.find("E.") {
        Some(at) if sym.starts_with("_ZN") => &sym[..=at],
        _ => sym,
    };
    if let Some(at) = sym.rfind("17h") {
        let tail = &sym[at + 3..];
        if tail.len() == 17 && tail.ends_with('E') && tail[..16].chars().all(|c| c.is_ascii_hexdigit()) {
            return sym[..at].to_string();
        }
    }
    sym.to_string()
}

/// A readable path from a legacy name without its hash: `_ZN<len>seg<len>seg…` → `seg::seg`.
fn demangle_legacy(sym: &str) -> String {
    let Some(mut rest) = sym.strip_prefix("_ZN") else { return sym.to_string() };
    let mut parts = Vec::new();
    while let Some(first) = rest.chars().next().filter(char::is_ascii_digit) {
        let _ = first;
        let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
        let Ok(len) = digits.parse::<usize>() else { break };
        let Some(seg) = rest.get(digits.len()..digits.len() + len) else { break };
        let part = decode_legacy(seg).replace("..", "::");
        // `_$LT$…` (an impl block) decodes as `_<…`: the underscore only keeps the segment an identifier
        parts.push(part.strip_prefix("_<").map_or(part.clone(), |t| format!("<{t}")));
        rest = &rest[digits.len() + len..];
    }
    if parts.is_empty() { sym.to_string() } else { parts.join("::") }
}

fn decode_legacy(seg: &str) -> String {
    let mut out = seg.to_string();
    for (from, to) in [("$LT$", "<"), ("$GT$", ">"), ("$RF$", "&"), ("$BP$", "*"), ("$C$", ","), ("$u20$", " "),
                       ("$u27$", "'"), ("$u5b$", "["), ("$u5d$", "]"), ("$u7b$", "{"), ("$u7d$", "}"), ("$u7e$", "~"),
                       ("$SP$", "@")] {
        out = out.replace(from, to);
    }
    out
}

/// The first `ident..` in a decoded segment, skipping generic parameters (`T`, `mut`, `dyn`).
fn first_path_crate(decoded: &str) -> Option<String> {
    let bytes: Vec<char> = decoded.chars().collect();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i].is_ascii_alphabetic() || bytes[i] == '_' {
            let start = i;
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == '_') {
                i += 1;
            }
            let word: String = bytes[start..i].iter().collect();
            if bytes.get(i) == Some(&'.') && bytes.get(i + 1) == Some(&'.') && !word.starts_with('_') {
                return Some(word);
            }
        } else {
            i += 1;
        }
    }
    None
}

/// Everything read from one binary: totals, every crate and every generic function (not cut to a top list).
pub struct Profile {
    pub file_bytes: u64,
    pub text_bytes: u64,
    pub symbols_read: bool,
    pub counted: u64,
    pub crates: BTreeMap<String, (u64, u64)>,
    /// hash-less symbol → (bytes, copies, crate)
    pub generic: BTreeMap<String, (u64, u64, String)>,
    pub biggest: Vec<(u64, String, String)>,
    pub sections: Vec<(String, u64)>,
}

pub fn profile(path: &Path) -> Result<Profile, String> {
    let b = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let secs = sections(&b)?;
    let text = secs.iter().find(|s| s.name == ".text").map_or(0, |s| s.size);
    let mut by_section: Vec<(String, u64)> = secs
        .iter()
        .filter(|s| s.size > 0 && s.kind != 8) // SHT_NOBITS takes no file space
        .map(|s| (s.name.clone(), s.size))
        .collect();
    by_section.sort_by(|a, b| b.1.cmp(&a.1));
    let symtab = secs.iter().find(|s| s.kind == 2); // SHT_SYMTAB
    let mut crates: BTreeMap<String, (u64, u64)> = BTreeMap::new();
    let mut biggest: Vec<(u64, String, String)> = Vec::new();
    let mut counted = 0u64;
    if let Some(st) = symtab {
        let strtab = secs.get(st.link as usize).ok_or("symbol table without names")?;
        let ent = if st.entsize == 0 { 24 } else { st.entsize } as usize;
        let n = st.size as usize / ent;
        for i in 0..n {
            let o = st.offset as usize + i * ent;
            let (Some(name), Some(info), Some(size)) = (u32le(&b, o), b.get(o + 4), u64le(&b, o + 16)) else { break };
            if info & 0xf != 2 || size == 0 {
                continue; // functions only (STT_FUNC): code size
            }
            let sym = cstr(&b, strtab.offset as usize + name as usize);
            let krate = crate_of(&sym);
            let e = crates.entry(krate.clone()).or_default();
            e.0 += size;
            e.1 += 1;
            counted += size;
            biggest.push((size, krate, sym));
        }
    }
    // Monomorphisation: one generic function compiled per type has the same legacy name with another hash
    // (`…deserialize_struct17h8831…E`, `…17h19b2…E`): grouped without the hash, copies and bytes summed.
    let mut generic: BTreeMap<String, (u64, u64, String)> = BTreeMap::new();
    for (size, krate, sym) in &biggest {
        let key = strip_hash(sym);
        let e = generic.entry(key).or_insert((0, 0, krate.clone()));
        e.0 += size;
        e.1 += 1;
    }
    biggest.sort_by(|a, b| b.0.cmp(&a.0));
    Ok(Profile {
        file_bytes: b.len() as u64,
        text_bytes: text,
        symbols_read: symtab.is_some(),
        counted,
        crates,
        generic,
        biggest,
        sections: by_section,
    })
}

pub fn analyse(path: &Path, top: usize) -> Result<Value, String> {
    let p = profile(path)?;
    let text = p.text_bytes;
    let mut copies: Vec<(&String, &(u64, u64, String))> = p.generic.iter().filter(|(_, v)| v.1 >= 2).collect();
    copies.sort_by(|a, b| b.1 .0.cmp(&a.1 .0));
    let mut ranked: Vec<(&String, &(u64, u64))> = p.crates.iter().collect();
    ranked.sort_by(|a, b| b.1 .0.cmp(&a.1 .0));
    Ok(json!({
        "schema_version": 12, "kind": "bloat", "binary": path.display().to_string(), "file_bytes": p.file_bytes,
        "text_bytes": text, "symbols_read": p.symbols_read, "function_bytes_counted": p.counted,
        "crates": ranked.iter().take(top).map(|(k, (bytes, fns))| json!({
            "crate": k, "bytes": bytes, "functions": fns,
            "share_of_text": if text > 0 { (*bytes as f64 / text as f64 * 1000.0).round() / 10.0 } else { 0.0 }
        })).collect::<Vec<_>>(),
        "largest_functions": p.biggest.iter().take(top).map(|(s, k, n)| json!({"bytes": s, "crate": k, "symbol": n.chars().take(160).collect::<String>()})).collect::<Vec<_>>(),
        "monomorphised": copies.iter().take(top).map(|(name, (bytes, n, k))| json!({
            "function": demangle_legacy(name), "copies": n, "bytes": bytes, "crate": k})).collect::<Vec<_>>(),
        "sections": p.sections.iter().take(12).map(|(n, s)| json!({"section": n, "bytes": s})).collect::<Vec<_>>(),
        "hint": if !p.symbols_read { "stripped: build with strip = false (or keep a copy before stripping) to see crates" } else { "" },
    }))
}

/// Two builds of a binary side by side: what a change did to code size, per crate and per generic function
/// (copies gained or lost). The way to measure a measure such as reading JSON through one serde_json reader.
pub fn compare(before: &Path, after: &Path, top: usize) -> Result<Value, String> {
    let (a, b) = (profile(before)?, profile(after)?);
    let delta = |x: u64, y: u64| y as i64 - x as i64;
    let mut crates: Vec<(String, i64, u64, u64)> = a.crates.keys().chain(b.crates.keys())
        .collect::<std::collections::BTreeSet<_>>().into_iter()
        .map(|k| {
            let (x, y) = (a.crates.get(k).map_or(0, |v| v.0), b.crates.get(k).map_or(0, |v| v.0));
            (k.clone(), delta(x, y), x, y)
        })
        .filter(|row| row.1 != 0)
        .collect();
    crates.sort_by(|x, y| y.1.abs().cmp(&x.1.abs()));
    let mut generic: Vec<(String, i64, i64, u64)> = a.generic.keys().chain(b.generic.keys())
        .collect::<std::collections::BTreeSet<_>>().into_iter()
        .map(|k| {
            let (x, y) = (a.generic.get(k), b.generic.get(k));
            let bytes = delta(x.map_or(0, |v| v.0), y.map_or(0, |v| v.0));
            let copies = y.map_or(0, |v| v.1) as i64 - x.map_or(0, |v| v.1) as i64;
            (k.clone(), bytes, copies, y.map_or(0, |v| v.1))
        })
        .filter(|row| row.2 != 0 && row.3.max(1) >= 1)
        .collect();
    generic.sort_by(|x, y| y.1.abs().cmp(&x.1.abs()));
    Ok(json!({
        "schema_version": 12, "kind": "bloat-compare",
        "before": before.display().to_string(), "after": after.display().to_string(),
        "file_bytes": {"before": a.file_bytes, "after": b.file_bytes, "delta": delta(a.file_bytes, b.file_bytes)},
        "text_bytes": {"before": a.text_bytes, "after": b.text_bytes, "delta": delta(a.text_bytes, b.text_bytes)},
        "crates": crates.iter().take(top).map(|(k, d, x, y)| json!({"crate": k, "delta": d, "before": x, "after": y})).collect::<Vec<_>>(),
        "monomorphised": generic.iter().take(top).map(|(k, d, c, now)| json!({
            "function": demangle_legacy(k), "bytes_delta": d, "copies_delta": c, "copies_after": now})).collect::<Vec<_>>(),
    }))
}

pub fn render_compare(v: &Value) {
    let mib = |x: &Value| x.as_i64().unwrap_or(0) as f64 / 1_048_576.0;
    // the last two parts of each path (the build's folder and the binary): the full paths filled two lines (the JSON
    // keeps them whole)
    let short = |x: &Value| {
        let path = x.as_str().unwrap_or("?");
        let parts: Vec<&str> = path.rsplit('/').take(2).collect();
        parts.into_iter().rev().collect::<Vec<_>>().join("/")
    };
    println!("CRust bloat compare — {} → {}", short(&v["before"]), short(&v["after"]));
    println!("  file {:+.2} MiB · .text {:+.2} MiB", mib(&v["file_bytes"]["delta"]), mib(&v["text_bytes"]["delta"]));
    println!("\n  crates that changed:");
    for c in v["crates"].as_array().into_iter().flatten() {
        println!("    {:>+9.3} MiB  {}", mib(&c["delta"]), c["crate"].as_str().unwrap_or(""));
    }
    println!("\n  generic functions (copies):");
    for g in v["monomorphised"].as_array().into_iter().flatten() {
        println!("    {:>+9.3} MiB  {:>+6} copies (now {})  {}", mib(&g["bytes_delta"]), g["copies_delta"], g["copies_after"],
                 g["function"].as_str().unwrap_or("").chars().take(110).collect::<String>());
    }
}

pub fn render(v: &Value) {
    let mb = |x: &Value| x.as_u64().unwrap_or(0) as f64 / 1_048_576.0;
    println!("CRust bloat — {}: {:.1} MiB file, .text {:.1} MiB", v["binary"].as_str().unwrap_or("?"), mb(&v["file_bytes"]), mb(&v["text_bytes"]));
    if !v["symbols_read"].as_bool().unwrap_or(false) {
        println!("  {}", v["hint"].as_str().unwrap_or(""));
    }
    println!("\n  crates by code size:");
    for c in v["crates"].as_array().into_iter().flatten() {
        println!("    {:>8.2} MiB  {:>5.1}%  {:>7} fns  {}", mb(&c["bytes"]), c["share_of_text"].as_f64().unwrap_or(0.0), c["functions"], c["crate"].as_str().unwrap_or(""));
    }
    println!("\n  largest functions:");
    for f in v["largest_functions"].as_array().into_iter().flatten().take(10) {
        println!("    {:>8} B  {}  {}", f["bytes"], f["crate"].as_str().unwrap_or(""), f["symbol"].as_str().unwrap_or(""));
    }
    println!("\n  generic functions compiled once per type (monomorphised):");
    for g in v["monomorphised"].as_array().into_iter().flatten().take(10) {
        println!("    {:>8.2} MiB  {:>5} copies  {}", mb(&g["bytes"]), g["copies"], g["function"].as_str().unwrap_or("").chars().take(120).collect::<String>());
    }
    println!("\n  sections:");
    for s in v["sections"].as_array().into_iter().flatten().take(8) {
        println!("    {:>8.2} MiB  {}", mb(&s["bytes"]), s["section"].as_str().unwrap_or(""));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crates_come_from_mangled_names() {
        assert_eq!(crate_of("_ZN5tokio7runtime4task3raw7poll_fn17h0123456789abcdefE"), "tokio");
        assert_eq!(crate_of("_ZN104_$LT$serde_json..value..Value$u20$as$u20$core..fmt..Debug$GT$3fmt17h1E"), "serde_json");
        assert_eq!(crate_of("_RNvCs1234_5regex4main"), "regex");
        assert_eq!(crate_of("memcpy"), "[C/C++ and runtime]");
        assert_eq!(crate_of("_ZN77_$LT$$RF$mut$u20$serde_json..de..Deserializer$LT$R$GT$$u20$as$u20$core..Debug$GT$3fmt17h1E"), "serde_json");
    }

    #[test]
    fn hashes_are_stripped_and_names_read() {
        let a = "_ZN98_$LT$$RF$mut$u20$serde_json..de..Deserializer$LT$R$GT$$u20$as$u20$serde_core..de..Deserializer$GT$18deserialize_struct17h8831cb371287512aE";
        let b = "_ZN98_$LT$$RF$mut$u20$serde_json..de..Deserializer$LT$R$GT$$u20$as$u20$serde_core..de..Deserializer$GT$18deserialize_struct17h19b2d1ee87d47cdcE";
        assert_eq!(strip_hash(a), strip_hash(b));
        assert_eq!(demangle_legacy(&strip_hash(a)),
                   "<&mut serde_json::de::Deserializer<R> as serde_core::de::Deserializer>::deserialize_struct");
        assert_eq!(strip_hash("memcpy"), "memcpy");
        assert_eq!(strip_hash(&format!("{a}.llvm.1234567890")), strip_hash(a), "LLVM's local suffix is not part of the name");
    }

    #[test]
    fn a_binary_compared_with_itself_has_no_change() {
        let me = std::env::current_exe().unwrap();
        let v = compare(&me, &me, 10).unwrap();
        assert_eq!(v["file_bytes"]["delta"], 0);
        assert!(v["crates"].as_array().unwrap().is_empty());
        assert!(v["monomorphised"].as_array().unwrap().is_empty());
    }

    #[test]
    fn non_elf_is_refused() {
        let p = std::env::temp_dir().join(format!("crust-bloat-{}.bin", std::process::id()));
        std::fs::write(&p, b"MZ not an elf").unwrap();
        assert!(analyse(&p, 5).unwrap_err().contains("ELF"));
        std::fs::remove_file(&p).ok();
    }

    #[test]
    fn its_own_test_binary_is_read() {
        // the running test executable is an ELF on Linux, with symbols in a debug test build
        let me = std::env::current_exe().unwrap();
        let v = analyse(&me, 10).unwrap();
        assert!(v["text_bytes"].as_u64().unwrap() > 0);
        if v["symbols_read"].as_bool().unwrap() {
            assert!(v["crates"].as_array().unwrap().iter().any(|c| c["crate"] == "cargo_crust" || c["crate"] == "std" || c["crate"] == "core"));
        }
    }
}
