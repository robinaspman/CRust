//! CRust 12.0 — `ecosystem`: the index of 116 Rust repositories read for CRust (data/rust_repos.json, built in).
//! Facts only (license, size, topics); no code from those projects is in CRust. `--mit-only` keeps the ones whose
//! license lets an MIT project take code (with its notice kept); the rest are ideas-only.
use serde_json::{json, Value};

const INDEX: &str = include_str!("../data/rust_repos.json");

pub struct Query {
    pub topic: Option<String>,
    pub mit_only: bool,
    pub top: usize,
    pub search: Option<String>,
}

pub fn index() -> Result<Value, String> {
    serde_json::from_str(INDEX).map_err(|e| format!("built-in repository index is invalid: {e}"))
}

pub fn query(index: &Value, q: &Query) -> Value {
    let repos = index["repos"].as_array().cloned().unwrap_or_default();
    let needle = q.search.as_ref().map(|s| s.to_lowercase());
    let hits: Vec<Value> = repos.into_iter()
        .filter(|r| !q.mit_only || r["mit_compatible"].as_bool() == Some(true))
        .filter(|r| q.topic.as_ref().map_or(true, |t| r["topics"].as_array()
            .is_some_and(|ts| ts.iter().any(|x| x.as_str() == Some(t.as_str())))))
        .filter(|r| needle.as_ref().map_or(true, |n| {
            r["repo"].as_str().unwrap_or("").to_lowercase().contains(n)
                || r["description"].as_str().unwrap_or("").to_lowercase().contains(n)
        }))
        .collect();
    let total = hits.len();
    let mut topics = std::collections::BTreeMap::<String, usize>::new();
    for r in index["repos"].as_array().into_iter().flatten() {
        for t in r["topics"].as_array().into_iter().flatten().filter_map(Value::as_str) {
            *topics.entry(t.to_string()).or_default() += 1;
        }
    }
    json!({
        "schema_version": 12, "kind": "ecosystem", "indexed": index["repos"].as_array().map_or(0, Vec::len),
        "matches": total, "topics": topics, "repos": hits.into_iter().take(q.top).collect::<Vec<_>>(),
        "note": index["note"],
    })
}

pub fn render(v: &Value) {
    println!("CRust 12.0 — Rust ecosystem index ({} repositories, {} match)", v["indexed"], v["matches"]);
    for r in v["repos"].as_array().into_iter().flatten() {
        let topics: Vec<&str> = r["topics"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
        println!("  {:<42} {:<28} {:>4} crates {:>10} lines  [{}]{}",
            r["repo"].as_str().unwrap_or("?"), r["license"].as_str().unwrap_or("?"), r["crates"],
            r["rust_lines"], topics.join(", "),
            if r["mit_compatible"].as_bool() == Some(true) { "" } else { "  (ideas only)" });
    }
    let topics: Vec<String> = v["topics"].as_object().into_iter().flatten()
        .map(|(k, n)| format!("{k} {n}")).collect();
    println!("Topics: {}", topics.join(" · "));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_built_in_index_parses_and_holds_116_repositories() {
        let v = index().unwrap();
        assert_eq!(v["repos"].as_array().unwrap().len(), 116);
    }

    #[test]
    fn mit_only_drops_ideas_only_licenses() {
        let v = index().unwrap();
        let all = query(&v, &Query { topic: None, mit_only: false, top: 500, search: None });
        let mit = query(&v, &Query { topic: None, mit_only: true, top: 500, search: None });
        assert!(mit["matches"].as_u64() < all["matches"].as_u64());
        assert!(mit["repos"].as_array().unwrap().iter().all(|r| r["mit_compatible"] == true));
    }

    #[test]
    fn topic_and_search_filter() {
        let v = index().unwrap();
        let caching = query(&v, &Query { topic: Some("caching".into()), mit_only: false, top: 500, search: None });
        assert!(caching["matches"].as_u64().unwrap() > 0);
        let none = query(&v, &Query { topic: None, mit_only: false, top: 5, search: Some("no-such-repo-xyz".into()) });
        assert_eq!(none["matches"], 0);
    }
}
