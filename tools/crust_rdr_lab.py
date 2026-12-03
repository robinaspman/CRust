#!/usr/bin/env python3
"""CRust 19.0 — generated, isolated Relink Don't Rebuild edge-case lab.

This lab *observes* Cargo's real incremental build behaviour; it does not
alter compiler flags, caches, artifacts, rustc internals or rebuild decisions.
Source is generated from bundled, fixed fixtures. No third-party code or
network dependencies are downloaded. The output path must not already exist.

The test cases are diagnostic, NOT correctness proofs or promises that an
unchanged rustdoc signature implies that downstream code is reusable.
"""
from __future__ import annotations

import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import sys
import time
from typing import Any, Callable

VERSION = "19.0"
SCHEMA = "crust.rdr.edge_case.v1"
VALID_CRATES = frozenset({"crust_case_core", "crust_case_adapter", "crust_case_app"})
BASE_CORE = '''//! CRust 19 minimal generated RDR fixture.

/// Stable user-facing documentation.
pub const OFFSET: i32 = 7;

pub trait Transform {
    fn apply(self) -> i32;
}
impl Transform for i32 {
    fn apply(self) -> i32 { self.wrapping_add(1) }
}

pub fn calculate(n: i32) -> i32 {
    private_transform(n).wrapping_add(OFFSET)
}

fn private_transform(n: i32) -> i32 {
    n.wrapping_mul(2)
}

#[inline]
pub fn inlinable(n: i32) -> i32 {
    n.wrapping_add(1)
}

#[cfg(feature = "optin")]
pub fn optin(n: i32) -> i32 { n.wrapping_mul(3) }
'''
ADAPTER = '''use crust_case_core::{calculate, inlinable, Transform, OFFSET};

pub fn run(n: i32) -> i32 {
    calculate(n).wrapping_add(inlinable(n)).wrapping_add(n.apply()).wrapping_add(OFFSET)
}
'''
APP = '''fn main() {
    let _ = crust_case_adapter::run(4);
}
'''
# Each edit changes only one generated file: core/src/lib.rs.
# Intentionally include cases where a naive signature comparison would be wrong.
CASES: dict[str, dict[str, str]] = {
    "private_equivalent": {
        "description": "Equivalent private arithmetic rewrite (wrapping semantics preserved)",
        "old": "n.wrapping_mul(2)", "new": "n.wrapping_add(n)",
        "risk": "Public source spans may still change; actual rebuilds are compiler decisions.",
    },
    "private_behavior": {
        "description": "Private implementation changes observable function behaviour",
        "old": "n.wrapping_mul(2)", "new": "n.wrapping_mul(3)",
        "risk": "An unchanged public signature does not establish equivalent runtime behaviour.",
    },
    "public_body": {
        "description": "Restructure body of a public non-inline wrapper",
        "old": "    private_transform(n).wrapping_add(OFFSET)",
        "new": "    let value = private_transform(n);\n    value.wrapping_add(OFFSET)",
        "risk": "Public source spans and debug information may affect compiler metadata.",
    },
    "inline_body": {
        "description": "Change a public inline function's implementation",
        "old": "    n.wrapping_add(1)\n}\n\n#[cfg(feature = \"optin\")]",
        "new": "    n.wrapping_add(2)\n}\n\n#[cfg(feature = \"optin\")]",
        "risk": "Inlining and downstream code generation can depend on function bodies.",
    },
    "public_constant": {
        "description": "Change a public constant's compile-time value",
        "old": "pub const OFFSET: i32 = 7;", "new": "pub const OFFSET: i32 = 8;",
        "risk": "Constants may be embedded in downstream compiled code.",
    },
    "trait_impl": {
        "description": "Add a public trait implementation for an additional type",
        "old": "impl Transform for i32 {",
        "new": "impl Transform for u32 {\n    fn apply(self) -> i32 { (self as i32).wrapping_add(1) }\n}\nimpl Transform for i32 {",
        "risk": "Trait selection/coherence and metadata can require downstream invalidation.",
    },
    "doc_comment": {
        "description": "Change documentation but no Rust item signature",
        "old": "/// Stable user-facing documentation.",
        "new": "/// Updated documentation for a constant.",
        "risk": "Span and diagnostics sensitivity may still trigger recompilation.",
    },
    "disabled_cfg_body": {
        "description": "Edit code behind a disabled feature flag",
        "old": "n.wrapping_mul(3) }",
        "new": "n.wrapping_mul(4) }",
        "risk": "Source freshness and feature/cfg evaluation can influence rebuilds.",
    },
}

def sha256(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def replace_exact(text: str, old: str, new: str) -> str:
    if text.count(old) != 1:
        raise ValueError("fixture edit anchor is not unique")
    return text.replace(old, new, 1)


def generate(root: Path, case_name: str) -> tuple[Path, Path, str, str]:
    """Generate private fixture. Caller must have created a fresh report root."""
    if case_name not in CASES:
        raise ValueError("unknown test case")
    workspace = root / "workspace"
    core = workspace / "core" / "src" / "lib.rs"
    (workspace / "adapter" / "src").mkdir(parents=True)
    (workspace / "app" / "src").mkdir(parents=True)
    core.parent.mkdir(parents=True)
    (workspace / "Cargo.toml").write_text('''[workspace]
resolver = "2"
members = ["core", "adapter", "app"]
''', encoding="utf-8")
    # Cargo.lock is pinned; there are no registry or Git dependencies.
    lock = '''# This file is automatically @generated by Cargo.\nversion = 3\n\n'''
    for name in sorted(VALID_CRATES):
        lock += f'[[package]]\nname = "{name}"\nversion = "0.1.0"\n'
        if name == "crust_case_adapter":
            lock += 'dependencies = ["crust_case_core"]\n'
        if name == "crust_case_app":
            lock += 'dependencies = ["crust_case_adapter"]\n'
        lock += "\n"
    (workspace / "Cargo.lock").write_text(lock, encoding="utf-8")
    (workspace / "core" / "Cargo.toml").write_text('''[package]
name = "crust_case_core"
version = "0.1.0"
edition = "2021"
[features]
optin = []
''', encoding="utf-8")
    (workspace / "adapter" / "Cargo.toml").write_text('''[package]
name = "crust_case_adapter"
version = "0.1.0"
edition = "2021"
[dependencies]
crust_case_core = { path = "../core" }
''', encoding="utf-8")
    (workspace / "app" / "Cargo.toml").write_text('''[package]
name = "crust_case_app"
version = "0.1.0"
edition = "2021"
[dependencies]
crust_case_adapter = { path = "../adapter" }
''', encoding="utf-8")
    core.write_text(BASE_CORE, encoding="utf-8")
    (workspace / "adapter" / "src" / "lib.rs").write_text(ADAPTER, encoding="utf-8")
    (workspace / "app" / "src" / "main.rs").write_text(APP, encoding="utf-8")
    new_source = replace_exact(BASE_CORE, CASES[case_name]["old"], CASES[case_name]["new"])
    return workspace, core, sha256(BASE_CORE.encode()), sha256(new_source.encode())


def summarize_cargo_stdout(stdout: str) -> dict[str, Any]:
    """Only preserve aggregate events for CRust-owned known fixture crate names."""
    result = {"built": {name: 0 for name in sorted(VALID_CRATES)},
              "fresh": {name: 0 for name in sorted(VALID_CRATES)},
              "compiler_messages": 0, "build_script_events": 0, "malformed_lines": 0,
              "unknown_compilation_artifacts": 0}
    for line in stdout.splitlines():
        if not line.strip():
            continue
        try:
            event = json.loads(line)
            if not isinstance(event, dict):
                raise ValueError('not an event object')
            reason = event.get("reason")
            if reason == "compiler-artifact":
                target = event.get("target")
                name = target.get("name") if isinstance(target, dict) else None
                if name in VALID_CRATES:
                    bucket = "fresh" if event.get("fresh") is True else "built"
                    result[bucket][name] += 1
                else:
                    result["unknown_compilation_artifacts"] += 1
            elif reason == "compiler-message":
                result["compiler_messages"] += 1
            elif reason == "build-script-executed":
                result["build_script_events"] += 1
        except (json.JSONDecodeError, ValueError):
            result["malformed_lines"] += 1
    return result


def allocated_bytes(path: Path) -> int:
    # Retained bytes after phase, not peak consumption; never follow symlinks.
    total = 0
    if not path.exists():
        return total
    for p in path.rglob('*'):
        if p.is_file() and not p.is_symlink():
            total += p.stat().st_size
    return total


def artifact_evidence(target: Path) -> dict[str, Any]:
    """Digest compiler-produced metadata, not signatures or public API hashes."""
    suffixes = ('.rmeta', '.rlib', '.o')
    rows = []
    for p in sorted(target.rglob('*')) if target.exists() else ():
        if p.is_symlink() or not p.is_file() or not p.name.endswith(suffixes):
            continue
        # Stream large compiler artifacts rather than buffering gigabytes in RAM.
        digest = hashlib.sha256()
        size = 0
        with p.open('rb') as handle:
            for block in iter(lambda: handle.read(1024 * 1024), b''):
                digest.update(block)
                size += len(block)
        # Avoid returning local paths and filenames. Hash private relative paths.
        rel_id = sha256(p.relative_to(target).as_posix().encode())
        rows.append({"path_id": rel_id, "bytes": size, "sha256": digest.hexdigest(),
                     "kind": p.suffix})
    return {"file_count": len(rows), "files": rows}


def diff_artifacts(before: dict[str, Any], after: dict[str, Any]) -> dict[str, int]:
    x = {item['path_id']:item['sha256'] for item in before['files']}
    y = {item['path_id']:item['sha256'] for item in after['files']}
    return {"same_file_id_same_bytes": sum(x[k] == y[k] for k in x.keys() & y.keys()),
            "same_file_id_changed_bytes": sum(x[k] != y[k] for k in x.keys() & y.keys()),
            "new_files": len(y.keys() - x.keys()), "removed_files": len(x.keys() - y.keys())}


def toolchain_digest(command: list[str], runner: Callable = subprocess.run) -> dict[str, Any]:
    try:
        p = runner(command, capture_output=True, text=True, timeout=15, check=False)
        if p.returncode != 0:
            return {"available": False, "version_sha256": None}
        return {"available": True, "version_sha256": sha256(p.stdout.encode())}
    except (OSError, subprocess.TimeoutExpired):
        return {"available": False, "version_sha256": None}


def cargo_phase(workspace: Path, target: Path, operation: str, timeout: int,
                runner: Callable = subprocess.run, clock: Callable = time.perf_counter) -> dict[str, Any]:
    if operation not in ('check', 'build'):
        raise ValueError('invalid Cargo operation')
    command = ['cargo', operation, '--manifest-path', str(workspace/'Cargo.toml'),
               '--locked', '--offline', '--message-format=json']
    env = __import__('os').environ.copy()
    env['CARGO_TARGET_DIR'] = str(target)
    # Avoid inheriting potentially unsafe user hooks that can alter what is measured.
    for key in ('RUSTC_WRAPPER', 'RUSTC_WORKSPACE_WRAPPER', 'RUSTFLAGS',
                'CARGO_ENCODED_RUSTFLAGS', 'RUSTDOCFLAGS'):
        env.pop(key, None)
    start = clock()
    try:
        p = runner(command, cwd=workspace, env=env, capture_output=True,
                   text=True, timeout=timeout, check=False)
        status = 'success' if p.returncode == 0 else 'compiler_failed'
        stdout = p.stdout or ''
    except subprocess.TimeoutExpired:
        status, stdout = 'timeout', ''
    except OSError:
        status, stdout = 'tool_unavailable', ''
    duration = max(0.0, clock() - start)
    return {"status": status, "elapsed_wall_ms": round(duration*1000, 3),
            "cargo_events": summarize_cargo_stdout(stdout), "retained_target_bytes": allocated_bytes(target)}


def run_case(case: str, output: Path, operation: str='check', timeout: int=180,
             runner: Callable = subprocess.run, clock: Callable = time.perf_counter) -> dict[str, Any]:
    if case not in CASES:
        raise ValueError('unknown test case')
    if operation not in ('check', 'build') or not (5 <= timeout <= 3600):
        raise ValueError('invalid operation or timeout')
    # Fail before touching anything on an existing path, including a symlink.
    output.mkdir(parents=True, exist_ok=False)
    workspace, core, old_digest, future_digest = generate(output, case)
    target = output / 'target'
    compiler = toolchain_digest(['rustc','--version','--verbose'], runner=runner)
    cargo = toolchain_digest(['cargo','--version'], runner=runner)
    phases: dict[str, Any] = {}
    artifacts: dict[str, Any] = {}
    for stage in ('cold', 'warm', 'after_edit'):
        if stage == 'after_edit':
            spec = CASES[case]
            core.write_text(replace_exact(core.read_text(encoding='utf-8'), spec['old'], spec['new']), encoding='utf-8')
        phases[stage] = cargo_phase(workspace, target, operation, timeout, runner=runner, clock=clock)
        artifacts[stage] = artifact_evidence(target)
        if phases[stage]['status'] != 'success':
            break
    result: dict[str, Any] = {
        "schema": SCHEMA, "version": VERSION, "case": case,
        "description": CASES[case]['description'], "risk": CASES[case]['risk'],
        "operation": operation,
        "compiler": compiler, "cargo": cargo,
        "source_before_sha256": old_digest, "source_after_expected_sha256": future_digest,
        "source_after_observed_sha256": sha256(core.read_bytes()),
        "phases": phases,
        "artifacts": {k: {"file_count": v['file_count']} for k,v in artifacts.items()},
        "artifact_delta_warm_to_after": diff_artifacts(artifacts['warm'], artifacts['after_edit'])
          if 'warm' in artifacts and 'after_edit' in artifacts else None,
        "measurement_complete": len(phases) == 3 and all(p['status'] == 'success' for p in phases.values()),
        "compiler_public_api_hash_observed": False,
        "public_interface_equivalence_proven": False,
        "downstream_rebuild_unnecessary_proven": False,
        "recompilation_reuse_authorized": False,
        "limitations": [
          "Cargo's compilation decisions are observed, never overridden.",
          "Changed or matching compiler artifact bytes are not public API hash evidence.",
          "File statistics measure retained disk usage, not peak disk or RAM.",
          "Build times are wall-clock observations, not controlled causal performance estimates.",
          "All source files are generated locally; compilation may still execute local toolchain code.",
          "No evidence of binary compatibility, safe artifact reuse or compilation acceleration is produced.",
        ],
    }
    (output/'evidence.json').write_text(json.dumps(result, indent=2, sort_keys=True)+'\n', encoding='utf-8')
    (output/'report.md').write_text(render_markdown(result), encoding='utf-8')
    return result



def run_suite(output: Path, cases: list[str] | None = None, operation: str = 'check',
              timeout: int = 180, runner: Callable = subprocess.run,
              clock: Callable = time.perf_counter) -> dict[str, Any]:
    """Run independent case-specific caches and produce one conservative report."""
    names = cases if cases is not None else list(CASES)
    if not names or len(set(names)) != len(names) or any(x not in CASES for x in names):
        raise ValueError('invalid case selection')
    if operation not in ('check','build') or not (5 <= timeout <= 3600):
        raise ValueError('invalid operation or timeout')
    output.mkdir(parents=True, exist_ok=False)
    results = [run_case(name, output/name, operation, timeout, runner=runner, clock=clock)
               for name in names]
    complete = all(x['measurement_complete'] for x in results)
    report = {
        'schema': 'crust.rdr.suite.v1', 'version': VERSION,
        'operation': operation, 'cases_run': len(results),
        'cases_complete': sum(x['measurement_complete'] for x in results),
        'complete': complete,
        'results': [{
            'case': x['case'], 'measurement_complete': x['measurement_complete'],
            'cold_ms': x['phases'].get('cold',{}).get('elapsed_wall_ms'),
            'warm_ms': x['phases'].get('warm',{}).get('elapsed_wall_ms'),
            'post_edit_ms': x['phases'].get('after_edit',{}).get('elapsed_wall_ms'),
            'post_edit_built_artifacts': sum(x['phases'].get('after_edit',{}).get('cargo_events',{}).get('built',{}).values()),
        } for x in results],
        'public_api_hashes_observed': False,
        'safe_reuse_proven': False,
        'recompilation_reuse_authorized': False,
    }
    (output/'suite.json').write_text(json.dumps(report,indent=2,sort_keys=True)+'\n',encoding='utf-8')
    table = ["# CRust 19.0 — Relink Don't Rebuild case matrix", "",
             "Experimental observations, NOT a recompilation optimization or a formal proof.", "",
             "| Case | Complete? | Cold (ms) | Warm (ms) | After edit (ms) | Rebuilt artifacts |",
             "|---|---|---:|---:|---:|---:|"]
    for r in report['results']:
        table.append(f"| {r['case']} | {r['measurement_complete']} | {r['cold_ms']} | {r['warm_ms']} | "
                     f"{r['post_edit_ms']} | {r['post_edit_built_artifacts']} |")
    table += ["", "**Public API hashes have NOT been observed. CRust has not proven that any build could be safely skipped.**", "",
              "For individual cases see `<case>/report.md` and `<case>/evidence.json`.", ""]
    (output/'report.md').write_text('\n'.join(table),encoding='utf-8')
    return report


def render_markdown(record: dict[str, Any]) -> str:
    lines = [f"# CRust 19.0 — RDR Edge Case: {record['case']}", "",
             record['description'], "", "**Research only. No compiler reuse authorized.**", "",
             "| Stage | Status | Wall time (ms) | Retained target bytes | Built artifacts | Fresh artifacts |",
             "|---|---|---:|---:|---:|---:|"]
    for stage, doc in record['phases'].items():
        events = doc['cargo_events']
        lines.append(f"| {stage} | {doc['status']} | {doc['elapsed_wall_ms']} | {doc['retained_target_bytes']} | "
                     f"{sum(events['built'].values())} | {sum(events['fresh'].values())} |")
    lines.extend(["", "## Why this test matters", "", record['risk'], "",
                  "## Evidence status", "",
                  f"- Three-stage measurement complete: **{record['measurement_complete']}**",
                  "- rustc public API hash: **not observed**",
                  "- Downstream rebuild necessity: **not proven**",
                  "- Permission to bypass Cargo: **never**", "",
                  "## Limits", ""])
    lines += [f"- {point}" for point in record['limitations']]
    return '\n'.join(lines)+'\n'


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description='CRust 19.0 — isolated Rust rebuild edge-case experiments')
    commands = parser.add_subparsers(dest='command', required=True)
    commands.add_parser('list', help='Show the deterministic RDR test cases')
    run = commands.add_parser('run', help='Run one generated Cargo experiment in a new directory')
    run.add_argument('--case', required=True, choices=sorted(CASES))
    run.add_argument('--output', type=Path, required=True)
    run.add_argument('--operation', choices=('check','build'), default='check')
    run.add_argument('--timeout', type=int, default=180)
    run.add_argument('--json', action='store_true')
    suite = commands.add_parser('suite', help='Run all eight experiments with independent Cargo caches')
    suite.add_argument('--output', type=Path, required=True)
    suite.add_argument('--operation', choices=('check','build'), default='check')
    suite.add_argument('--timeout', type=int, default=180)
    suite.add_argument('--json', action='store_true')
    args = parser.parse_args(argv)
    if args.command == 'list':
        for name, spec in CASES.items():
            print(f'{name:22} {spec["description"]}')
        return 0
    try:
        doc = (run_case(args.case, args.output, args.operation, args.timeout)
               if args.command == 'run' else run_suite(args.output, operation=args.operation, timeout=args.timeout))
    except (OSError, ValueError) as exc:
        # Never print absolute paths or underlying compiler logs.
        print(f'CRust RDR lab: refused or failed ({type(exc).__name__})', file=sys.stderr)
        return 2
    if args.json:
        print(json.dumps(doc, indent=2, sort_keys=True))
    else:
        if args.command == 'run':
            print(f"CRust RDR: {args.case}: complete={doc['measurement_complete']} — no safe reuse authorized")
        else:
            print(f"CRust RDR suite: {doc['cases_complete']}/{doc['cases_run']} complete — no safe reuse authorized")
    return 0 if (doc['measurement_complete'] if args.command == 'run' else doc['complete']) else 2


if __name__ == '__main__':
    raise SystemExit(main())
