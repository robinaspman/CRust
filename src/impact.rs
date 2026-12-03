//! Analyze the reverse dependency closure of Cargo metadata without modifying source.
//! This is an upper-bound graph analysis, NOT a claim about what rustc must rebuild.
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fs;
use std::path::PathBuf;
use std::process::Command;

pub struct Config {
    pub metadata: Option<PathBuf>,
    pub manifest: PathBuf,
    pub package: String,
    pub json: bool,
    pub top: usize,
}

#[derive(Debug, Clone)]
pub struct Dependent {
    pub id: String,
    pub name: String,
    pub distance: usize,
}

#[derive(Debug)]
pub struct Report {
    pub selected_id: String,
    pub selected_name: String,
    pub total_packages: usize,
    pub direct: usize,
    pub potentially_affected: Vec<Dependent>,
    pub unaffected: usize,
}

pub fn load(cfg: &Config) -> Result<Value, String> {
    let bytes = if let Some(ref path) = cfg.metadata {
        let meta = fs::metadata(path).map_err(|e| format!("Cannot read metadata file {}: {e}", path.display()))?;
        if !meta.is_file() || meta.len() > 64 * 1024 * 1024 {
            return Err("Metadata must be a regular file <=64 MiB".into());
        }
        fs::read(path).map_err(|e| format!("Cannot load metadata: {e}"))?
    } else {
        // Both flags deliberately disallow changing Cargo.lock or fetching crates.
        let output = Command::new("cargo")
            .args(["metadata", "--format-version", "1", "--locked", "--offline", "--manifest-path"])
            .arg(&cfg.manifest)
            .output().map_err(|e| format!("Unable to run cargo metadata: {e}"))?;
        if !output.status.success() {
            return Err(format!("cargo metadata failed (requires a current Cargo.lock and local dependencies): {}",
                String::from_utf8_lossy(&output.stderr)));
        }
        if output.stdout.len() > 64 * 1024 * 1024 {
            return Err("Cargo metadata exceeds 64 MiB safety limit".into());
        }
        output.stdout
    };
    serde_json::from_slice(&bytes).map_err(|e| format!("Invalid cargo metadata JSON: {e}"))
}

pub fn analyze(doc: &Value, query: &str) -> Result<Report, String> {
    let packages = doc.get("packages").and_then(Value::as_array).ok_or("Missing Cargo metadata packages array")?;
    let nodes = doc.pointer("/resolve/nodes").and_then(Value::as_array)
        .ok_or("Missing Cargo metadata resolve.nodes (do not use --no-deps)")?;
    let mut names = BTreeMap::<String, String>::new();
    let mut candidates = Vec::<String>::new();
    for pkg in packages {
        let id = pkg.get("id").and_then(Value::as_str).ok_or("Package missing id")?;
        let name = pkg.get("name").and_then(Value::as_str).ok_or("Package missing name")?;
        names.insert(id.into(), name.into());
        if id == query || name == query { candidates.push(id.into()); }
    }
    candidates.sort();
    candidates.dedup();
    let selected = match candidates.len() {
        0 => return Err(format!("No package named or identified by '{query}' in metadata")),
        1 => candidates.remove(0),
        _ => return Err(format!("Ambiguous package name '{query}': {}. Pass full package ID instead.", candidates.join(" | "))),
    };
    let mut reverse = BTreeMap::<String, BTreeSet<String>>::new();
    for id in names.keys() { reverse.entry(id.clone()).or_default(); }
    for node in nodes {
        let id = node.get("id").and_then(Value::as_str).ok_or("Resolve node missing id")?;
        // Cargo metadata v1 uses deps[].pkg; older versions can have dependencies[].
        let edges: Vec<&str> = if let Some(deps) = node.get("deps").and_then(Value::as_array) {
            deps.iter().map(|d| d.get("pkg").and_then(Value::as_str)
                .ok_or("Resolve edge missing pkg")).collect::<Result<_,_>>()?
        } else {
            node.get("dependencies").and_then(Value::as_array)
                .ok_or("Resolve node missing deps and dependencies")?
                .iter().map(|d| d.as_str().ok_or("Invalid dependency id"))
                .collect::<Result<_,_>>()?
        };
        for dependency in edges {
            if names.contains_key(dependency) {
                reverse.entry(dependency.into()).or_default().insert(id.into());
            }
        }
    }
    let mut visited = BTreeMap::<String, usize>::new();
    visited.insert(selected.clone(), 0);
    let mut queue = VecDeque::new();
    queue.push_back(selected.clone());
    while let Some(id) = queue.pop_front() {
        let distance = visited[&id];
        if let Some(next) = reverse.get(&id) {
            for dependent in next {
                if !visited.contains_key(dependent) {
                    visited.insert(dependent.clone(), distance+1);
                    queue.push_back(dependent.clone());
                }
            }
        }
    }
    let mut potentially_affected = visited.iter().filter(|(id,_)| id.as_str() != selected.as_str()).map(|(id,distance)| {
        Dependent { id: id.clone(), name: names.get(id).cloned().unwrap_or_else(|| id.clone()), distance: *distance }
    }).collect::<Vec<_>>();
    potentially_affected.sort_by(|a,b| a.distance.cmp(&b.distance).then_with(|| a.name.cmp(&b.name)).then_with(|| a.id.cmp(&b.id)));
    let direct = potentially_affected.iter().filter(|dep| dep.distance == 1).count();
    let unaffected = names.len().saturating_sub(visited.len());
    Ok(Report {selected_name:names[&selected].clone(), selected_id:selected, total_packages:names.len(), direct, potentially_affected, unaffected})
}

pub fn render(report: &Report, json_mode: bool, top: usize) {
    if json_mode {
        let dependents = report.potentially_affected.iter().map(|dep| json!({
            "id":dep.id,"name":dep.name,"distance":dep.distance
        })).collect::<Vec<_>>();
        println!("{}", json!({
            "schema_version":5,"kind":"reverse_dependency_impact","selected_id":report.selected_id,
            "selected_name":report.selected_name,"total_packages":report.total_packages,
            "direct_dependents":report.direct,"potentially_affected_count":report.potentially_affected.len(),
            "unaffected_count":report.unaffected,"dependents":dependents,
            "warning":"A reverse dependency closure is an upper bound, not an actual or required rebuild set. Features, build scripts, profile changes, inlining, codegen and public API fingerprints matter."
        }));
    } else {
        println!("CRust 5.0 — Dependency Rebuild Impact (READ-ONLY)");
        println!("Changed package: {} ({})", report.selected_name, report.selected_id);
        println!("Workspace graph: {} packages | direct dependents: {} | transitive dependent candidates: {} | outside closure: {}",
            report.total_packages, report.direct, report.potentially_affected.len(), report.unaffected);
        for dependent in report.potentially_affected.iter().take(top) {
            println!("  depth {:>2}: {} ({})", dependent.distance, dependent.name, dependent.id);
        }
        if report.potentially_affected.len() > top { println!("  ... {} more (use --top)", report.potentially_affected.len()-top); }
        println!("CAUTION: This is a conservative graph impact estimate, not a list of unavoidable recompilations.");
        println!("API compatibility, features, proc macros, build scripts and compiler settings can change what must rebuild.");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn graph() -> Value { serde_json::json!({
        "packages": [
          {"id":"a#1","name":"a"}, {"id":"b#1","name":"b"},
          {"id":"c#1","name":"c"}, {"id":"solo#1","name":"solo"}
        ],
        "resolve":{"nodes":[
          {"id":"a#1","deps":[]},
          {"id":"b#1","deps":[{"pkg":"a#1"}]},
          {"id":"c#1","deps":[{"pkg":"b#1"}]},
          {"id":"solo#1","deps":[]}
        ]}
    }) }
    #[test]
    fn traces_reverse_dependencies_only() {
        let r = analyze(&graph(), "a").unwrap();
        assert_eq!(r.direct, 1);
        assert_eq!(r.potentially_affected.len(),2);
        assert_eq!(r.unaffected,1);
        assert_eq!(r.potentially_affected[1].distance,2);
    }
    #[test]
    fn leaf_change_cannot_affect_dependencies() {
        let r = analyze(&graph(), "c").unwrap();
        assert_eq!(r.potentially_affected.len(),0);
        assert_eq!(r.unaffected,3);
    }
    #[test]
    fn ambiguous_names_are_rejected() {
        let mut v = graph();
        v["packages"].as_array_mut().unwrap().push(json!({"id":"a#2","name":"a"}));
        assert!(analyze(&v, "a").unwrap_err().contains("Ambiguous"));
        assert!(analyze(&v, "a#2").is_ok());
    }
    #[test]
    fn malformed_graph_is_error() {
        let value = json!({"packages":[]});
        assert!(analyze(&value, "anything").is_err());
    }
    #[test]
    fn circular_dependencies_do_not_loop() {
        let mut v = graph();
        v["resolve"]["nodes"][0]["deps"] = json!([{"pkg":"c#1"}]);
        let r = analyze(&v,"a").unwrap();
        assert_eq!(r.potentially_affected.len(),2);
    }
}
