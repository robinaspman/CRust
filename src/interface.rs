//! CRust 10.0: conservative, OFFLINE comparison of user-supplied compiler-interface
//! evidence. This does not claim that a manifest is trustworthy, nor instruct Cargo
//! to reuse binaries. Interface hashes are an experimental *upstream* concept.
use serde_json::{json, Value};
use std::fs;
use std::path::Path;

const MAX_MANIFEST_BYTES: u64 = 1024 * 1024;
const CONTEXT_FIELDS: &[&str] = &[
    "subject", "rustc_commit", "target", "profile_digest",
    "features_cfg_digest", "dependency_context_digest", "codegen_digest",
];
const ALL_FIELDS: &[&str] = &[
    "schema_version", "kind", "provider", "subject", "rustc_commit", "target",
    "profile_digest", "features_cfg_digest", "dependency_context_digest",
    "codegen_digest", "public_interface_digest",
];

pub struct Comparison {
    pub report: Value,
}

fn is_digest(s: &str) -> bool {
    s.len() == 71 && s.starts_with("sha256:") && s[7..].bytes().all(|b| b.is_ascii_hexdigit())
}
fn is_git_hash(s: &str) -> bool {
    s.len() == 40 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

fn parse_doc(data: &[u8], description: &str) -> Result<Value, String> {
    if data.len() as u64 > MAX_MANIFEST_BYTES {
        return Err(format!("{description}: manifest exceeds 1 MiB limit"));
    }
    let value: Value = serde_json::from_slice(data)
        .map_err(|e| format!("{description}: invalid JSON: {e}"))?;
    let object = value.as_object().ok_or_else(|| format!("{description}: must be an object"))?;
    for key in ALL_FIELDS {
        if !object.contains_key(*key) {
            return Err(format!("{description}: missing required field '{key}'"));
        }
    }
    if value["schema_version"] != 1 || value["kind"] != "crust_experimental_interface_evidence" {
        return Err(format!("{description}: unrecognized schema/kind; expected schema 1"));
    }
    for key in ALL_FIELDS.iter().copied().filter(|k| !matches!(*k, "kind" | "schema_version")) {
        let v = value[key].as_str().ok_or_else(|| format!("{description}: '{key}' must be a string"))?;
        if v.is_empty() || v.len() > 256 || v.chars().any(|c| c.is_control()) {
            return Err(format!("{description}: '{key}' must be 1..256 printable characters"));
        }
    }
    if !is_git_hash(value["rustc_commit"].as_str().unwrap()) {
        return Err(format!("{description}: rustc_commit must be 40 hexadecimal characters"));
    }
    for key in ["profile_digest", "features_cfg_digest", "dependency_context_digest",
                "codegen_digest", "public_interface_digest"] {
        if !is_digest(value[key].as_str().unwrap()) {
            return Err(format!("{description}: '{key}' must use sha256: followed by 64 hex digits"));
        }
    }
    Ok(value)
}

pub fn load(path: &Path) -> Result<Value, String> {
    let meta = fs::metadata(path).map_err(|e| format!("Reading {}: {e}", path.display()))?;
    if !meta.is_file() || meta.len() > MAX_MANIFEST_BYTES {
        return Err(format!("{} must be a regular JSON file up to 1 MiB", path.display()));
    }
    let bytes = fs::read(path).map_err(|e| format!("Reading {}: {e}", path.display()))?;
    parse_doc(&bytes, &path.display().to_string())
}

pub fn compare(before: &Value, after: &Value) -> Comparison {
    // These are *reported* contexts, not signed or authenticated compiler output.
    let mismatched_context: Vec<&str> = CONTEXT_FIELDS.iter().copied()
        .filter(|field| before[*field] != after[*field]).collect();
    let provider_changed = before["provider"] != after["provider"];
    let hash_changed = before["public_interface_digest"] != after["public_interface_digest"];
    let (verdict, explanation) = if provider_changed || !mismatched_context.is_empty() {
        ("incomparable_context", "Build contexts or evidence providers differ. No relink inference is possible.")
    } else if hash_changed {
        ("reported_interface_changed", "The supplied experimental public-interface digests differ. Normal compiler-driven rebuilding must remain in place.")
    } else {
        ("research_candidate_only", "The supplied digests and contexts match. This is a RESEARCH CANDIDATE, not a proof of ABI compatibility or permission to skip compilation.")
    };
    Comparison { report: json!({
        "schema_version": 10,
        "kind": "crust_interface_evidence_comparison",
        "verdict": verdict,
        "provider_label": before["provider"],
        "subject": before["subject"],
        "mismatched_context_fields": mismatched_context,
        "provider_changed": provider_changed,
        "reported_public_interface_digest_changed": hash_changed,
        "cargo_rebuild_authority": "unchanged",
        "reuse_authorized": false,
        "evidence_authenticated": false,
        "note": explanation,
        "limitations": [
            "Input evidence is supplied by the caller and is not cryptographically authenticated.",
            "CRust cannot verify that a digest actually represents rustc's complete public interface.",
            "Public-interface identity alone does not establish ABI/linking safety across all Rust constructs.",
            "CRust never overrides rustc, Cargo, the linker, or build-script invalidation."
        ]
    }) }
}

pub fn run(before: &Path, after: &Path, as_json: bool) -> Result<(), String> {
    let a = load(before)?;
    let b = load(after)?;
    let compared = compare(&a, &b);
    if as_json {
        println!("{}", serde_json::to_string_pretty(&compared.report)
            .map_err(|e| format!("Serializing interface report: {e}"))?);
    } else {
        println!("CRust 10.0 — Experimental Interface Evidence Comparison");
        println!("Subject: {}", compared.report["subject"].as_str().unwrap_or("unknown"));
        println!("Verdict: {}", compared.report["verdict"].as_str().unwrap_or("unknown"));
        println!("Reason: {}", compared.report["note"].as_str().unwrap_or(""));
        println!("Safe build skipping authorized: NO. Cargo/rustc decide all rebuilds.");
        let changes = compared.report["mismatched_context_fields"].as_array().unwrap();
        if !changes.is_empty() {
            println!("Different contexts: {}", changes.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", "));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sha(byte: char) -> String { format!("sha256:{}", byte.to_string().repeat(64)) }
    fn evidence() -> Value {
        json!({
            "schema_version": 1,
            "kind": "crust_experimental_interface_evidence",
            "provider": "untrusted-experimental-adapter",
            "subject": "crust_demo_core",
            "rustc_commit": "a".repeat(40),
            "target": "x86_64-unknown-linux-gnu",
            "profile_digest": sha('a'),
            "features_cfg_digest": sha('b'),
            "dependency_context_digest": sha('c'),
            "codegen_digest": sha('d'),
            "public_interface_digest": sha('e')
        })
    }
    #[test]
    fn same_manifest_never_authorizes_reuse() {
        let a = evidence();
        let report = compare(&a, &a).report;
        assert_eq!(report["verdict"], "research_candidate_only");
        assert_eq!(report["reuse_authorized"], false);
        assert_eq!(report["evidence_authenticated"], false);
    }
    #[test]
    fn different_public_hash_reports_change() {
        let a = evidence(); let mut b = a.clone();
        b["public_interface_digest"] = json!(sha('f'));
        assert_eq!(compare(&a, &b).report["verdict"], "reported_interface_changed");
    }
    #[test]
    fn changed_toolchain_rejects_candidate() {
        let a = evidence(); let mut b = a.clone();
        b["rustc_commit"] = json!("b".repeat(40));
        let report = compare(&a, &b).report;
        assert_eq!(report["verdict"], "incomparable_context");
        assert_eq!(report["mismatched_context_fields"][0], "rustc_commit");
    }
    #[test]
    fn mismatched_profile_rejects_candidate() {
        let a = evidence(); let mut b = a.clone();
        b["profile_digest"] = json!(sha('f'));
        assert_eq!(compare(&a, &b).report["verdict"], "incomparable_context");
    }
    #[test]
    fn provider_mismatch_rejects_candidate() {
        let a = evidence(); let mut b = a.clone();
        b["provider"] = json!("another-experiment");
        assert_eq!(compare(&a, &b).report["verdict"], "incomparable_context");
    }
    #[test]
    fn incomplete_manifest_rejected() {
        let mut a = evidence();
        a.as_object_mut().unwrap().remove("codegen_digest");
        assert!(parse_doc(a.to_string().as_bytes(), "test").unwrap_err().contains("codegen_digest"));
    }
    #[test]
    fn malformed_hash_rejected() {
        let mut a = evidence();
        a["public_interface_digest"] = json!("not-a-digest");
        assert!(parse_doc(a.to_string().as_bytes(), "test").is_err());
    }
    #[test]
    fn oversized_input_rejected() {
        let bytes = vec![b' '; (MAX_MANIFEST_BYTES + 1) as usize];
        assert!(parse_doc(&bytes,"test").is_err());
    }
    #[test]
    fn accepted_schema_roundtrip() {
        let a = evidence();
        let found = parse_doc(a.to_string().as_bytes(), "example").unwrap();
        assert_eq!(found, a);
    }
}
