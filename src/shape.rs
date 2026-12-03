//! CRust 12.17 — `shape`: the workspace's longest chain of member crates (the build's critical path, which no
//! number of jobs makes parallel) beside the workspace shapes of 116 real Rust projects (data/rust_workspace_shapes.json,
//! read from their Cargo.toml files by tools/repo_shapes.py). Links whose names say test, support, diagnostics,
//! fixtures or docker are flagged: in the peers such crates are dev-dependencies, outside the build's chain.
use crate::engine::Graph;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

const SHAPES: &str = include_str!("../data/rust_workspace_shapes.json");

/// Name parts that mark a crate as test or tooling support rather than product code. Not "diagnostic": Bevy's
/// `bevy_diagnostic` and Biome's `biome_diagnostics` are product crates (only `diagnostic-tools` is tooling); nor
/// "support": `wasm-bindgen-macro-support` is a proc macro's own helper (a test kit is caught by "test").
/// With these words, none of the peers with 30+ crates has a support crate under a product crate in its chain.
const SUPPORT_WORDS: [&str; 7] = ["test", "fixture", "mock", "diagnostic-tools", "docker", "bench", "dev-tools"];

pub fn data() -> Result<Value, String> {
    serde_json::from_str(SHAPES).map_err(|e| format!("built-in workspace shapes are invalid: {e}"))
}

/// The longest path through `deps` among `members` (memoised DFS; an edge back into the path is ignored).
pub fn longest_chain(members: &BTreeSet<String>, deps: &BTreeMap<String, BTreeSet<String>>) -> Vec<String> {
    fn walk(id: &String, members: &BTreeSet<String>, deps: &BTreeMap<String, BTreeSet<String>>,
            memo: &mut BTreeMap<String, Vec<String>>, on_path: &mut BTreeSet<String>) -> Vec<String> {
        if let Some(hit) = memo.get(id) { return hit.clone(); }
        on_path.insert(id.clone());
        let mut best: Vec<String> = Vec::new();
        let next: Vec<&String> = deps.get(id).into_iter().flatten()
            .filter(|d| members.contains(*d) && !on_path.contains(*d)).collect();
        for dep in next {
            if on_path.contains(dep) { continue; }
            let chain = walk(dep, members, deps, memo, on_path);
            if chain.len() > best.len() { best = chain; }
        }
        on_path.remove(id);
        let mut out = vec![id.clone()];
        out.extend(best);
        memo.insert(id.clone(), out.clone());
        out
    }
    let mut memo = BTreeMap::new();
    let mut on_path = BTreeSet::new();
    let mut best = Vec::new();
    for id in members {
        let chain = walk(id, members, deps, &mut memo, &mut on_path);
        if chain.len() > best.len() { best = chain; }
    }
    best
}

pub fn support_like(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    SUPPORT_WORDS.iter().any(|w| n.contains(w))
}

pub fn compare(g: &Graph, shapes: &Value) -> Value {
    let chain_ids = longest_chain(&g.members, &g.deps);
    let chain: Vec<String> = chain_ids.iter().map(|id| g.names.get(id).cloned().unwrap_or_else(|| id.clone())).collect();
    let crates = g.members.len();
    // the links to cut: a support-like crate in the chain, with the product crate that depends on it
    let flagged: Vec<Value> = chain.windows(2).filter(|w| support_like(&w[1]) && !support_like(&w[0]))
        .map(|w| json!({"dependent": w[0], "support_crate": w[1]})).collect();
    // every product crate that depends on a support crate, chain or not: a cut on the chain alone can leave another
    // door open (2026-12-02: macrocrawler-run → macrocrawler-combined-test kept the tooling in after five-set's cut)
    let name_of = |id: &String| g.names.get(id).cloned().unwrap_or_else(|| id.clone());
    let mut support_edges: Vec<Value> = Vec::new();
    for id in &g.members {
        let dependent = name_of(id);
        if support_like(&dependent) { continue; }
        for dep in g.deps.get(id).into_iter().flatten().filter(|d| g.members.contains(*d)) {
            let dependency = name_of(dep);
            if support_like(&dependency) {
                support_edges.push(json!({"dependent": dependent, "support_crate": dependency}));
            }
        }
    }
    let mut fan_in: Vec<(usize, String)> = g.members.iter()
        .map(|id| (g.reverse.get(id).map_or(0, |r| r.intersection(&g.members).count()),
                   g.names.get(id).cloned().unwrap_or_default()))
        .collect();
    fan_in.sort_by(|a, b| b.0.cmp(&a.0));
    let repos = shapes["repos"].as_array().cloned().unwrap_or_default();
    // peers of a like size: half to double the crate count, at least 20 crates
    let mut like: Vec<&Value> = repos.iter().filter(|r| {
        let c = r["crates"].as_u64().unwrap_or(0) as usize;
        c >= 20 && c * 2 >= crates && c <= crates * 2
    }).collect();
    like.sort_by_key(|r| std::cmp::Reverse(r["crates"].as_u64().unwrap_or(0)));
    let mut depths: Vec<u64> = like.iter().filter_map(|r| r["depth"].as_u64()).collect();
    depths.sort_unstable();
    let median = depths.get(depths.len() / 2).copied();
    let deeper = depths.iter().filter(|&&d| d as usize >= chain.len()).count();
    json!({
        "schema_version": 12, "kind": "workspace_shape",
        "crates": crates,
        "depth": chain.len(),
        "chain": chain,
        "support_links_in_chain": flagged,
        "support_links_anywhere": support_edges,
        "most_depended_on": fan_in.iter().take(5).map(|(n, name)| json!({"crate": name, "dependents": n})).collect::<Vec<_>>(),
        "peers_of_like_size": like.iter().map(|r| json!({"repo": r["repo"], "crates": r["crates"], "depth": r["depth"]})).collect::<Vec<_>>(),
        "peer_median_depth": median,
        "peers_as_deep_or_deeper": deeper,
        "peers_total": shapes["repos"].as_array().map_or(0, Vec::len),
    })
}

/// What-if: the workspace as it would be if each `(dependent, dependency)` pair were a normal dependency. The
/// longest chain before and after, and how many member crates would rebuild when the dependency changes. A pair
/// that closes a cycle is refused (Cargo would refuse it too). 2026-12-02: the places tier needed the lead crate's
/// trade words; a generated copy was chosen over the dependency, by guess. This answers it with numbers.
pub fn what_if(g: &Graph, adds: &[(String, String)], cuts: &[(String, String)]) -> Result<Value, String> {
    let id = |name: &str| -> Result<String, String> {
        g.members.iter().find(|m| g.names.get(*m).map(String::as_str) == Some(name)).cloned()
            .ok_or_else(|| format!("{name} is not a member crate of this workspace"))
    };
    let mut deps = g.deps.clone();
    let mut reverse = g.reverse.clone();
    let before_chain = longest_chain(&g.members, &g.deps);
    let mut pairs = Vec::new();
    for (dependent, dependency) in adds {
        let (a, b) = (id(dependent)?, id(dependency)?);
        // a cycle: the dependency already depends (through any path) on the dependent
        if g.closure(&BTreeSet::from([b.clone()]), &deps).contains(&a) {
            return Err(format!("{dependency} already depends on {dependent}: adding {dependent} → {dependency} makes a cycle"));
        }
        let rebuilt_before = g.closure(&BTreeSet::from([b.clone()]), &reverse).intersection(&g.members).count();
        deps.entry(a.clone()).or_default().insert(b.clone());
        reverse.entry(b.clone()).or_default().insert(a.clone());
        pairs.push((dependent.clone(), dependency.clone(), b, rebuilt_before));
    }
    // a cut: the dependent no longer depends on that crate (moving what it used elsewhere, or a dev-dependency)
    let mut cut_rows = Vec::new();
    for (dependent, dependency) in cuts {
        let (a, b) = (id(dependent)?, id(dependency)?);
        if !deps.get(&a).is_some_and(|d| d.contains(&b)) {
            return Err(format!("{dependent} does not depend on {dependency} directly: nothing to cut"));
        }
        let rebuilt_before = g.closure(&BTreeSet::from([b.clone()]), &reverse).intersection(&g.members).count();
        deps.entry(a.clone()).or_default().remove(&b);
        reverse.entry(b.clone()).or_default().remove(&a);
        cut_rows.push((dependent.clone(), dependency.clone(), b, rebuilt_before));
    }
    let after_chain = longest_chain(&g.members, &deps);
    let label = |ids: &[String]| ids.iter().map(|i| g.names.get(i).cloned().unwrap_or_else(|| i.clone())).collect::<Vec<_>>();
    Ok(json!({
        "schema_version": 12, "kind": "workspace_shape_what_if",
        "depth_before": before_chain.len(), "depth_after": after_chain.len(),
        "chain_after": label(&after_chain),
        "added": pairs.iter().map(|(a, b, bid, before)| json!({
            "dependent": a, "dependency": b,
            "rebuild_when_dependency_changes_before": before,
            "rebuild_when_dependency_changes_after": g.closure(&BTreeSet::from([bid.clone()]), &reverse).intersection(&g.members).count(),
        })).collect::<Vec<_>>(),
        "cut": cut_rows.iter().map(|(a, b, bid, before)| json!({
            "dependent": a, "dependency": b,
            "rebuild_when_dependency_changes_before": before,
            "rebuild_when_dependency_changes_after": g.closure(&BTreeSet::from([bid.clone()]), &reverse).intersection(&g.members).count(),
        })).collect::<Vec<_>>(),
    }))
}

pub fn render_what_if(v: &Value) {
    println!("CRust 12.18 — Workspace shape, what if (read-only: nothing is changed)");
    let rows = v["added"].as_array().into_iter().flatten().map(|r| (r, "→"))
        .chain(v["cut"].as_array().into_iter().flatten().map(|r| (r, "✂")));
    for (a, sign) in rows {
        println!("  {} {sign} {}: a change to {} rebuilds {} member crates, {} before",
            a["dependent"].as_str().unwrap_or("?"), a["dependency"].as_str().unwrap_or("?"),
            a["dependency"].as_str().unwrap_or("?"), a["rebuild_when_dependency_changes_after"],
            a["rebuild_when_dependency_changes_before"]);
    }
    let (before, after) = (v["depth_before"].as_u64().unwrap_or(0), v["depth_after"].as_u64().unwrap_or(0));
    println!("  longest chain: {before} → {after} crates{}", match after.cmp(&before) {
        std::cmp::Ordering::Greater => format!(" (+{}: the build's critical path grows)", after - before),
        std::cmp::Ordering::Equal => " (unchanged)".to_string(),
        std::cmp::Ordering::Less => format!(" (−{}: the critical path shrinks)", before - after),
    });
    if after != before {
        let chain: Vec<&str> = v["chain_after"].as_array().map(|c| c.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
        println!("  new chain: {}", chain.join(" → "));
    }
}

pub fn render(v: &Value) {
    println!("CRust 12.17 — Workspace shape beside {} Rust projects (read-only)", v["peers_total"]);
    println!("  {} member crates · longest chain {} crates (the build's critical path: built one after another)",
        v["crates"], v["depth"]);
    let chain: Vec<&str> = v["chain"].as_array().map(|a| a.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
    println!("  chain: {}", chain.join(" → "));
    let like = v["peers_of_like_size"].as_array().cloned().unwrap_or_default();
    if !like.is_empty() {
        println!("  peers of a like size ({}): median depth {} · {} as deep or deeper", like.len(),
            v["peer_median_depth"], v["peers_as_deep_or_deeper"]);
        for r in like.iter().take(8) {
            println!("    {:<28} {:>4} crates  depth {}", r["repo"].as_str().unwrap_or("?"), r["crates"], r["depth"]);
        }
    }
    let flagged = v["support_links_in_chain"].as_array().cloned().unwrap_or_default();
    if flagged.is_empty() {
        println!("  no test/support crate in the chain");
    } else {
        println!("  support crates in the chain (peers keep these as dev-dependencies, outside the build):");
        for f in &flagged {
            println!("    {} → {}: make it a [dev-dependencies] entry or move what {} uses out of it",
                f["dependent"].as_str().unwrap_or("?"), f["support_crate"].as_str().unwrap_or("?"),
                f["dependent"].as_str().unwrap_or("?"));
        }
    }
    let anywhere = v["support_links_anywhere"].as_array().cloned().unwrap_or_default();
    if !anywhere.is_empty() {
        println!("  product crates that depend on a test or tooling crate ({}; each is a way into the build's chain, \
            `shape --cut A=B` measures one):", anywhere.len());
        for f in anywhere.iter().take(12) {
            println!("    {} → {}", f["dependent"].as_str().unwrap_or("?"), f["support_crate"].as_str().unwrap_or("?"));
        }
    }
    let hubs: Vec<String> = v["most_depended_on"].as_array().map(|a| a.iter()
        .map(|h| format!("{} ({})", h["crate"].as_str().unwrap_or("?"), h["dependents"])).collect()).unwrap_or_default();
    println!("  most depended on: {}", hubs.join(", "));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(items: &[&str]) -> BTreeSet<String> { items.iter().map(|s| s.to_string()).collect() }

    #[test]
    fn the_longest_chain_ignores_cycles_and_outsiders() {
        let members = set(&["bin", "run", "testkit", "core", "util"]);
        let mut deps: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        deps.insert("bin".into(), set(&["run", "util"]));
        deps.insert("run".into(), set(&["testkit", "serde"])); // serde: not a member
        deps.insert("testkit".into(), set(&["core"]));
        deps.insert("core".into(), set(&["run"])); // a cycle back into the path
        assert_eq!(longest_chain(&members, &deps), vec!["bin", "run", "testkit", "core"]);
        assert!(longest_chain(&BTreeSet::new(), &deps).is_empty());
    }

    #[test]
    fn what_if_counts_the_chain_and_the_rebuild_and_refuses_a_cycle() {
        let g = Graph::from_metadata(json!({
            "workspace_root": "/ws",
            "workspace_members": ["bin#1", "adapters#1", "hydra#1", "core#1"],
            "packages": [
                {"id": "bin#1", "name": "bin", "version": "1.0.0", "manifest_path": "/ws/bin/Cargo.toml"},
                {"id": "adapters#1", "name": "adapters", "version": "1.0.0", "manifest_path": "/ws/adapters/Cargo.toml"},
                {"id": "hydra#1", "name": "hydra", "version": "1.0.0", "manifest_path": "/ws/hydra/Cargo.toml"},
                {"id": "core#1", "name": "core", "version": "1.0.0", "manifest_path": "/ws/core/Cargo.toml"}
            ],
            "resolve": {"nodes": [
                {"id": "bin#1", "deps": [{"pkg": "hydra#1", "dep_kinds": [{"kind": null}]},
                                         {"pkg": "adapters#1", "dep_kinds": [{"kind": null}]}]},
                {"id": "hydra#1", "deps": [{"pkg": "core#1", "dep_kinds": [{"kind": null}]}]},
                {"id": "adapters#1", "deps": [{"pkg": "core#1", "dep_kinds": [{"kind": null}]}]},
                {"id": "core#1", "deps": []}
            ]}
        })).unwrap();
        let v = what_if(&g, &[("adapters".into(), "hydra".into())], &[]).unwrap();
        assert_eq!((v["depth_before"].as_u64(), v["depth_after"].as_u64()), (Some(3), Some(4)));
        assert_eq!(v["chain_after"], json!(["bin", "adapters", "hydra", "core"]));
        assert_eq!(v["added"][0]["rebuild_when_dependency_changes_before"], 2); // hydra, bin
        assert_eq!(v["added"][0]["rebuild_when_dependency_changes_after"], 3); // + adapters
        let cycle = what_if(&g, &[("core".into(), "bin".into())], &[]).unwrap_err();
        assert!(cycle.contains("makes a cycle"), "{cycle}");
        assert!(what_if(&g, &[("nope".into(), "core".into())], &[]).is_err());
        // a cut: hydra no longer on core; the chain bin → hydra → core is gone, bin → adapters → core stays
        let cut = what_if(&g, &[], &[("hydra".into(), "core".into())]).unwrap();
        assert_eq!(cut["depth_after"], 3);
        assert_eq!(cut["cut"][0]["rebuild_when_dependency_changes_before"], 4); // core, hydra, adapters, bin
        assert_eq!(cut["cut"][0]["rebuild_when_dependency_changes_after"], 3); // hydra no longer
        assert!(what_if(&g, &[], &[("bin".into(), "core".into())]).unwrap_err().contains("not depend on"));
    }

    #[test]
    fn support_names_are_recognised() {
        assert!(support_like("macrocrawler-combined-test-support"));
        assert!(support_like("macrocrawler-diagnostic-tools"));
        assert!(support_like("macrocrawler-docker"));
        assert!(!support_like("public-data-operator"));
        assert!(!support_like("bevy_diagnostic") && !support_like("macrocrawler-diagnostics"), "product crates");
        assert!(!support_like("macrocrawler-http"));
        assert!(!support_like("wasm-bindgen-macro-support"), "a proc macro's helper crate");
    }

    #[test]
    fn the_built_in_shapes_hold_the_116_repos() {
        let v = data().unwrap();
        assert_eq!(v["repos"].as_array().map(Vec::len), Some(116));
        // the measured claim the report rests on: no large peer has a support crate under a product crate
        let flagged = v["repos"].as_array().unwrap().iter().filter(|r| r["crates"].as_u64().unwrap_or(0) >= 30)
            .filter(|r| {
                let chain: Vec<&str> = r["chain"].as_array().unwrap().iter().filter_map(Value::as_str).collect();
                chain.windows(2).any(|w| support_like(w[1]) && !support_like(w[0]))
            })
            .count();
        assert_eq!(flagged, 0);
    }
}
