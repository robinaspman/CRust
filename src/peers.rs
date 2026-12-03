//! CRust 12.14 — `peers`: a workspace's build settings beside what 116 real Rust projects set
//! (data/rust_peers.json: their root Cargo.toml `[profile.*]` and `.cargo/config.toml`, read from full clones).
//! Every line names the projects that do it, so a lever is never advice from nowhere. No code from those
//! projects is in CRust: only which settings they chose.
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

const PEERS: &str = include_str!("../data/rust_peers.json");

/// The `[profile.*]` part of a Cargo.toml, read without a TOML crate: `[profile.NAME]`,
/// `[profile.NAME.package.CRATE]` and `[profile.NAME.build-override]` headers with `key = value` lines.
/// An inline table (`build-override = { … }`) counts as present, its keys are not read.
#[derive(Debug, Default)]
pub struct Profiles {
    pub settings: BTreeMap<String, BTreeMap<String, String>>,
    pub packages: BTreeMap<String, BTreeSet<String>>,
    pub build_override: BTreeSet<String>,
}

pub fn parse_profiles(text: &str) -> Profiles {
    let mut out = Profiles::default();
    let mut section: Option<(String, Option<String>)> = None; // (profile, package or "build-override")
    for raw in text.lines() {
        let line = raw.split(" #").next().unwrap_or("").trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') {
            let header = line.trim_matches(|c| c == '[' || c == ']').trim();
            section = header.strip_prefix("profile.").map(|rest| {
                let mut parts = rest.splitn(3, '.');
                let name = parts.next().unwrap_or("").to_string();
                match (parts.next(), parts.next()) {
                    (Some("package"), Some(krate)) => (name, Some(krate.trim_matches('"').to_string())),
                    (Some("build-override"), _) => (name, Some("build-override".to_string())),
                    _ => (name, None),
                }
            });
            if let Some((name, Some(sub))) = &section {
                if sub == "build-override" {
                    out.build_override.insert(name.clone());
                } else {
                    out.packages.entry(name.clone()).or_default().insert(sub.clone());
                }
            }
            continue;
        }
        let Some((name, sub)) = &section else { continue };
        let Some((key, value)) = line.split_once('=') else { continue };
        let (key, value) = (key.trim().trim_matches('"'), value.trim());
        if sub.is_some() {
            continue;
        }
        if key == "build-override" {
            out.build_override.insert(name.clone());
            continue;
        }
        if key == "package" || key.starts_with("package.") {
            continue;
        }
        out.settings
            .entry(name.clone())
            .or_default()
            .insert(key.to_string(), value.trim_matches('"').to_string());
    }
    out
}

pub fn data() -> Result<Value, String> {
    serde_json::from_str(PEERS).map_err(|e| format!("built-in peer data is invalid: {e}"))
}

fn short(repo: &Value) -> String {
    repo["repo"].as_str().unwrap_or("?").rsplit('/').next().unwrap_or("?").to_string()
}

fn value_text(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

/// Crates in the workspace's Cargo.lock (names only).
fn locked_crates(root: &Path) -> BTreeSet<String> {
    let Ok(text) = std::fs::read_to_string(root.join("Cargo.lock")) else { return BTreeSet::new() };
    text.lines()
        .filter_map(|l| l.strip_prefix("name = "))
        .map(|n| n.trim_matches('"').to_string())
        .collect()
}

struct Lever {
    id: &'static str,
    yours: String,
    peers: Vec<String>,
    count: usize,
    verdict: String,
    why: &'static str,
}

pub fn compare(manifest: &Path, peers: &Value) -> Result<Value, String> {
    let text = std::fs::read_to_string(manifest).map_err(|e| format!("{}: {e}", manifest.display()))?;
    let mine = parse_profiles(&text);
    let root = manifest.parent().unwrap_or(Path::new("."));
    let repos = peers["repos"].as_array().cloned().unwrap_or_default();
    let total = repos.len();
    let dev = mine.settings.get("dev").cloned().unwrap_or_default();
    let release = mine.settings.get("release").cloned().unwrap_or_default();
    let mut levers: Vec<Lever> = Vec::new();

    // 1. dev debug info
    let lto: Vec<&Value> = repos.iter().filter(|r| r["dev"]["debug"].as_str() == Some("line-tables-only")).collect();
    let yours = dev.get("debug").cloned().unwrap_or_else(|| "(default: full)".into());
    levers.push(Lever {
        id: "dev.debug",
        verdict: if yours == "line-tables-only" || yours == "0" || yours == "false" || yours == "none" {
            "already lean".into()
        } else {
            "try debug = \"line-tables-only\"".into()
        },
        yours,
        count: lto.len(),
        peers: lto.iter().map(|r| short(r)).collect(),
        why: "backtraces keep file:line, variables are dropped: smaller objects, less to link and write each rebuild",
    });

    // 2. heavy dependencies optimised inside dev builds
    let with_pkg: Vec<&Value> = repos.iter().filter(|r| r["dev_package"].as_array().is_some_and(|a| !a.is_empty())).collect();
    let mut popular: BTreeMap<String, usize> = BTreeMap::new();
    for r in &with_pkg {
        for name in r["dev_package"].as_array().into_iter().flatten().filter_map(Value::as_str) {
            if name != "*" {
                *popular.entry(name.to_string()).or_default() += 1;
            }
        }
    }
    let locked = locked_crates(root);
    let yours_pkg = mine.packages.get("dev").cloned().unwrap_or_default();
    let mut ranked: Vec<(&String, &usize)> = popular
        .iter()
        .filter(|(n, _)| locked.contains(*n) && !yours_pkg.contains(*n))
        .collect();
    ranked.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
    let candidates: Vec<String> = ranked.iter().map(|(n, c)| format!("{n} ({c})")).collect();
    levers.push(Lever {
        id: "dev.package.<crate>.opt-level",
        yours: if yours_pkg.is_empty() { "none".into() } else { yours_pkg.iter().cloned().collect::<Vec<_>>().join(", ") },
        count: with_pkg.len(),
        peers: with_pkg.iter().map(|r| short(r)).collect(),
        verdict: if candidates.is_empty() {
            "nothing the peers optimise is in your Cargo.lock".into()
        } else {
            format!("in your Cargo.lock and optimised by peers (how many): {}", candidates.join(", "))
        },
        why: "a dependency that runs hot in tests (snapshot diffing, hashing, parsers) is compiled once at opt-level 2-3 and never rebuilt; your own crates stay fast to compile",
    });

    // 3. build scripts and proc macros
    let bo: Vec<&Value> = repos
        .iter()
        .filter(|r| r["dev_build_override"].as_bool() == Some(true) || r["release_build_override"].as_bool() == Some(true))
        .collect();
    let has = |p: &str| mine.build_override.contains(p);
    levers.push(Lever {
        id: "build-override",
        yours: match (has("dev"), has("release")) {
            (true, true) => "dev and release".into(),
            (false, true) => "release only".into(),
            (true, false) => "dev only".into(),
            _ => "none".into(),
        },
        count: bo.len(),
        peers: bo.iter().map(|r| short(r)).collect(),
        verdict: if has("release") || has("dev") { "set".into() } else { "try [profile.release.build-override] opt-level = 0".into() },
        why: "build.rs and proc macros run once per build: compiling them without optimisation or debug info saves more than it costs",
    });

    // 4. a profile for profiling
    let prof: Vec<&Value> = repos
        .iter()
        .filter(|r| r["custom_profiles"].as_array().is_some_and(|a| a.iter().any(|p| {
            p.as_str().is_some_and(|s| s.contains("profil") || s == "release-with-debug" || s == "release-debug" || s == "release-symbols")
        })))
        .collect();
    let custom: Vec<String> = mine.settings.keys().filter(|k| !["dev", "release", "test", "bench"].contains(&k.as_str())).cloned().collect();
    levers.push(Lever {
        id: "profile for profiling",
        yours: if custom.is_empty() { "none".into() } else { custom.join(", ") },
        count: prof.len(),
        peers: prof.iter().map(|r| short(r)).collect(),
        verdict: if custom.iter().any(|c| c.contains("profil") || c.contains("debug") || c.contains("symbols")) {
            "set".into()
        } else {
            "consider a `profiling` profile (inherits release, debug = \"line-tables-only\")".into()
        },
        why: "release speed with symbols for perf/samply/flamegraph, without slowing ordinary release builds",
    });

    // 5. release codegen units and LTO
    let cgu1: Vec<&Value> = repos.iter().filter(|r| r["release"]["codegen-units"].as_i64() == Some(1)).collect();
    levers.push(Lever {
        id: "release.codegen-units",
        yours: release.get("codegen-units").cloned().unwrap_or_else(|| "(default: 16)".into()),
        count: cgu1.len(),
        peers: cgu1.iter().map(|r| short(r)).collect(),
        verdict: "peers use 1 for shipped binaries, never for the edit loop: keep a fast profile beside it".into(),
        why: "1 unit = best code, slowest and least parallel compile",
    });
    let lto_peers: Vec<&Value> = repos.iter().filter(|r| {
        let v = &r["release"]["lto"];
        v.as_bool() == Some(true) || v.as_str().is_some_and(|s| s == "fat" || s == "thin")
    }).collect();
    levers.push(Lever {
        id: "release.lto",
        yours: release.get("lto").cloned().unwrap_or_else(|| "(default: false)".into()),
        count: lto_peers.len(),
        peers: lto_peers.iter().map(|r| format!("{}={}", short(r), value_text(&r["release"]["lto"]))).collect(),
        verdict: "shipping profiles only".into(),
        why: "LTO links slower and holds more memory; peers put it in release/dist, not in profiles they iterate on",
    });

    // 6. resolver
    let mut res: BTreeMap<String, usize> = BTreeMap::new();
    for r in &repos {
        *res.entry(r["resolver"].as_str().unwrap_or("unset").to_string()).or_default() += 1;
    }
    let my_res = text
        .lines()
        .find_map(|l| l.trim().strip_prefix("resolver").and_then(|v| v.split_once('=')).map(|(_, v)| v.trim().trim_matches('"').to_string()))
        .unwrap_or_else(|| "unset".into());
    levers.push(Lever {
        id: "workspace.resolver",
        yours: my_res.clone(),
        count: *res.get("3").unwrap_or(&0),
        peers: res.iter().map(|(k, v)| format!("{k}: {v}")).collect(),
        verdict: if my_res == "3" { "current".into() } else { "resolver 3 (edition 2024) adds MSRV-aware resolution; no compile-speed change".into() },
        why: "feature unification is the same in 2 and 3",
    });

    let rows: Vec<Value> = levers
        .into_iter()
        .map(|l| json!({"lever": l.id, "yours": l.yours, "peers_doing_it": l.count, "of": total,
                        "peers": l.peers, "verdict": l.verdict, "why": l.why}))
        .collect();
    Ok(json!({"schema_version": 12, "kind": "peers", "manifest": manifest.display().to_string(),
              "peers_read": total, "source": peers["source"], "levers": rows}))
}

pub fn render(v: &Value) {
    println!("CRust peers — {} beside {} Rust projects' real build settings", v["manifest"].as_str().unwrap_or("?"), v["peers_read"]);
    for l in v["levers"].as_array().into_iter().flatten() {
        let peers: Vec<&str> = l["peers"].as_array().into_iter().flatten().filter_map(Value::as_str).take(8).collect();
        println!("\n  {}  (yours: {})", l["lever"].as_str().unwrap_or(""), l["yours"].as_str().unwrap_or(""));
        println!("    {} of {} peers: {}", l["peers_doing_it"], l["of"], peers.join(", "));
        println!("    → {}", l["verdict"].as_str().unwrap_or(""));
        println!("    why: {}", l["why"].as_str().unwrap_or(""));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_built_in_peer_data_holds_116_projects() {
        let d = data().unwrap();
        assert_eq!(d["repos"].as_array().map(Vec::len), Some(116));
    }

    #[test]
    fn profiles_are_read_with_packages_and_build_overrides() {
        let p = parse_profiles(
            "[package]\nname = \"x\"\n[profile.dev]\ndebug = 1 # keep\nincremental = true\n\
             [profile.dev.package.insta]\nopt-level = 3\n[profile.release.build-override]\nopt-level = 0\n\
             [profile.profiling]\ninherits = \"release\"\n[profile.release]\nbuild-override = { opt-level = 0 }\n",
        );
        assert_eq!(p.settings["dev"]["debug"], "1");
        assert!(p.packages["dev"].contains("insta"));
        assert!(p.build_override.contains("release"));
        assert_eq!(p.settings["profiling"]["inherits"], "release");
        assert!(!p.settings["dev"].contains_key("opt-level"));
    }

    #[test]
    fn compare_names_the_peers_and_finds_lockfile_candidates() {
        let dir = std::env::temp_dir().join(format!("crust-peers-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("Cargo.toml"), "[workspace]\nresolver = \"2\"\n[profile.dev]\ndebug = 1\n").unwrap();
        std::fs::write(dir.join("Cargo.lock"), "[[package]]\nname = \"similar\"\nversion = \"2\"\n").unwrap();
        let v = compare(&dir.join("Cargo.toml"), &data().unwrap()).unwrap();
        let levers = v["levers"].as_array().unwrap();
        let debug = levers.iter().find(|l| l["lever"] == "dev.debug").unwrap();
        assert!(debug["verdict"].as_str().unwrap().contains("line-tables-only"));
        assert!(debug["peers_doing_it"].as_u64().unwrap() >= 5);
        let pkg = levers.iter().find(|l| l["lever"] == "dev.package.<crate>.opt-level").unwrap();
        assert!(pkg["verdict"].as_str().unwrap().contains("similar"));
        std::fs::remove_dir_all(&dir).ok();
    }
}
