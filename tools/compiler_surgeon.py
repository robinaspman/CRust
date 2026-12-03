#!/usr/bin/env python3
"""CRust compiler-surgeon research catalogue (stdlib only; no compiler changes).

Read-only commands: audit, list, issue, show.
The 'plan' command creates one user-requested NEW Markdown file; never overwrites.
"""
from __future__ import annotations

import argparse
import json
from pathlib import Path
import re
import sys

ROOT = Path(__file__).resolve().parents[1]
CATALOG = ROOT / "research" / "compiler_surgery_catalog.json"
PROBLEMS = ROOT / "docs" / "CRUST_RUST_PROBLEMS_MASTER.md"
PRIORITIES = ("P0", "P1", "P2", "P3")
STATUSES = {"partial", "gap", "research", "already-present"}
SURFACES = {"tool", "Cargo", "rustc", "linker", "language", "runtime", "CI"}


def load_catalog(path: Path = CATALOG) -> list[dict]:
    obj = json.loads(path.read_text(encoding="utf-8"))
    if obj.get("schema_version") != 1 or not isinstance(obj.get("entries"), list):
        raise ValueError("unsupported catalog schema")
    return obj["entries"]


def load_issues(path: Path = PROBLEMS) -> dict[int, str]:
    text = path.read_text(encoding="utf-8")
    matches = re.findall(r"^\|\s*(\d+)\s*\|\s*([^|]+)\s*\|", text, re.M)
    result = {int(issue): name.strip() for issue, name in matches}
    if len(matches) != 84 or len(result) != 84 or set(result) != set(range(1, 85)):
        raise ValueError("master problem register must have IDs 1–84 exactly once")
    return result


def validate(entries: list[dict], issues: dict[int, str]) -> dict:
    if not entries:
        raise ValueError("empty catalog")
    seen: set[str] = set()
    covered: set[int] = set()
    required = {"id", "origin", "idea", "rust_status", "priority", "surface",
                "issues", "intervention", "experiment", "guard", "upstream_docs",
                "engineering_difficulty", "benefit_status"}
    for i, entry in enumerate(entries):
        missing = required - set(entry)
        if missing:
            raise ValueError(f"entry {i} missing fields: {sorted(missing)}")
        name = entry["id"]
        if not isinstance(name, str) or re.fullmatch(r"[A-Z0-9]+(?:-[A-Z0-9]+)+", name) is None:
            raise ValueError(f"invalid candidate ID: {name!r}")
        if name in seen:
            raise ValueError(f"duplicate candidate ID: {name}")
        seen.add(name)
        if entry["priority"] not in PRIORITIES or entry["rust_status"] not in STATUSES:
            raise ValueError(f"invalid priority/status: {name}")
        if entry["surface"] not in SURFACES:
            raise ValueError(f"invalid surface: {name}")
        if not isinstance(entry["issues"], list) or not entry["issues"]:
            raise ValueError(f"missing problem mapping: {name}")
        for number in entry["issues"]:
            if type(number) is not int or number not in issues:
                raise ValueError(f"unknown Rust problem ID in {name}: {number!r}")
            if number in entry["issues"][:entry["issues"].index(number)]:
                raise ValueError(f"duplicate Rust problem ID in {name}: {number}")
            covered.add(number)
        for field in ["origin", "idea", "intervention", "experiment", "guard"]:
            if not isinstance(entry[field], str) or not entry[field].strip():
                raise ValueError(f"empty {field}: {name}")
        refs = entry["upstream_docs"]
        if not isinstance(refs, list) or not refs or any(not isinstance(url, str) or not url.startswith("https://") for url in refs):
            raise ValueError(f"missing or non-https references: {name}")
    return {"candidates": len(entries), "mapped_problems": len(covered),
            "total_problem_areas": len(issues), "gaps": sorted(set(issues) - covered),
            "priority_counts": {p: sum(e["priority"] == p for e in entries) for p in PRIORITIES}}


def sorted_entries(entries: list[dict]) -> list[dict]:
    return sorted(entries, key=lambda e: (PRIORITIES.index(e["priority"]), e["id"]))


def get_entry(entries: list[dict], candidate_id: str) -> dict:
    for entry in entries:
        if entry["id"] == candidate_id:
            return entry
    raise ValueError(f"unknown candidate: {candidate_id}")


def format_entry(entry: dict) -> str:
    return "\n".join([
        f"{entry['id']} — {entry['idea']}",
        f"Origin: {entry['origin']}",
        f"Rust status: {entry['rust_status']} | Priority: {entry['priority']} | Surface: {entry['surface']}",
        f"Rust problem IDs: {', '.join(map(str, entry['issues']))}",
        f"Operation: {entry['intervention']}",
        f"Test: {entry['experiment']}",
        f"Safety: {entry['guard']}",
        "Sources:",
        *[f"  - {url}" for url in entry["upstream_docs"]],
    ])


def format_plan(entry: dict, issues: dict[int, str]) -> str:
    refs = "\n".join(f"- {url}" for url in entry["upstream_docs"])
    problems = "\n".join(f"- #{n}: {issues[n]}" for n in entry["issues"])
    return (f"# CRust Compiler Surgery Experiment — {entry['id']}\n\n"
            f"**Concept:** {entry['idea']} ({entry['origin']})\n\n"
            f"**Rust status:** {entry['rust_status']} · **Priority:** {entry['priority']} · "
            f"**Layer:** {entry['surface']}\n\n"
            f"## Rust problems targeted\n\n{problems}\n\n"
            f"## Proposed intervention\n\n{entry['intervention']}\n\n"
            f"## Falsifiable experiment\n\n{entry['experiment']}\n\n"
            f"## Safety boundary\n\n{entry['guard']}\n\n"
            "## Required benchmark record\n\n"
            "- Exact rustc/Cargo revision and host/target platform\n"
            "- Dependency graph, enabled features, flags, environment and cache provenance\n"
            "- Cold build, warm build, private-body edit, public-interface edit, release, and test builds\n"
            "- Wall time, CPU usage, peak RAM, peak/retained disk, artifacts, binary size and cache hit rate\n"
            "- Results from unmodified rustc/Cargo and experimental path on the same machine\n"
            "- Regression and correctness checks, including successful fallback to ordinary Cargo\n\n"
            "**NO SKIP AUTHORIZATION:** This plan does not permit bypassing rustc, even if API hashes or artifacts match.\n\n"
            f"## Upstream references\n\n{refs}\n")


def build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(description="CRust cross-language compiler surgeon: research only")
    sub = parser.add_subparsers(dest="command", required=True)
    sub.add_parser("audit", help="validate all research data and the 84-problem register")
    listing = sub.add_parser("list", help="list candidate engineering transplants")
    listing.add_argument("--priority", choices=PRIORITIES)
    listing.add_argument("--status", choices=sorted(STATUSES))
    listing.add_argument("--origin", help="case-insensitive substring, e.g. C++, Roslyn, Go")
    listing.add_argument("--surface", choices=sorted(SURFACES))
    listing.add_argument("--limit", type=int, default=0, help="maximum entries, 0 means all")
    byissue = sub.add_parser("issue", help="find research concepts relevant to a Rust problem ID")
    byissue.add_argument("number", type=int)
    show = sub.add_parser("show", help="explain one research idea with references")
    show.add_argument("candidate_id")
    plan = sub.add_parser("plan", help="write one new, safe Markdown research plan")
    plan.add_argument("candidate_id")
    plan.add_argument("--output", type=Path, required=True)
    return parser


def main(argv: list[str] | None = None) -> int:
    args = build_parser().parse_args(argv)
    try:
        entries = load_catalog()
        issues = load_issues()
        stats = validate(entries, issues)
        if args.command == "audit":
            print(f"PASS: {stats['candidates']} proposed surgeries; {stats['mapped_problems']}/"
                  f"{stats['total_problem_areas']} Rust problem areas mapped; "
                  f"{stats['total_problem_areas'] - stats['mapped_problems']} intentionally unmapped")
            print("Priority counts: " + ", ".join(f"{p}={n}" for p, n in stats["priority_counts"].items()))
            print("Research catalogue only; no compiler optimizations or safe-reuse guarantees.")
        elif args.command == "list":
            if args.limit < 0:
                raise ValueError("--limit cannot be negative")
            filtered = [e for e in sorted_entries(entries)
                        if (not args.priority or e["priority"] == args.priority)
                        and (not args.status or e["rust_status"] == args.status)
                        and (not args.origin or args.origin.casefold() in e["origin"].casefold())
                        and (not args.surface or e["surface"] == args.surface)]
            if args.limit:
                filtered = filtered[:args.limit]
            for e in filtered:
                print(f"{e['priority']} {e['id']:<31} {e['origin']:<31} "
                      f"[{e['rust_status']}] issues {','.join(map(str,e['issues']))}")
            print(f"{len(filtered)} candidate(s) listed.")
        elif args.command == "issue":
            if args.number not in issues:
                raise ValueError("Rust problem ID must be between 1 and 84")
            print(f"Rust issue #{args.number}: {issues[args.number]}")
            related = [e for e in sorted_entries(entries) if args.number in e["issues"]]
            if not related:
                print("No cross-language transplant mapped. This does not mean the problem is solved.")
            for e in related:
                print(f"  {e['priority']} {e['id']} — {e['idea']} ({e['rust_status']})")
        elif args.command == "show":
            print(format_entry(get_entry(entries, args.candidate_id)))
        elif args.command == "plan":
            entry = get_entry(entries, args.candidate_id)
            if not args.output.parent.is_dir():
                raise ValueError("output directory does not exist; create it yourself")
            # Atomic exclusive creation; no silent overwrites, even when path is a symlink.
            with args.output.open("x", encoding="utf-8") as fp:
                fp.write(format_plan(entry, issues))
            print(f"Created new research plan: {args.output}")
        else:
            raise ValueError("unrecognized command")
    except (OSError, ValueError, json.JSONDecodeError) as err:
        print(f"ERROR: {err}", file=sys.stderr)
        return 2
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
