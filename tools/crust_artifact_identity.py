#!/usr/bin/env python3
"""CRust 23 (A4): build identities derived from Cargo and rustc, not typed by hand.

CRust 22's artifact store takes a v1 context (crate, rustc_version, target,
profile, features and three input hashes) that the caller wrote. This tool
derives those values from the real project:

* ``rustc_version``: ``rustc -vV`` (release, commit hash, LLVM), never a label;
* ``target``: the given triple, else rustc's host;
* ``source_sha256``: every file of the crate's package directory (git's view
  when the package is in a git work tree, nested packages excluded, as
  ``cargo package`` does);
* ``dependencies_sha256``: Cargo.lock's bytes plus the sources of every path
  (workspace) package the crate reaches through normal and build edges;
* ``rustflags_sha256``: the RUSTFLAGS family, CARGO_PROFILE_*/CARGO_BUILD_*
  variables, every ``.cargo/config(.toml)`` Cargo would read, and the
  workspace's ``[profile]`` tables.

It is stronger than a hand-written context and still not a rustc-attested
identity: what build scripts read from the environment, native libraries, the
linker and proc-macro behaviour are not covered, and the evidence says so.
A matching context therefore still never authorises linking a cached
artifact; it narrows *why* two builds differ (``compare``).
"""
from __future__ import annotations

import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
from typing import Any, Iterable

TOOLS_DIR = str(Path(__file__).resolve().parent)
if TOOLS_DIR not in sys.path:
    sys.path.insert(0, TOOLS_DIR)
import crust_artifact_cache as cache  # noqa: E402

SKIP_DIRS = {"target", ".git", ".hg", ".svn", "node_modules", "__pycache__"}
FLAG_ENV_PREFIXES = ("CARGO_PROFILE_", "CARGO_BUILD_", "CARGO_TARGET_", "CARGO_ENCODED_RUSTFLAGS",
                     "CARGO_ENCODED_RUSTDOCFLAGS")
FLAG_ENV_NAMES = ("RUSTFLAGS", "RUSTDOCFLAGS", "RUSTC_BOOTSTRAP", "RUSTC", "RUSTC_WRAPPER",
                  "RUSTC_WORKSPACE_WRAPPER", "CARGO_INCREMENTAL")
NOT_COVERED = (
    "environment variables read by build scripts (cargo:rerun-if-env-changed) beyond the flag family",
    "native libraries, pkg-config results and the system linker",
    "proc-macro side effects and non-deterministic build scripts",
    "files outside the package directories (include_bytes! of ../ paths, generated files)",
    "registry crate contents beyond the checksums Cargo.lock pins",
)


class IdentityError(ValueError):
    pass


def _sha(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def _file_sha(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as fh:
        for chunk in iter(lambda: fh.read(cache.CHUNK), b""):
            h.update(chunk)
    return h.hexdigest()


def rustc_identity(rustc: str = "rustc") -> dict[str, str]:
    """``rustc -vV`` parsed: release, commit-hash, host, LLVM version."""
    try:
        out = subprocess.run([rustc, "-vV"], capture_output=True, text=True, timeout=30, check=True).stdout
    except (OSError, subprocess.SubprocessError) as exc:
        raise IdentityError(f"cannot run {rustc} -vV: {exc}") from exc
    lines = out.strip().splitlines()
    fields = {"banner": lines[0].strip() if lines else ""}
    for line in lines[1:]:
        key, sep, value = line.partition(":")
        if sep:
            fields[key.strip()] = value.strip()
    if not fields.get("release") or not fields.get("host"):
        raise IdentityError(f"{rustc} -vV gave no release/host")
    return fields


def rustc_version_string(ident: dict[str, str]) -> str:
    parts = [f"rustc {ident['release']}"]
    for key in ("commit-hash", "LLVM version"):
        if ident.get(key) and ident[key] != "unknown":
            parts.append(f"{key}={ident[key]}")
    return "; ".join(parts)


def load_metadata(manifest: Path, metadata_file: Path | None = None, cargo: str = "cargo") -> dict[str, Any]:
    if metadata_file is not None:
        try:
            return json.loads(metadata_file.read_text(encoding="utf-8"))
        except (OSError, ValueError) as exc:
            raise IdentityError(f"cannot read metadata {metadata_file}: {exc}") from exc
    cmd = [cargo, "metadata", "--format-version", "1", "--manifest-path", str(manifest), "--locked"]
    for extra in (["--offline"], []):
        proc = subprocess.run(cmd + extra, capture_output=True, text=True, timeout=600)
        if proc.returncode == 0:
            return json.loads(proc.stdout)
    raise IdentityError(f"cargo metadata failed: {proc.stderr.strip()[-400:]}")


def find_package(meta: dict[str, Any], name: str) -> dict[str, Any]:
    members = set(meta.get("workspace_members") or [])
    hits = [p for p in meta.get("packages", []) if p.get("name") == name and p.get("id") in members]
    if not hits:
        hits = [p for p in meta.get("packages", []) if p.get("name") == name and p.get("source") is None]
    if len(hits) != 1:
        raise IdentityError(f"package {name!r}: {len(hits)} local matches in the metadata")
    return hits[0]


def path_closure(meta: dict[str, Any], root_id: str, *, dev: bool = False) -> list[dict[str, Any]]:
    """Local (path) packages reachable from ``root_id`` through normal/build edges."""
    nodes = {n["id"]: n for n in (meta.get("resolve") or {}).get("nodes", [])}
    if not nodes:
        raise IdentityError("metadata has no resolve graph (was it made with --no-deps?)")
    by_id = {p["id"]: p for p in meta.get("packages", [])}
    seen, todo = {root_id}, [root_id]
    while todo:
        node = nodes.get(todo.pop())
        if node is None:
            continue
        for dep in node.get("deps", []):
            kinds = {k.get("kind") for k in dep.get("dep_kinds", [])} or {None}
            if not dev and kinds <= {"dev"}:
                continue
            if dep["pkg"] not in seen:
                seen.add(dep["pkg"])
                todo.append(dep["pkg"])
    seen.discard(root_id)
    return sorted((by_id[i] for i in seen if i in by_id and by_id[i].get("source") is None),
                  key=lambda p: (p["name"], p.get("version", "")))


NON_BUILD_KINDS = {"test", "bench", "example"}
NON_BUILD_DIRS = {"tests", "benches", "examples"}
METHOD = "crust_artifact_identity 23.3"


def non_build_dirs(pkg: dict[str, Any]) -> list[str]:
    """Top-level ``tests/``, ``benches/``, ``examples/`` folders that hold only test/bench/example targets
    (per ``cargo metadata``): a lib or bin build never compiles them, so they leave the identity of a
    non-test build. A folder that also holds a lib/bin/proc-macro/build-script source stays in."""
    base = Path(pkg["manifest_path"]).resolve().parent
    first: dict[str, set[str]] = {}
    for target in pkg.get("targets") or []:
        try:
            rel = Path(target["src_path"]).resolve().relative_to(base)
        except ValueError:
            continue  # a source outside the package (`path = "../x.rs"`): not ours to drop
        kinds = set(target.get("kind") or [])
        top = rel.parts[0] if len(rel.parts) > 1 else ""
        first.setdefault(top, set()).add("aux" if kinds and kinds <= NON_BUILD_KINDS else "build")
    return sorted(d for d, roles in first.items() if d in NON_BUILD_DIRS and roles == {"aux"})


def _package_dirs(meta: dict[str, Any]) -> list[Path]:
    return [Path(p["manifest_path"]).resolve().parent for p in meta.get("packages", [])
            if p.get("source") is None and p.get("manifest_path")]


def _git_files(folder: Path) -> list[Path] | None:
    try:
        top = subprocess.run(["git", "-C", str(folder), "rev-parse", "--show-toplevel"],
                             capture_output=True, text=True, timeout=30)
        if top.returncode != 0:
            return None
        out = subprocess.run(["git", "-C", str(folder), "ls-files", "-z", "--cached", "--others",
                              "--exclude-standard", "--", "."],
                             capture_output=True, timeout=120, check=True).stdout
    except (OSError, subprocess.SubprocessError):
        return None
    return [folder / rel for rel in out.decode("utf-8", "surrogateescape").split("\0") if rel]


def _walk_files(folder: Path) -> list[Path]:
    files: list[Path] = []
    for here, dirs, names in os.walk(folder):
        dirs[:] = sorted(d for d in dirs if d not in SKIP_DIRS and not d.startswith("."))
        files.extend(Path(here) / n for n in names)
    return files


class GitListing:
    """One `git ls-files` for a whole work tree, sliced per folder (a workspace pass would otherwise
    start git once per package)."""

    def __init__(self, root: Path):
        listed = _git_files(root)
        self.root = str(root.resolve()) + os.sep
        self.paths = sorted(str(p) for p in listed) if listed is not None else None

    def under(self, folder: Path) -> list[Path] | None:
        prefix = str(folder) + os.sep
        if self.paths is None or not prefix.startswith(self.root):
            return None
        import bisect
        lo = bisect.bisect_left(self.paths, prefix)
        hi = bisect.bisect_left(self.paths, prefix[:-1] + chr(ord(os.sep) + 1))
        return [Path(x) for x in self.paths[lo:hi]]


def tree_digest(folder: Path, nested: Iterable[Path] = (), listing: GitListing | None = None,
                leave_out: Iterable[str] = ()) -> dict[str, Any]:
    """One SHA-256 over (relative path, content hash) of a package's files; ``leave_out`` names top-level
    folders that cannot reach the build in question (see ``non_build_dirs``)."""
    folder = folder.resolve()
    dropped = tuple(d + "/" for d in leave_out)
    # string prefixes, not Path.parents: this runs for every file of every package
    base = str(folder) + os.sep
    skip = tuple(str(n) + os.sep for n in nested if str(n).startswith(base))
    files = listing.under(folder) if listing is not None else None
    if files is None:
        files = _git_files(folder)
    source = "git"
    if files is None:
        files, source = _walk_files(folder), "walk"
    entries: list[tuple[str, str]] = []
    for path in files:
        if skip and (str(path) + os.sep).startswith(skip):
            continue
        rel = path.relative_to(folder).as_posix()
        if dropped and rel.startswith(dropped):
            continue
        if path.is_symlink():
            entries.append((rel, "symlink:" + os.readlink(path)))
        elif path.is_file():
            entries.append((rel, _file_sha(path)))
        # a path git lists but that is gone (deleted, uncommitted) is simply absent
    entries.sort()
    return {"sha256": _sha(cache.canonical_json(entries)), "files": len(entries), "listing": source,
            "left_out": sorted(leave_out)}


def _config_files(start: Path) -> list[Path]:
    found: list[Path] = []
    for folder in [start, *start.parents]:
        for name in ("config.toml", "config"):
            cand = folder / ".cargo" / name
            if cand.is_file():
                found.append(cand)
    home = Path(os.environ.get("CARGO_HOME") or Path.home() / ".cargo")
    for name in ("config.toml", "config"):
        cand = home / name
        if cand.is_file() and cand not in found:
            found.append(cand)
    return found


def _profile_tables(workspace_manifest: Path) -> str:
    raw = workspace_manifest.read_bytes()
    try:
        import tomllib  # Python 3.11+
    except ModuleNotFoundError:
        return "whole-manifest:" + _sha(raw)  # conservative: any manifest edit changes it
    try:
        profiles = tomllib.loads(raw.decode("utf-8")).get("profile", {})
    except (ValueError, UnicodeError):
        return "whole-manifest:" + _sha(raw)
    return "profile:" + _sha(cache.canonical_json(profiles))


def flags_digest(manifest_dir: Path, workspace_manifest: Path, env: dict[str, str] | None = None,
                 profiles: str | None = None) -> dict[str, Any]:
    env = dict(os.environ if env is None else env)
    chosen = {k: v for k, v in sorted(env.items())
              if k in FLAG_ENV_NAMES or k.startswith(FLAG_ENV_PREFIXES)}
    configs = {str(p): _file_sha(p) for p in _config_files(manifest_dir)}
    profiles = profiles or _profile_tables(workspace_manifest)
    record = {"env": chosen, "configs": configs, "profiles": profiles}
    return {"sha256": _sha(cache.canonical_json(record)), "env": sorted(chosen), "configs": sorted(configs),
            "profiles": profiles.split(":", 1)[0]}


def features_label(features: list[str], no_default: bool, all_features: bool) -> str:
    if all_features:
        return "all-features"
    chosen = sorted({f.strip() for item in features for f in item.split(",") if f.strip()})
    base = "no-default" if no_default else "default"
    return base + (":" + ",".join(chosen) if chosen else "")


def derive(manifest: Path, package: str, *, profile: str = "dev", target: str | None = None,
           features: list[str] | None = None, no_default_features: bool = False,
           all_features: bool = False, tests: bool = False, metadata_file: Path | None = None,
           rustc: str = "rustc", cargo: str = "cargo", env: dict[str, str] | None = None) -> dict[str, Any]:
    manifest = manifest.resolve()
    meta = load_metadata(manifest, metadata_file, cargo)
    return _derive_from(meta, find_package(meta, package), rustc_identity(rustc), manifest, {},
                        profile=profile, target=target,
                        features=features_label(features or [], no_default_features, all_features),
                        tests=tests, env=env)


def _derive_from(meta: dict[str, Any], pkg: dict[str, Any], ident: dict[str, str], manifest: Path,
                 memo: dict[str, Any], *, profile: str, target: str | None, features: str, tests: bool,
                 env: dict[str, str] | None) -> dict[str, Any]:
    """One package's identity; ``memo`` shares folder digests, flag digests and the lockfile hash
    between packages of the same workspace pass (each folder hashed once)."""
    if "nested" not in memo:
        memo["nested"] = _package_dirs(meta)
        memo["root"] = Path(meta.get("workspace_root") or manifest.parent).resolve()
        lock = memo["root"] / "Cargo.lock"
        if not lock.is_file():
            raise IdentityError(f"no Cargo.lock at {memo['root']}: dependency identity needs a lockfile")
        memo["lock"] = _file_sha(lock)
        memo["trees"], memo["flags"] = {}, {}
        memo["profiles"] = _profile_tables(memo["root"] / "Cargo.toml")
        memo["listing"] = GitListing(memo["root"])
    nested, workspace_root, lock_sha = memo["nested"], memo["root"], memo["lock"]

    def digest(package: dict[str, Any], whole: bool) -> dict[str, Any]:
        # a dependency is only ever built as a lib: its tests/benches/examples never count;
        # the crate itself keeps them for a test build (`whole`)
        folder = Path(package["manifest_path"]).resolve().parent
        leave = () if whole else tuple(non_build_dirs(package))
        key = (folder, leave)
        if key not in memo["trees"]:
            memo["trees"][key] = tree_digest(folder, nested, memo["listing"], leave)
        return memo["trees"][key]

    pkg_dir = Path(pkg["manifest_path"]).resolve().parent
    src = digest(pkg, tests)
    local = path_closure(meta, pkg["id"], dev=tests)
    local_hashes = {f"{p['name']}@{p.get('version', '')}": digest(p, False)["sha256"] for p in local}
    deps_sha = _sha(cache.canonical_json({"lockfile": lock_sha, "path_packages": local_hashes}))
    if pkg_dir not in memo["flags"]:
        memo["flags"][pkg_dir] = flags_digest(pkg_dir, workspace_root / "Cargo.toml", env, memo["profiles"])
    flags = memo["flags"][pkg_dir]

    context = {
        "schema_version": 1,
        "crate": f"{pkg['name']}@{pkg.get('version', '')}" + (" [tests]" if tests else ""),
        "rustc_version": rustc_version_string(ident),
        "target": target or ident["host"],
        "profile": profile,
        "features": features,
        "source_sha256": src["sha256"],
        "dependencies_sha256": deps_sha,
        "rustflags_sha256": flags["sha256"],
    }
    cache._validate_context(context)
    evidence = {
        "derived_by": METHOD,
        "package_dir": str(pkg_dir),
        "source": {"files": src["files"], "listing": src["listing"], "left_out": src["left_out"]},
        "dependencies": {"lockfile_sha256": lock_sha, "path_packages": local_hashes},
        "flags": {"env": flags["env"], "configs": flags["configs"], "profiles": flags["profiles"]},
        "rustc": ident,
        "not_covered": list(NOT_COVERED),
        "reuse_authorized": False,
    }
    return {"context": context, "context_hash": cache.context_id(context), "evidence": evidence}


def snapshot(manifest: Path, *, profile: str = "dev", target: str | None = None,
             metadata_file: Path | None = None, rustc: str = "rustc", cargo: str = "cargo",
             env: dict[str, str] | None = None) -> dict[str, Any]:
    """A6: every workspace member's identity (default features) in one pass: what a cache keyed on these
    identities would hold after this build. ``hit_rate`` compares two snapshots."""
    import time
    began = time.perf_counter()
    manifest = manifest.resolve()
    meta = load_metadata(manifest, metadata_file, cargo)
    ident = rustc_identity(rustc)
    members = set(meta.get("workspace_members") or [])
    memo: dict[str, Any] = {}
    crates: dict[str, dict[str, Any]] = {}
    for pkg in sorted((p for p in meta.get("packages", []) if p.get("id") in members), key=lambda p: p["name"]):
        res = _derive_from(meta, pkg, ident, manifest, memo, profile=profile, target=target,
                           features="default", tests=False, env=env)
        ctx = res["context"]
        crates[ctx["crate"]] = {"hash": res["context_hash"], "source": ctx["source_sha256"],
                                "dependencies": ctx["dependencies_sha256"], "flags": ctx["rustflags_sha256"],
                                "path_packages": len(res["evidence"]["dependencies"]["path_packages"])}
    return {"schema_version": 1, "kind": "crust-identity-snapshot", "derived_by": METHOD,
            "rustc_version": rustc_version_string(ident), "target": target or ident["host"], "profile": profile,
            "lockfile_sha256": memo.get("lock"), "crates": crates,
            "seconds": round(time.perf_counter() - began, 2), "reuse_authorized": False}


def hit_rate(before: dict[str, Any], after: dict[str, Any]) -> dict[str, Any]:
    """Between two snapshots: the crates whose identity stayed (an identity-keyed cache would hit) and, for
    the rest, why they missed: their own source, only their dependencies (a cascade) or flags/toolchain."""
    if before.get("derived_by") != after.get("derived_by"):
        # a different derivation method hashes differently: every crate would "miss"
        return {"comparable": False, "derived_by": [before.get("derived_by"), after.get("derived_by")],
                "crates": 0, "hits": 0, "misses": 0, "hit_rate": None, "missed_own_source": [],
                "missed_cascade_only": [], "missed_flags_or_toolchain": [], "added": [], "removed": [],
                "toolchain_changed": False, "lockfile_changed": False}
    a, b = before.get("crates") or {}, after.get("crates") or {}
    common = sorted(set(a) & set(b))
    hits = [c for c in common if a[c]["hash"] == b[c]["hash"]]
    own = [c for c in common if a[c]["source"] != b[c]["source"]]
    cascade = [c for c in common if a[c]["hash"] != b[c]["hash"] and a[c]["source"] == b[c]["source"]
               and a[c]["dependencies"] != b[c]["dependencies"]]
    other = [c for c in common if a[c]["hash"] != b[c]["hash"] and c not in own and c not in cascade]
    return {
        "comparable": True,
        "crates": len(common), "hits": len(hits), "misses": len(common) - len(hits),
        "hit_rate": round(len(hits) / len(common), 4) if common else None,
        "missed_own_source": own, "missed_cascade_only": cascade, "missed_flags_or_toolchain": other,
        "added": sorted(set(b) - set(a)), "removed": sorted(set(a) - set(b)),
        "toolchain_changed": before.get("rustc_version") != after.get("rustc_version"),
        "lockfile_changed": before.get("lockfile_sha256") != after.get("lockfile_sha256"),
    }


def compare(a: dict[str, Any], b: dict[str, Any]) -> dict[str, Any]:
    """Which context fields differ, plus the path packages that changed when both carry evidence."""
    ca, cb = a.get("context", a), b.get("context", b)
    cache._validate_context(ca)
    cache._validate_context(cb)
    differ = sorted(k for k in cache.CONTEXT_FIELDS if ca[k] != cb[k])
    out: dict[str, Any] = {"same_identity": not differ, "differ": differ,
                           "hash_a": cache.context_id(ca), "hash_b": cache.context_id(cb)}
    ea, eb = a.get("evidence"), b.get("evidence")
    if "dependencies_sha256" in differ and ea and eb:
        pa, pb = ea["dependencies"]["path_packages"], eb["dependencies"]["path_packages"]
        out["path_packages_changed"] = sorted(k for k in set(pa) | set(pb) if pa.get(k) != pb.get(k))
        out["lockfile_changed"] = ea["dependencies"]["lockfile_sha256"] != eb["dependencies"]["lockfile_sha256"]
    if "rustflags_sha256" in differ and ea and eb:
        out["flag_inputs"] = {"env": sorted(set(ea["flags"]["env"]) ^ set(eb["flags"]["env"])),
                              "configs": sorted(set(ea["flags"]["configs"]) ^ set(eb["flags"]["configs"]))}
    return out


def _crate_token(crate: str) -> str:
    """The trace's crate_id for a context's ``name@version``: rustc sees the name with ``_``."""
    import crust_rustc_trace as trace
    return trace.safe_token(crate.split("@", 1)[0].replace("-", "_"))


def attest(derived: dict[str, Any], trace_dir: Path) -> dict[str, Any]:
    """A3: pair a derived identity with what Cargo actually told rustc for that crate.

    The trace (CRust 17 wrapper, CRust 23 fields) holds each unit's ``-C metadata`` (Cargo's own hash
    over features, profile, dependencies, rustc and target), a hash of its ``--cfg feature`` list, the
    opt-level and an explicit target. ``attested_hash`` covers both sides: equal attested hashes mean
    the sources, the derived inputs *and* Cargo's unit decisions were the same."""
    import crust_rustc_trace as trace
    context = derived.get("context", derived)
    cache._validate_context(context)
    token = _crate_token(context["crate"])
    events = [e for e in trace.read_events(trace_dir)
              if e.get("crate_id") == token and e["success"] and not e["is_probe"]]
    if not events:
        raise IdentityError(f"the trace holds no successful compilation of {context['crate']}")
    units = sorted({(e.get("crate_type") or "?", e.get("cargo_metadata") or "", e.get("features_sha256") or "",
                     e.get("opt_level") or "", e.get("target_triple") or "") for e in events})
    if any(not u[1] for u in units):
        raise IdentityError("trace events lack cargo_metadata: record them with the CRust 23 wrapper")
    problems = []
    for kind, _meta, _feat, _opt, target in units:
        if target and target != context["target"]:
            problems.append(f"{kind}: rustc got --target {target}, the identity says {context['target']}")
    unit_rows = [dict(zip(("crate_type", "cargo_metadata", "features_sha256", "opt_level", "target_triple"), u))
                 for u in units]
    attested = _sha(cache.canonical_json({"context": cache.context_id(context), "units": unit_rows}))
    return {"schema_version": 1, "context": context, "context_hash": cache.context_id(context),
            "units": unit_rows, "attested_hash": attested, "consistent": not problems, "problems": problems,
            "evidence": derived.get("evidence"), "reuse_authorized": False}


def compare_attested(a: dict[str, Any], b: dict[str, Any]) -> dict[str, Any]:
    """compare() plus Cargo's side: a unit hash that moved while every derived input stayed the same means
    the derived identity missed an input (it is then unsound for that change, and says so)."""
    out = compare(a, b)
    meta_a = {u["cargo_metadata"] for u in a.get("units", [])}
    meta_b = {u["cargo_metadata"] for u in b.get("units", [])}
    if meta_a and meta_b:
        out["cargo_units_same"] = meta_a == meta_b
        out["missed_input"] = out["same_identity"] and meta_a != meta_b
        out["same_attested"] = a.get("attested_hash") == b.get("attested_hash")
    return out


def _write_exclusive(path: Path, data: dict[str, Any]) -> None:
    with path.open("x", encoding="utf-8") as fh:
        json.dump(data, fh, indent=2, sort_keys=True)
        fh.write("\n")


def build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    subs = parser.add_subparsers(dest="command", required=True)
    d = subs.add_parser("derive", help="derive a v1 context from Cargo metadata, rustc and the sources")
    d.add_argument("--manifest-path", default="Cargo.toml")
    d.add_argument("--package", "-p", required=True)
    d.add_argument("--profile", default="dev")
    d.add_argument("--target")
    d.add_argument("--features", "-F", action="append", default=[])
    d.add_argument("--no-default-features", action="store_true")
    d.add_argument("--all-features", action="store_true")
    d.add_argument("--tests", action="store_true", help="include dev-dependencies (a test build)")
    d.add_argument("--metadata", help="reuse a saved `cargo metadata --format-version 1` JSON")
    d.add_argument("--rustc", default=os.environ.get("RUSTC", "rustc"))
    d.add_argument("--out", help="write the context (for `crust_artifact_cache.py --context`); never overwrites")
    d.add_argument("--evidence-out", help="write context + evidence (for `compare`); never overwrites")
    n = subs.add_parser("snapshot", help="every workspace member's identity in one pass (A6)")
    n.add_argument("--manifest-path", default="Cargo.toml")
    n.add_argument("--profile", default="dev")
    n.add_argument("--target")
    n.add_argument("--metadata", help="reuse a saved `cargo metadata --format-version 1` JSON")
    n.add_argument("--rustc", default=os.environ.get("RUSTC", "rustc"))
    n.add_argument("--out", help="write the snapshot; never overwrites")
    h = subs.add_parser("hits", help="what an identity-keyed cache would have hit between two snapshots")
    h.add_argument("before")
    h.add_argument("after")
    t = subs.add_parser("attest", help="pair a derived identity (--evidence-out file) with a rustc trace")
    t.add_argument("evidence")
    t.add_argument("--trace", required=True, help="CRUST_RUSTC_TRACE_DIR of the build")
    t.add_argument("--out", help="write the attested record; never overwrites")
    c = subs.add_parser("compare", help="why two derived (or attested) identities differ")
    c.add_argument("a")
    c.add_argument("b")
    return parser


def main(argv: list[str] | None = None) -> int:
    args = build_parser().parse_args(argv)
    try:
        if args.command == "derive":
            result = derive(Path(args.manifest_path), args.package, profile=args.profile, target=args.target,
                            features=args.features, no_default_features=args.no_default_features,
                            all_features=args.all_features, tests=args.tests,
                            metadata_file=Path(args.metadata) if args.metadata else None, rustc=args.rustc)
            if args.out:
                _write_exclusive(Path(args.out), result["context"])
            if args.evidence_out:
                _write_exclusive(Path(args.evidence_out), result)
        elif args.command == "snapshot":
            result = snapshot(Path(args.manifest_path), profile=args.profile, target=args.target,
                              metadata_file=Path(args.metadata) if args.metadata else None, rustc=args.rustc)
            if args.out:
                _write_exclusive(Path(args.out), result)
        elif args.command == "hits":
            load = lambda p: json.loads(Path(p).read_text(encoding="utf-8"))  # noqa: E731
            result = hit_rate(load(args.before), load(args.after))
        elif args.command == "attest":
            result = attest(json.loads(Path(args.evidence).read_text(encoding="utf-8")), Path(args.trace))
            if args.out:
                _write_exclusive(Path(args.out), result)
            print(json.dumps(result, indent=2, sort_keys=True))
            return 0 if result["consistent"] else 1
        else:
            load = lambda p: json.loads(Path(p).read_text(encoding="utf-8"))  # noqa: E731
            a, b = load(args.a), load(args.b)
            result = compare_attested(a, b) if "units" in a and "units" in b else compare(a, b)
            print(json.dumps(result, indent=2, sort_keys=True))
            return 0 if result["same_identity"] and not result.get("missed_input") else 1
        print(json.dumps(result, indent=2, sort_keys=True))
        return 0
    except (IdentityError, cache.CacheError, OSError, ValueError, subprocess.SubprocessError) as exc:
        print(f"CRust Artifact Identity: {exc}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    raise SystemExit(main())
