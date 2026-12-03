#!/usr/bin/env python3
"""CRust 18: fail-closed RDR capability probe and compiler-trace comparison.

This is strictly OBSERVATIONAL. It never sets RUSTFLAGS, reads source code,
modifies artifacts, invokes Cargo, or authorizes reuse of compiled crates.

`probe` executes only the explicitly selected compiler's --version --verbose
and -Z help commands. An advertised flag is NOT proof that the upstream
experimental Relink-Don't-Rebuild implementation is correct or integrated.

`compare` consumes v17 RUSTC_WRAPPER evidence from two separate builds.
Individual crate identifiers are hashed crate *names*, not unique Cargo units.
Results must not be used to skip compilation or to derive build wall time.
"""
from __future__ import annotations

import argparse
from collections import defaultdict
import hashlib
import json
from pathlib import Path
import re
import subprocess
import sys

import crust_rustc_trace as trace

SCHEMA_VERSION = 1
MAX_OUTPUT_BYTES = 64_000


def compiler_probe(rustc: str, *, runner=subprocess.run) -> dict:
    def call(*args: str) -> subprocess.CompletedProcess:
        return runner([rustc, *args], capture_output=True, text=True,
                      timeout=10, check=False)

    try:
        ver = call("--version", "--verbose")
        help_result = call("-Z", "help")
    except (OSError, subprocess.TimeoutExpired) as exc:
        return {
            "schema_version": SCHEMA_VERSION,
            "status": "UNAVAILABLE",
            "error_type": type(exc).__name__,
            "public_api_hash_advertised": False,
            "recompilation_reuse_authorized": False,
        }

    ver_text = (ver.stdout or "")[:MAX_OUTPUT_BYTES]
    help_text = (help_result.stdout or "")[:MAX_OUTPUT_BYTES]
    # The -Z option is experimental. It may not exist on regular nightly;
    # upstream's draft branch is still under active development.
    advertised = (ver.returncode == 0 and help_result.returncode == 0
                  and re.search(r"(?<![A-Za-z0-9-])public-api-hash(?![A-Za-z0-9-])", help_text) is not None)
    return {
        "schema_version": SCHEMA_VERSION,
        "status": "EXPERIMENTAL_FLAG_ADVERTISED" if advertised else "NOT_ADVERTISED",
        "compiler_version_sha256": hashlib.sha256(ver_text.encode()).hexdigest() if ver.returncode == 0 else None,
        "compiler_version_valid": ver.returncode == 0,
        "z_help_exit_success": help_result.returncode == 0,
        "public_api_hash_advertised": advertised,
        "note": "Flag discovery only. No Cargo integration, correctness, or speedup implied.",
        "recompilation_reuse_authorized": False,
    }


def trace_integrity_digest(directory: Path) -> str:
    """Cryptographically bind the report to the exact validated event files."""
    h = hashlib.sha256()
    for p in sorted(directory.iterdir()):
        if p.suffix != '.json':  # read_events() already rejects unexpected files
            raise ValueError('unexpected trace directory member')
        blob = p.read_bytes()
        h.update(p.name.encode('utf-8'))
        h.update(b'\x00')
        h.update(str(len(blob)).encode('ascii'))
        h.update(b'\x00')
        h.update(blob)
    return h.hexdigest()


def compare(before: Path, after: Path) -> dict:
    # v17 validates schema, partial traces and malformed events.
    left = trace.read_events(before)
    right = trace.read_events(after)
    if any(not e["success"] for e in left + right):
        raise ValueError("trace contains failed rustc invocations; cannot compare successful builds")

    def aggregate(events: list[dict]) -> dict[tuple[str, str], dict]:
        out: dict[tuple[str, str], dict] = defaultdict(lambda: {"calls": 0, "sum_ms": 0.0})
        for e in events:
            if e["is_probe"]:
                continue
            # These are NOT unique compilation unit identities: two packages
            # may share crate names, features, versions or target settings.
            k = (e.get("crate_id") or "unknown", e.get("crate_type") or "unknown")
            out[k]["calls"] += 1
            out[k]["sum_ms"] += e["elapsed_ms"]
        return out

    a, b = aggregate(left), aggregate(right)
    entries = []
    for key in sorted(a.keys() | b.keys()):
        x, y = a.get(key, {"calls": 0, "sum_ms": 0}), b.get(key, {"calls": 0, "sum_ms": 0})
        entries.append({
            "crate_name_id": key[0], "crate_type": key[1],
            "before_calls": x["calls"], "after_calls": y["calls"],
            "before_summed_ms": round(x["sum_ms"], 3),
            "after_summed_ms": round(y["sum_ms"], 3),
            "call_delta": y["calls"] - x["calls"],
        })
    candidates = sorted((e for e in entries if e['after_calls']),
                        key=lambda e: (-e['after_summed_ms'], e['crate_name_id'], e['crate_type']))
    before_n = sum(v["calls"] for v in a.values())
    after_n = sum(v["calls"] for v in b.values())
    return {
        "schema_version": SCHEMA_VERSION,
        "comparison_kind": "compiler_invocations_only",
        "before_trace_sha256": trace_integrity_digest(before),
        "after_trace_sha256": trace_integrity_digest(after),
        "before_compiler_calls": before_n,
        "after_compiler_calls": after_n,
        "before_compiler_probes": sum(x['is_probe'] for x in left),
        "after_compiler_probes": sum(x['is_probe'] for x in right),
        "before_summed_compiler_ms": round(sum(e['elapsed_ms'] for e in left if not e['is_probe']), 3),
        "after_summed_compiler_ms": round(sum(e['elapsed_ms'] for e in right if not e['is_probe']), 3),
        "after_compilation_hotspots": candidates[:20],
        "tracked_crate_name_groups": len(entries),
        "unique_compilation_units_known": False,
        "compiler_version_or_target_compared": False,
        "public_api_hashes_observed": False,
        "downstream_rebuild_necessity_proven": False,
        "recompilation_reuse_authorized": False,
        "methodology_notes": [
            "Compiler times are summed across parallel processes, NOT actual build wall time.",
            "Compiler IDs are hashed crate names, NOT unique Cargo units or dependency identities.",
            "Compiler version, flags, target, workload and build mode are not encoded in v17 events.",
            "A recorded rebuild is not proof that the rebuild could safely be skipped.",
            "Trace SHA-256 binds exact evidence bytes; it does not authenticate their origin.",
        ],
    }


def markdown(doc: dict) -> str:
    lines = ["# CRust 18.0 — Relink Don't Rebuild trace comparison", "",
             "**Observation only.** No recompilation was avoided or authorized.", "",
             "| Measure | Before | After |", "|---|---:|---:|",
             f"| Compiler calls | {doc['before_compiler_calls']} | {doc['after_compiler_calls']} |",
             f"| Summed rustc CPU-process elapsed (ms) | {doc['before_summed_compiler_ms']} | {doc['after_summed_compiler_ms']} |",
             "", "## After-build hotspots (hashed names; not unique crates)", "",
             "| Crate name ID | Type | Calls | Summed rustc ms |",
             "|---|---|---:|---:|"]
    for e in doc['after_compilation_hotspots']:
        lines.append(f"| `{e['crate_name_id']}` | `{e['crate_type']}` | {e['after_calls']} | {e['after_summed_ms']} |")
    lines.extend(["", "## Important limitations", ""])
    lines += [f"- {note}" for note in doc['methodology_notes']]
    lines += ["", "**Public-API-hash compatibility is unknown. This report must NEVER be used to bypass rustc.**", ""]
    return "\n".join(lines)


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="CRust 18 conservative RDR readiness and compiler trace analysis")
    subs = parser.add_subparsers(dest='command', required=True)
    p = subs.add_parser('probe', help='Check whether rustc advertises the experimental upstream RDR flag')
    p.add_argument('--rustc', default='rustc')
    p.add_argument('--json', action='store_true')
    c = subs.add_parser('compare', help='Compare two existing read-only CRust 17 rustc trace directories')
    c.add_argument('--before', required=True, type=Path)
    c.add_argument('--after', required=True, type=Path)
    c.add_argument('--output', type=Path, help='Create new report directory; never overwrite')
    c.add_argument('--json', action='store_true')
    args = parser.parse_args(argv)
    try:
        if args.command == 'probe':
            doc = compiler_probe(args.rustc)
            if args.json:
                print(json.dumps(doc, sort_keys=True, indent=2))
            else:
                print(f"RDR capability: {doc['status']} (reuse never authorized)")
            return 0 if doc['status'] != 'UNAVAILABLE' else 2
        doc = compare(args.before, args.after)
        if args.output is not None:
            # mkdir fails if the directory already exists (including symlinks).
            args.output.mkdir(parents=True, exist_ok=False)
            (args.output / 'comparison.json').write_text(json.dumps(doc, sort_keys=True, indent=2) + '\n', encoding='utf-8')
            (args.output / 'report.md').write_text(markdown(doc), encoding='utf-8')
        if args.json:
            print(json.dumps(doc, sort_keys=True, indent=2))
        else:
            print(f"Compiler calls: {doc['before_compiler_calls']} -> {doc['after_compiler_calls']}. "
                  "No safe reuse has been demonstrated.")
        return 0
    except (OSError, ValueError, json.JSONDecodeError) as exc:
        # Do not expose private paths, source text, or raw compiler flags.
        print(f"CRust RDR: invalid input or unavailable capability ({type(exc).__name__})", file=sys.stderr)
        return 2


if __name__ == '__main__':
    raise SystemExit(main())
