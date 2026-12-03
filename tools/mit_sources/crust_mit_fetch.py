#!/usr/bin/env python3
"""Download reproducible MIT-eligible source snapshots for CRust research.

Python 3.10+ standard library only. Does not execute code or change Cargo.toml.
Verifies an MIT license text in the exact downloaded GitHub commit snapshot.
Research tool, not a complete license or supply-chain audit.
"""

from __future__ import annotations

import argparse
import datetime as dt
import hashlib
import json
import os
from pathlib import Path, PurePosixPath
import re
import shutil
import stat
import sys
import tempfile
import time
import urllib.error
import urllib.request
import urllib.parse
import zipfile

ROOT = Path(__file__).resolve().parent
GROUPS = ("core", "benchmark", "audit", "upstream")
REPO_RE = re.compile(r"^[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+$")
HEADERS = {
    "Accept": "application/vnd.github+json",
    "User-Agent": "CRust-MIT-Source-Fetcher/2.0",
    "X-GitHub-Api-Version": "2022-11-28",
}
MAX_UNPACKED_MIB = 500
MAX_ENTRIES = 100_000
MAX_SINGLE_FILE_MIB = 200
LOCK_SCHEMA_VERSION = 2


def valid_repo(repo: str) -> str:
    if not REPO_RE.fullmatch(repo) or ".." in repo or repo.startswith("-"):
        raise ValueError(f"Expected a GitHub owner/repo, got: {repo!r}")
    return repo


def load_catalog(path: Path) -> list[dict]:
    raw = json.loads(path.read_text(encoding="utf-8"))
    if raw.get("schema_version") != 1:
        raise ValueError("Unsupported catalog version")
    seen: set[str] = set()
    result = []
    for item in raw.get("projects", []):
        repo = valid_repo(item["repo"])
        if repo.lower() in seen:
            raise ValueError(f"Duplicate project: {repo}")
        if item["group"] not in GROUPS:
            raise ValueError(f"Invalid group: {item['group']}")
        seen.add(repo.lower())
        result.append(item)
    return result


def choose_projects(catalog: list[dict], groups: list[str], include_all: bool, extra: list[str]) -> list[dict]:
    selected = list(catalog) if include_all else [p for p in catalog if p["group"] in groups]
    seen = {p["repo"].lower() for p in selected}
    for repo in extra:
        repo = valid_repo(repo)
        if repo.lower() not in seen:
            selected.append({"repo": repo, "group": "custom", "use": "User-selected MIT eligibility check", "mode": "research-only"})
            seen.add(repo.lower())
    return selected


class GitHubAPIRedirectGuard(urllib.request.HTTPRedirectHandler):
    """Never forward a GitHub access token to a redirected third-party host."""

    def redirect_request(self, req, fp, code, msg, headers, newurl):
        target = urllib.parse.urlsplit(newurl)
        if target.scheme != "https" or target.hostname != "api.github.com":
            raise ValueError("Refusing GitHub API redirect outside api.github.com")
        return super().redirect_request(req, fp, code, msg, headers, newurl)


def get_json(url: str, token: str | None) -> dict:
    parsed = urllib.parse.urlsplit(url)
    if parsed.scheme != "https" or parsed.hostname != "api.github.com":
        raise ValueError("GitHub API requests must remain on api.github.com")
    headers = dict(HEADERS)
    if token:
        headers["Authorization"] = f"Bearer {token}"
    req = urllib.request.Request(url, headers=headers)
    opener = urllib.request.build_opener(GitHubAPIRedirectGuard())
    with opener.open(req, timeout=25) as response:
        return json.load(response)


def github_commit(repo: str, token: str | None) -> tuple[str, str, str | None]:
    meta = get_json(f"https://api.github.com/repos/{repo}", token)
    if meta.get("private"):
        raise ValueError("Private repositories are out of scope")
    if meta.get("archived"):
        print(f"  WARNING: {repo} is archived; check maintenance before use", file=sys.stderr)
    branch = meta.get("default_branch")
    if not isinstance(branch, str) or not branch:
        raise ValueError("GitHub did not supply a default branch")
    commit = get_json(f"https://api.github.com/repos/{repo}/commits/{urllib.parse.quote(branch, safe='')}", token)
    sha = commit.get("sha")
    if not isinstance(sha, str) or not re.fullmatch(r"[a-fA-F0-9]{40}", sha):
        raise ValueError("Invalid revision SHA received from GitHub")
    meta_license = meta.get("license") or {}
    return sha.lower(), branch, meta_license.get("spdx_id")


def download_zip(url: str, destination: Path, limit_mib: int) -> None:
    # GitHub public source snapshots. No auth header; tokens only go to api.github.com.
    req = urllib.request.Request(url, headers={"User-Agent": HEADERS["User-Agent"]})
    limit = limit_mib * 1024 * 1024
    total = 0
    with urllib.request.urlopen(req, timeout=90) as response, destination.open("wb") as out:
        if response.headers.get("Content-Length"):
            if int(response.headers["Content-Length"]) > limit:
                raise ValueError(f"Archive exceeds {limit_mib} MiB cap")
        while True:
            block = response.read(1024 * 1024)
            if not block:
                break
            total += len(block)
            if total > limit:
                raise ValueError(f"Archive exceeds {limit_mib} MiB cap")
            out.write(block)


def is_mit_text(value: str) -> bool:
    t = " ".join(value.lower().split())
    return (
        "permission is hereby granted, free of charge" in t
        and "without restriction" in t
        and "the above copyright notice and this permission notice" in t
        and "the software is provided" in t
        and "copyright" in t
    )


def candidate_license(relative: PurePosixPath) -> bool:
    parts = relative.parts
    if len(parts) == 1:
        return bool(re.fullmatch(r"(?i)(license(?:[-_.]mit)?(?:[.]txt|[.]md)?|mit(?:[.]txt|[.]md)?|copying(?:[-_.]mit)?(?:[.]txt)?)", parts[0]))
    return len(parts) == 2 and parts[0].lower() == "licenses" and parts[1].lower() in ("mit.txt", "mit.md", "mit")


def archive_root_and_mit(zf: zipfile.ZipFile) -> tuple[str, str, bytes]:
    roots = {n.filename.split("/", 1)[0] for n in zf.infolist() if n.filename and "/" in n.filename}
    if len(roots) != 1:
        raise ValueError("Unexpected archive root layout")
    root = next(iter(roots))
    matches = []
    for info in zf.infolist():
        if info.is_dir():
            continue
        p = PurePosixPath(info.filename)
        if not p.parts or p.parts[0] != root:
            continue
        rel = PurePosixPath(*p.parts[1:])
        if not candidate_license(rel) or info.file_size > 256_000:
            continue
        try:
            data = zf.read(info)
            if is_mit_text(data.decode("utf-8")):
                matches.append((str(rel), data))
        except (UnicodeDecodeError, RuntimeError):
            continue
    if not matches:
        raise ValueError("No valid root MIT license text found in downloaded revision")
    # Prefer project-level LICENSE-MIT over generic LICENSE, then REUSE license.
    matches.sort(key=lambda t: (0 if t[0].upper().startswith("LICENSE-MIT") else 1, len(t[0])))
    return root, matches[0][0], matches[0][1]


def validate_archive_layout(zf: zipfile.ZipFile) -> str:
    """Reject unsafe ZIP entries even when the user does not request extraction."""
    entries = zf.infolist()
    if len(entries) > MAX_ENTRIES:
        raise ValueError(f"Snapshot exceeds safe entry limit ({MAX_ENTRIES})")
    if sum(info.file_size for info in entries) > MAX_UNPACKED_MIB * 1024 * 1024:
        raise ValueError(f"Snapshot exceeds {MAX_UNPACKED_MIB} MiB expanded-size limit")
    roots: set[str] = set()
    seen: set[str] = set()
    seen_folded: set[str] = set()
    for info in entries:
        name = info.filename
        if not name or "\\" in name or "\x00" in name or name.startswith("/"):
            raise ValueError(f"Unsafe archive member path: {name!r}")
        parts = name.rstrip("/").split("/")
        if any(part in ("", ".", "..") for part in parts) or ":" in parts[0]:
            raise ValueError(f"Unsafe archive member path: {name!r}")
        if len(parts) < 2 and not info.is_dir():
            raise ValueError("Unexpected archive root layout")
        roots.add(parts[0])
        canonical = "/".join(parts)
        if canonical in seen or canonical.casefold() in seen_folded:
            raise ValueError(f"Duplicate or case-conflicting archive entry: {canonical}")
        seen.add(canonical)
        seen_folded.add(canonical.casefold())
        if info.file_size > MAX_SINGLE_FILE_MIB * 1024 * 1024:
            raise ValueError("Archive contains oversized file")
        mode = (info.external_attr >> 16) & 0xFFFF
        if stat.S_ISLNK(mode):
            raise ValueError(f"Archive contains a symlink: {name}; refused")
        kind = stat.S_IFMT(mode)
        if kind not in (0, stat.S_IFDIR, stat.S_IFREG):
            raise ValueError(f"Archive contains a special file: {name}")
    if len(roots) != 1:
        raise ValueError("Unexpected archive root layout")
    return next(iter(roots))


def inspect_archive(path: Path, declared_spdx: str | None) -> tuple[str, str, bytes]:
    # GitHub's declared SPDX is useful corroboration, but actual license text
    # in the pinned source archive remains mandatory.
    if declared_spdx and declared_spdx.upper() != "NOASSERTION":
        has_mit_option = bool(re.search(r"(?<![A-Z])MIT(?![A-Z])", declared_spdx, re.I))
        # `MIT AND GPL-3.0` is NOT equivalent to an MIT licensing option.
        if not has_mit_option or re.search(r"\b(?:AND|WITH)\b", declared_spdx, re.I):
            raise ValueError(f"GitHub repository declares non-MIT-only-option SPDX license: {declared_spdx}")
    with zipfile.ZipFile(path, "r") as zf:
        root = validate_archive_layout(zf)
        damaged = zf.testzip()
        if damaged:
            raise ValueError(f"Corrupt archive member: {damaged}")
        reported_root, name, data = archive_root_and_mit(zf)
        if root != reported_root:
            raise ValueError("Archive root changed during inspection")
        return root, name, data


def safe_extract(source: Path, target: Path, archive_root: str) -> None:
    if target.exists() or target.is_symlink():
        raise FileExistsError(f"Source destination already exists: {target}")
    with zipfile.ZipFile(source) as zf:
        if validate_archive_layout(zf) != archive_root:
            raise ValueError("Unexpected archive root in source snapshot")
        parent = target.parent
        parent.mkdir(parents=True, exist_ok=True)
        with tempfile.TemporaryDirectory(prefix="crust-extract-", dir=parent) as tmp:
            stage = Path(tmp) / "snapshot"
            stage.mkdir()
            for info in zf.infolist():
                rel = PurePosixPath(*PurePosixPath(info.filename).parts[1:])
                if not rel.parts:
                    continue
                dest = stage.joinpath(*rel.parts)
                if info.is_dir():
                    dest.mkdir(parents=True, exist_ok=True)
                else:
                    dest.parent.mkdir(parents=True, exist_ok=True)
                    with zf.open(info) as origin, dest.open("wb") as out:
                        shutil.copyfileobj(origin, out, length=1024 * 1024)
            stage.rename(target)


def verify_extracted_tree(archive: Path, target: Path, archive_root: str) -> None:
    """Expensive but exact check that an extracted research tree matches its ZIP."""
    if not target.is_dir() or target.is_symlink():
        raise ValueError(f"Missing or unsafe extracted source tree: {target}")
    expected: set[str] = set()
    with zipfile.ZipFile(archive) as zf:
        if validate_archive_layout(zf) != archive_root:
            raise ValueError("Archive root mismatch")
        for info in zf.infolist():
            rel = PurePosixPath(*PurePosixPath(info.filename).parts[1:])
            if not rel.parts or info.is_dir():
                continue
            key = rel.as_posix()
            expected.add(key)
            disk_path = target.joinpath(*rel.parts)
            if not disk_path.is_file() or disk_path.is_symlink():
                raise ValueError(f"Missing or unsafe extracted file: {key}")
            h = hashlib.sha256()
            with zf.open(info) as handle:
                for block in iter(lambda: handle.read(1024 * 1024), b""):
                    h.update(block)
            if sha256(disk_path) != h.hexdigest():
                raise ValueError(f"Extracted file differs from pinned archive: {key}")
    actual: set[str] = set()
    for child in target.rglob("*"):
        if child.is_symlink():
            raise ValueError("Extracted tree has a symlink")
        if child.is_file():
            actual.add(child.relative_to(target).as_posix())
    if actual != expected:
        raise ValueError(f"Extracted source tree differs: {sorted(actual ^ expected)[:5]}")


def sha256(path: Path) -> str:
    hasher = hashlib.sha256()
    with path.open("rb") as handle:
        for chunk in iter(lambda: handle.read(1024 * 1024), b""):
            hasher.update(chunk)
    return hasher.hexdigest()


def write_manifest(output: Path, entries: list[dict], failures: list[dict]) -> None:
    generated_at = dt.datetime.now(dt.timezone.utc).isoformat()
    payload = {
        "schema_version": 1,
        "generated_at_utc": generated_at,
        "policy": "Project-level MIT license text required for pinned snapshot; nested dependencies and files must be audited separately",
        "downloaded": entries,
        "skipped_or_failed": failures,
    }
    (output / "source-manifest.json").write_text(json.dumps(payload, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
    lines = ["# Third-party MIT source notices", "", "Generated for research and source inspection. This is **not** a certificate that all files or transitive dependencies are MIT.", "", f"Generated (UTC): {generated_at}", ""]
    for item in entries:
        lines.extend([
            f"## {item['repo']}", "",
            f"- Upstream: {item['url']}",
            f"- Git commit: `{item['commit']}`",
            f"- MIT license evidence: `{item['license_file']}` (copy: `licenses/{item['license_copy']}`)",
            f"- SHA-256 snapshot: `{item['archive_sha256']}`",
            f"- Role: {item['mode']} — {item['use']}",
            "",
        ])
    lines.extend(["## Important", "", "Preserve copyright and permission notices if copying/redistributing MIT code. Review per-file licenses, vendored libraries, dependencies, assets, patents and optional Apache NOTICE requirements. Build/test untrusted source only in an isolated environment.", ""])
    (output / "ATTRIBUTIONS.md").write_text("\n".join(lines), encoding="utf-8")


def atomic_json(path: Path, data: dict) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.NamedTemporaryFile(mode="w", encoding="utf-8", prefix=".crust-", suffix=".json", dir=path.parent, delete=False) as handle:
        staged = Path(handle.name)
        try:
            json.dump(data, handle, ensure_ascii=False, indent=2)
            handle.write("\n")
        except BaseException:
            staged.unlink(missing_ok=True)
            raise
    staged.replace(path)


def read_lock(path: Path) -> list[dict]:
    raw = json.loads(path.read_text(encoding="utf-8"))
    if raw.get("schema_version") != LOCK_SCHEMA_VERSION or not isinstance(raw.get("sources"), list):
        raise ValueError("Invalid CRust 2.0 sources.lock.json")
    seen: set[str] = set()
    for row in raw["sources"]:
        if not isinstance(row, dict):
            raise ValueError("Invalid lock entry")
        if not isinstance(row.get("repo"), str):
            raise ValueError("Invalid repository in lock")
        repo = valid_repo(row["repo"])
        if repo.lower() in seen:
            raise ValueError(f"Duplicate repository in lock: {repo}")
        seen.add(repo.lower())
        if not isinstance(row.get("commit"), str) or not re.fullmatch(r"[0-9a-f]{40}", row["commit"]):
            raise ValueError(f"Invalid pinned commit for {repo}")
        for key in ("archive_sha256", "license_sha256"):
            if not isinstance(row.get(key), str) or not re.fullmatch(r"[0-9a-f]{64}", row[key]):
                raise ValueError(f"Invalid {key} for {repo}")
        label = repo.replace("/", "__")
        expected_archive = f"archives/{label}__{row['commit'][:12]}.zip"
        expected_license = f"licenses/{label}__{row['commit'][:12]}__MIT.txt"
        expected_source = f"sources/{label}__{row['commit'][:12]}"
        if row.get("archive") != expected_archive or row.get("license_copy_path") != expected_license or row.get("source_path") != expected_source:
            raise ValueError(f"Unexpected source path in lock: {repo}")
    return raw["sources"]


def verify_entry(output: Path, entry: dict, verify_extracted: bool = False) -> dict:
    archive = output / entry["archive"]
    if archive.is_symlink() or not archive.is_file():
        raise ValueError(f"Missing or unsafe cached archive: {entry['repo']}")
    if sha256(archive) != entry["archive_sha256"]:
        raise ValueError(f"SHA-256 mismatch: {entry['repo']}")
    root, license_file, license_bytes = inspect_archive(archive, entry.get("github_license_spdx"))
    if license_file != entry["license_file"]:
        raise ValueError(f"License path changed: {entry['repo']}")
    if hashlib.sha256(license_bytes).hexdigest() != entry["license_sha256"]:
        raise ValueError(f"License text mismatch: {entry['repo']}")
    stored_license = output / entry["license_copy_path"]
    if stored_license.is_symlink() or not stored_license.is_file() or stored_license.read_bytes() != license_bytes:
        raise ValueError(f"Stored license notice missing or modified: {entry['repo']}")
    if verify_extracted:
        verify_extracted_tree(archive, output / entry["source_path"], root)
    return {"repo": entry["repo"], "status": "verified", "commit": entry["commit"]}


def verify_lock(output: Path, lockfile: Path, verify_extracted: bool = False) -> int:
    rows = read_lock(lockfile)
    failures = []
    for entry in rows:
        try:
            verify_entry(output, entry, verify_extracted)
            print(f"VERIFIED {entry['repo']} @ {entry['commit'][:12]}")
        except (OSError, ValueError, zipfile.BadZipFile, RuntimeError) as err:
            failures.append({"repo": entry["repo"], "reason": str(err)})
            print(f"FAILED {entry['repo']}: {err}", file=sys.stderr)
    print(f"Verified {len(rows)-len(failures)}/{len(rows)} locked sources; no network requests")
    return 2 if failures else 0


def run(args: argparse.Namespace) -> int:
    output = args.output.resolve()
    lockfile = (args.lockfile or output / "sources.lock.json").resolve()
    if args.verify:
        return verify_lock(output, lockfile, args.verify_extracted)
    if args.frozen:
        # Frozen mode is offline and pinned: refuses missing / tampered artifacts.
        rows = read_lock(lockfile)
        if args.extract:
            for row in rows:
                archive = output / row["archive"]
                target = output / row["source_path"]
                if not target.exists():
                    # Confirm the archive and license before unpacking.
                    verify_entry(output, row)
                    with zipfile.ZipFile(archive) as zf:
                        root = validate_archive_layout(zf)
                    safe_extract(archive, target, root)
        return verify_lock(output, lockfile, args.verify_extracted)

    catalog = load_catalog(args.catalog)
    groups = args.group or ["core"]
    projects = choose_projects(catalog, groups, args.all, args.repo)
    if args.list or args.dry_run:
        print(f"Selected {len(projects)} MIT-CANDIDATE repositories (not yet verified):")
        for p in projects:
            print(f"  [{p['group']:<9}] {p['repo']:<34} {p['use']}")
        print("\nRun without --dry-run to verify the license and download exact Git commits.")
        return 0

    output.mkdir(parents=True, exist_ok=True)
    (output / "archives").mkdir(exist_ok=True)
    (output / "licenses").mkdir(exist_ok=True)
    if args.extract:
        (output / "sources").mkdir(exist_ok=True)
    token = os.environ.get("GITHUB_TOKEN", "").strip() or None
    entries: list[dict] = []
    failures: list[dict] = []
    for idx, item in enumerate(projects, 1):
        repo = item["repo"]
        label = repo.replace("/", "__")
        print(f"[{idx}/{len(projects)}] {repo}", flush=True)
        temporary = None
        try:
            sha, branch, spdx = github_commit(repo, token)
            archive_name = f"{label}__{sha[:12]}.zip"
            archive = output / "archives" / archive_name
            if not archive.is_file():
                with tempfile.NamedTemporaryFile(prefix="download-", suffix=".zip", dir=output / "archives", delete=False) as handle:
                    temporary = Path(handle.name)
                download_zip(f"https://codeload.github.com/{repo}/zip/{sha}", temporary, args.max_mb)
                root, license_file, license_bytes = inspect_archive(temporary, spdx)
                temporary.replace(archive)
                temporary = None
            else:
                if archive.is_symlink():
                    raise ValueError("Symlinked cached archives are not accepted")
                root, license_file, license_bytes = inspect_archive(archive, spdx)
            digest = sha256(archive)
            license_copy = f"{label}__{sha[:12]}__MIT.txt"
            license_rel = f"licenses/{license_copy}"
            (output / license_rel).write_bytes(license_bytes)
            source_rel = f"sources/{label}__{sha[:12]}"
            if args.extract:
                target = output / source_rel
                if not target.exists():
                    safe_extract(archive, target, root)
                elif args.verify_extracted:
                    verify_extracted_tree(archive, target, root)
            record = {
                "repo": repo,
                "url": f"https://github.com/{repo}",
                "commit": sha,
                "branch_at_download": branch,
                "github_license_spdx": spdx,
                "license_file": license_file,
                "license_copy": license_copy,
                "license_copy_path": license_rel,
                "license_sha256": hashlib.sha256(license_bytes).hexdigest(),
                "archive": f"archives/{archive_name}",
                "archive_sha256": digest,
                "archive_bytes": archive.stat().st_size,
                "source_path": source_rel,
                "group": item["group"],
                "mode": item["mode"],
                "use": item["use"],
            }
            entries.append(record)
            print(f"  OK: MIT evidence {license_file}; SHA {sha[:12]}; {archive.stat().st_size // 1024} KiB")
        except (OSError, ValueError, urllib.error.URLError, zipfile.BadZipFile, json.JSONDecodeError, RuntimeError) as err:
            failures.append({"repo": repo, "reason": str(err)})
            print(f"  SKIPPED: {err}", file=sys.stderr)
        finally:
            if temporary is not None:
                temporary.unlink(missing_ok=True)
    write_manifest(output, entries, failures)
    if not failures:
        atomic_json(lockfile, {
            "schema_version": LOCK_SCHEMA_VERSION,
            "purpose": "CRust reproducible source snapshots; root MIT evidence only, not a transitive license audit",
            "sources": entries,
        })
        print(f"Pinned lockfile: {lockfile}")
    else:
        print("Partial result: existing lockfile left unchanged", file=sys.stderr)
    print(f"\nAccepted {len(entries)} / {len(projects)} MIT candidates; {len(failures)} skipped/failed.")
    print(f"Manifest: {output / 'source-manifest.json'}")
    print(f"Notices: {output / 'ATTRIBUTIONS.md'}")
    return 0 if not failures else 2


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="CRust MIT-only source snapshot fetcher; read-only to Cargo projects")
    parser.add_argument("--catalog", type=Path, default=ROOT / "catalog.json", help="JSON shortlist")
    parser.add_argument("--group", action="append", choices=GROUPS, help="Group to download (repeatable); defaults to core")
    parser.add_argument("--all", action="store_true", help="All curated groups (not all GitHub repositories)")
    parser.add_argument("--repo", action="append", default=[], metavar="OWNER/REPO", help="Additional repository, subject to MIT verification")
    parser.add_argument("--output", type=Path, default=Path("CRust_Third_Party_Sources"), help="Research destination, separate from CRust source")
    parser.add_argument("--max-mb", type=int, default=60, help="Maximum compressed download size PER repository, default 60 MiB")
    parser.add_argument("--extract", action="store_true", help="Safely unpack snapshots into revision-specific directories")
    parser.add_argument("--lockfile", type=Path, help="Pinned lockfile (default: OUTPUT/sources.lock.json)")
    parser.add_argument("--frozen", action="store_true", help="Offline: use already-downloaded pinned snapshots; never resolve new commits")
    parser.add_argument("--verify", action="store_true", help="Offline: verify locked archives, MIT license text, and notices")
    parser.add_argument("--verify-extracted", action="store_true", help="Also byte-check all files in extracted trees (slower)")
    parser.add_argument("--list", action="store_true", help="List curated selection without network")
    parser.add_argument("--dry-run", action="store_true", help="List intended downloads without network")
    args = parser.parse_args(argv)
    if args.max_mb < 1 or args.max_mb > 2048:
        parser.error("--max-mb must be between 1 and 2048")
    if args.frozen and args.verify:
        parser.error("--frozen and --verify are mutually exclusive")
    if (args.frozen or args.verify) and (args.repo or args.group or args.all or args.list or args.dry_run):
        parser.error("--frozen/--verify are driven entirely by the lockfile; omit selection options")
    if args.verify_extracted and not (args.verify or args.frozen or args.extract):
        parser.error("--verify-extracted requires --extract, --frozen, or --verify")
    try:
        return run(args)
    except (ValueError, OSError, json.JSONDecodeError) as err:
        print(f"CRust MIT Fetcher: {err}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    sys.exit(main())
