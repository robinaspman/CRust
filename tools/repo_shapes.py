"""Workspace shape of each cloned repository: its member crates and the longest chain of path dependencies between
them (the critical path cargo cannot build in parallel). Reads Cargo.toml files only, no cargo, no network.
Args: CLONES_DIR OUT.json"""
import glob
import json
import sys
import tomllib
from pathlib import Path

root, out = Path(sys.argv[1]).expanduser(), Path(sys.argv[2])


def load(path):
    try:
        return tomllib.loads(path.read_text(errors="ignore"))
    except (OSError, tomllib.TOMLDecodeError):
        return None


def members(repo):
    """Every package manifest of the repo's workspaces (a repo may hold several), skipping vendored/test fixtures."""
    found = {}
    for top in [repo / "Cargo.toml", *repo.glob("*/Cargo.toml")]:
        doc = load(top) if top.is_file() else None
        ws = (doc or {}).get("workspace")
        if not ws:
            continue
        excluded = {(top.parent / e).resolve() for e in ws.get("exclude", [])}
        for pattern in ws.get("members", []) + ([] if "package" not in doc else ["."]):
            for d in glob.glob(str(top.parent / pattern)):
                m = Path(d) / "Cargo.toml"
                if m.is_file() and Path(d).resolve() not in excluded:
                    pkg = (load(m) or {}).get("package", {})
                    if isinstance(pkg.get("name"), str):
                        found[Path(d).resolve()] = (pkg["name"], m)
    # crates reached by a path dependency inside the repo count too: rust-lang/rust lists `compiler/rustc` as a
    # member and reaches its 200+ compiler crates only through path deps
    queue = list(found.values())
    while queue:
        _, manifest = queue.pop()
        doc = load(manifest) or {}
        tables = [doc.get("dependencies", {}), doc.get("build-dependencies", {})]
        for target in doc.get("target", {}).values():
            if isinstance(target, dict):
                tables += [target.get("dependencies", {}), target.get("build-dependencies", {})]
        for table in tables:
            for spec in table.values():
                if not isinstance(spec, dict) or "path" not in spec:
                    continue
                d = (manifest.parent / spec["path"]).resolve()
                m = d / "Cargo.toml"
                if d in found or not m.is_file() or not d.is_relative_to(repo.resolve()):
                    continue
                pkg = (load(m) or {}).get("package", {})
                if isinstance(pkg.get("name"), str):
                    found[d] = (pkg["name"], m)
                    queue.append(found[d])
    if not found and (repo / "Cargo.toml").is_file():  # a single crate
        pkg = (load(repo / "Cargo.toml") or {}).get("package", {})
        if isinstance(pkg.get("name"), str):
            found[repo.resolve()] = (pkg["name"], repo / "Cargo.toml")
    return found


def internal_deps(manifest, dirs, ws_paths):
    """Members this package depends on (normal + build deps, not dev): `path = …` or `workspace = true` naming a
    workspace dependency that has a path."""
    doc = load(manifest) or {}
    tables = [doc.get("dependencies", {}), doc.get("build-dependencies", {})]
    for target in doc.get("target", {}).values():
        if isinstance(target, dict):
            tables += [target.get("dependencies", {}), target.get("build-dependencies", {})]
    out = set()
    for table in tables:
        for key, spec in table.items():
            if not isinstance(spec, dict):
                continue
            name = spec.get("package", key)
            if "path" in spec:
                d = (manifest.parent / spec["path"]).resolve()
                if d in dirs:
                    out.add(dirs[d])
            elif spec.get("workspace") and name in ws_paths:
                out.add(name)
    return out


rows = []
for repo in sorted(p for p in root.iterdir() if p.is_dir()):
    found = members(repo)
    if not found:
        continue
    dirs = {d: name for d, (name, _) in found.items()}
    names = set(dirs.values())
    # [workspace.dependencies] entries with a path, from every workspace root
    ws_paths = set()
    for top in [repo / "Cargo.toml", *repo.glob("*/Cargo.toml")]:
        for key, spec in ((load(top) or {}).get("workspace", {}).get("dependencies", {}) or {}).items():
            if isinstance(spec, dict) and "path" in spec:
                ws_paths.add(spec.get("package", key))
    graph = {name: internal_deps(m, dirs, ws_paths) & names - {name} for _, (name, m) in found.items()}

    # longest chain by a memoised DFS (linear in the graph); an edge back into the path (a cycle) is ignored
    memo, on_path = {}, set()

    def depth(name):
        if name in memo:
            return memo[name]
        on_path.add(name)
        best = (0, ())
        for dep in sorted(graph.get(name, ())):
            if dep in on_path:
                continue
            d = depth(dep)
            if d[0] > best[0]:
                best = d
        on_path.discard(name)
        memo[name] = (best[0] + 1, (name, *best[1]))
        return memo[name]

    sys.setrecursionlimit(10000)
    longest = max((depth(n) for n in graph), default=(0, ()))
    fan_in = {n: sum(n in deps for deps in graph.values()) for n in graph}
    hub, hub_in = max(fan_in.items(), key=lambda kv: kv[1], default=("", 0))
    rows.append({
        "repo": repo.name,
        "crates": len(graph),
        "depth": longest[0],
        "chain": list(longest[1]),
        "edges": sum(len(v) for v in graph.values()),
        "hub": hub,
        "hub_dependents": hub_in,
    })

out.write_text(json.dumps({
    "schema_version": 1,
    "source": f"Cargo.toml workspaces of {len(rows)} full clones ({sys.argv[1]}), normal + build path deps",
    "repos": rows,
}, indent=1) + "\n")
print(f"{len(rows)} repos · deepest: " + ", ".join(f"{r['repo']} {r['depth']}" for r in sorted(rows, key=lambda r: -r["depth"])[:6]))
