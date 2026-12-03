#!/usr/bin/env python3
"""CRust 16.0: end-to-end *experimental* Cargo surgery evidence pipeline.

Runs an A/B Cargo benchmark and source-bound Cargo tests in separate target
folders, then evaluates the Ada-inspired policy. Never edits the projects,
never copies build outputs into Cargo caches, and never skips compilation.

The integrity manifest is NOT digitally signed and does NOT prove that source
code is safe, or that two implementations have equivalent semantics.
"""
from __future__ import annotations

import argparse
import hashlib
import json
from pathlib import Path
import shutil
import sys
from typing import Any

import crust_ada_gate as gate
import crust_surgery_bench as bench

SCHEMA = 1
RELEASE = "16.0"
INDEX = "evidence-chain.json"


def require(condition: bool, message: str) -> None:
    if not condition:
        raise ValueError(message)


def digest(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as f:
        while block := f.read(1024 * 1024):
            h.update(block)
    return h.hexdigest()


def read_json(path: Path) -> dict:
    doc = json.loads(path.read_text(encoding="utf-8"))
    require(isinstance(doc, dict), f"{path.name} must be a JSON object")
    return doc


def write_json(path: Path, obj: Any) -> None:
    path.write_text(json.dumps(obj, indent=2, sort_keys=True, ensure_ascii=False) + "\n", encoding="utf-8")


def preflight(baseline: Path, candidate: Path, output: Path, policy: Path,
              repeats: int, jobs: int | None, build_timeout: int,
              test_timeout: int, max_source_gib: float) -> dict:
    a, b = baseline.resolve(strict=True), candidate.resolve(strict=True)
    dest = output.resolve()
    require(a.is_dir() and b.is_dir(), "both inputs must be directories")
    require(a != b and not bench.within(a, b) and not bench.within(b, a),
            "baseline and candidate must be distinct, non-overlapping source trees")
    require(not dest.exists() and dest.parent.is_dir(), "output must be a NEW directory with an existing parent")
    for src in (a, b):
        require(not bench.within(dest, src) and not bench.within(src, dest),
                "output cannot be inside (or contain) either source directory")
    require(1 <= repeats <= 20, "repeats must be between 1 and 20")
    require(jobs is None or 1 <= jobs <= 64, "jobs must be between 1 and 64")
    require(1 <= build_timeout <= 3600 and 1 <= test_timeout <= 3600,
            "build/test timeouts must be between 1 and 3600 seconds")
    require(0 < max_source_gib <= 100, "max source GiB must be between 0 and 100")
    p = gate.read_policy(policy)
    require(repeats >= p["min_repeats"], "requested repeats fall below policy.min_repeats")
    require((a / "Cargo.lock").is_file() and (b / "Cargo.lock").is_file(),
            "both projects need Cargo.lock for reproducible locked experiments")
    require((a / "Cargo.lock").read_bytes() == (b / "Cargo.lock").read_bytes(),
            "different Cargo.lock files confound A/B research: refusing")
    limit = int(max_source_gib * 1024 ** 3)
    hashes = {"baseline": bench.verify_source(a, limit)[0],
              "candidate": bench.verify_source(b, limit)[0]}
    return {"baseline": a, "candidate": b, "output": dest,
            "source_sha256": hashes, "policy": p}


def stage_report(status: str, message: str, verdict: dict | None) -> str:
    out = ["# CRust 16.0 — Surgical Trial Report", "", f"**Status: {status}**", "", message,
           "", "## Evidence and contracts", ""]
    if verdict is not None:
        changes = verdict.get("measurements", {})
        out.extend(["| Metric | A/B change |", "|---|---:|"])
        for k in ("cold_time_pct", "warm_time_pct", "retained_disk_pct", "candidate_retained_gib"):
            out.append(f"| `{k}` | {changes.get(k, 'unavailable')} |")
        out.extend(["", "| Contract | Result |", "|---|---|"])
        out.extend(f"| `{x['id']}` | {x['status']} |" for x in verdict.get("contracts", []))
    out.extend(["", "## Safety boundaries", "",
                "- Cargo owns every build/rebuild decision; CRust does not skip rustc or alter original projects.",
                "- Builds and tests may execute arbitrary code from trusted build scripts, macros, and tests.",
                "- Tests passing and matching metadata do not prove semantic equivalence or justify binary reuse.",
                "- Logical retained bytes are NOT peak disk or RAM. The budget policy is not a hard runtime quota.",
                "- SHA-256 integrity records are unsigned and do not protect against a maliciously rewritten manifest.",
                "- All build directories are isolated and deliberately left for inspection.", ""])
    return "\n".join(out)


def build_index(root: Path, status: str) -> dict:
    names = ["policy.json", "benchmark/evidence.json", "benchmark/summary.json",
             "benchmark/report.md", "tests/attestation.json", "verdict.json", "report.md"]
    entries = {name: digest(root / name) for name in names if (root / name).is_file()}
    require("verdict.json" in entries and "policy.json" in entries and "report.md" in entries,
            "release evidence missing")
    return {"schema_version": SCHEMA, "release": RELEASE, "status": status,
            "hash_algorithm": "sha256", "artifacts": entries,
            "compiler_reuse_authorized": False, "formal_proof": False}


def run_trial(args: argparse.Namespace) -> dict:
    require(args.trusted_source,
            "--trusted-source required: Cargo builds and tests can execute arbitrary code")
    state = preflight(args.baseline, args.candidate, args.output, args.policy,
                      args.repeats, args.jobs, args.build_timeout,
                      args.test_timeout, args.max_source_gib)
    dest: Path = state["output"]
    # No project source or existing Cargo target directory is modified.
    dest.mkdir(exist_ok=False)
    shutil.copyfile(args.policy, dest / "policy.json")
    policy = gate.read_policy(dest / "policy.json")
    decision: dict | None = None
    message = "Evidence collection did not finish. No optimization claim."
    status = "INCOMPLETE"
    error_type = None
    try:
        bargs = argparse.Namespace(
            baseline=state["baseline"], candidate=state["candidate"],
            output=dest / "benchmark", cargo=args.cargo, repeats=args.repeats,
            min_repeats=policy["min_repeats"], operation=args.operation,
            jobs=args.jobs, allow_network=False, allow_lockfile_difference=False,
            max_source_gib=args.max_source_gib, candidate_id=args.candidate_id,
            trace_rustc=getattr(args, "trace_rustc", False),
            min_speed_gain=policy["min_cold_speedup_pct"],
            max_regression=policy["max_disk_regression_pct"], timeout=args.build_timeout,
        )
        bench_result = bench.run_benchmark(bargs)
        if bench_result.get("verdict") == "BUILD_FAILURE":
            message = "At least one Cargo build failed or timed out. Tests and the gate were not run."
        else:
            attestation = gate.test_attestation(
                state["baseline"], state["candidate"], dest / "tests",
                args.cargo, args.test_timeout, args.jobs, True)
            if set(attestation.get("tests", {})) == {"baseline", "candidate"}:
                evidence = read_json(dest / "benchmark" / "evidence.json")
                # Refuse results if originals changed while benchmarking/testing.
                live_hashes = {k: bench.verify_source(state[k])[0]
                               for k in ("baseline", "candidate")}
                require(live_hashes == state["source_sha256"],
                        "one of the original source trees changed during the experiment")
                decision = gate.verdict(evidence, policy, attestation)
                status = decision["status"]
                message = ("Candidate passed experimental evidence contracts; human review required."
                           if status == "READY_FOR_REVIEW"
                           else "Candidate did not satisfy all experimental evidence contracts.")
            else:
                message = "A Cargo test failed or timed out. Complete, source-bound attestations unavailable."
    except (ValueError, KeyError, OSError, json.JSONDecodeError, RuntimeError) as exc:
        # Never turn an incomplete experiment into an approved change.
        error_type = type(exc).__name__
        message = f"Experiment incomplete ({error_type}). Inspect local build output; no optimization claim."
    report = {
        "schema_version": SCHEMA, "release": RELEASE, "status": status,
        "message": message, "error_type": error_type,
        "source_sha256": state["source_sha256"],
        "compiler_reuse_authorized": False, "correctness_proven": False,
        "formal_spark_proof": False,
        "contract_result": decision,
    }
    write_json(dest / "verdict.json", report)
    (dest / "report.md").write_text(stage_report(status, message, decision), encoding="utf-8")
    write_json(dest / INDEX, build_index(dest, status))
    return report


def verify_trial(root: Path) -> dict:
    root = root.resolve(strict=True)
    index = read_json(root / INDEX)
    require(index.get("schema_version") == SCHEMA and index.get("release") == RELEASE,
            "unexpected evidence chain schema or release")
    require(index.get("hash_algorithm") == "sha256", "unsupported hash algorithm")
    require(index.get("compiler_reuse_authorized") is False and index.get("formal_proof") is False,
            "invalid permission/proof claims")
    entries = index.get("artifacts")
    require(isinstance(entries, dict), "missing integrity records")
    allowed = {"policy.json", "benchmark/evidence.json", "benchmark/summary.json",
               "benchmark/report.md", "tests/attestation.json", "verdict.json", "report.md"}
    require(set(entries) <= allowed and {"policy.json", "verdict.json", "report.md"} <= set(entries),
            "missing/unknown evidence artifacts")
    for rel, expected in entries.items():
        require(type(expected) is str and len(expected) == 64, f"bad digest {rel}")
        path = root / rel
        require(path.is_file() and not path.is_symlink() and digest(path) == expected,
                f"evidence missing or changed: {rel}")
    # Detect deletion of any known evidence file after manifest creation.
    for rel in allowed - set(entries):
        require(not (root / rel).exists(), f"unindexed evidence artifact: {rel}")
    policy = gate.read_policy(root / "policy.json")
    report = read_json(root / "verdict.json")
    require(report.get("status") == index.get("status"), "status mismatch")
    require(report.get("compiler_reuse_authorized") is False and
            report.get("correctness_proven") is False, "invalid correctness claim")
    if "benchmark/evidence.json" in entries and "tests/attestation.json" in entries and report.get("contract_result") is not None:
        recomputed = gate.verdict(read_json(root / "benchmark" / "evidence.json"),
                                  policy, read_json(root / "tests" / "attestation.json"))
        require(recomputed == report["contract_result"] and recomputed["status"] == report["status"],
                "Ada contract verdict does not match stored evidence")
    else:
        require(report["status"] == "INCOMPLETE" and report.get("contract_result") is None,
                "missing evidence cannot authorize readiness")
    return {"release": RELEASE, "status": report["status"],
            "verified_files": len(entries), "checksums_valid": True,
            "correctness_proven": False, "compiler_reuse_authorized": False,
            "warning": "Unsigned integrity manifest; checksums are not authentication."}


def build_parser() -> argparse.ArgumentParser:
    p = argparse.ArgumentParser(description="CRust 16: experimental source-bound A/B compilation evidence chain")
    sub = p.add_subparsers(dest="command", required=True)
    r = sub.add_parser("run", help="benchmark, test, apply Ada contracts, write evidence chain")
    r.add_argument("--baseline", type=Path, required=True)
    r.add_argument("--candidate", type=Path, required=True)
    r.add_argument("--output", type=Path, required=True, help="NEW, non-overlapping output directory")
    r.add_argument("--policy", type=Path, default=gate.DEFAULT_POLICY)
    r.add_argument("--cargo", default="cargo")
    r.add_argument("--trace-rustc", action="store_true", help="capture real rustc invocations (Linux/macOS)")
    r.add_argument("--candidate-id", default=None)
    r.add_argument("--repeats", type=int, default=3)
    r.add_argument("--jobs", type=int, default=None)
    r.add_argument("--operation", choices=("check", "build", "test"), default="build")
    r.add_argument("--build-timeout", type=int, default=600)
    r.add_argument("--test-timeout", type=int, default=600)
    r.add_argument("--max-source-gib", type=float, default=5.0)
    r.add_argument("--trusted-source", action="store_true", help="REQUIRED: builds run third-party code")
    v = sub.add_parser("verify", help="offline integrity and gate recomputation; never executes Cargo")
    v.add_argument("--output", type=Path, required=True)
    v.add_argument("--json", action="store_true")
    return p


def main(argv: list[str] | None = None) -> int:
    args = build_parser().parse_args(argv)
    try:
        if args.command == "run":
            report = run_trial(args)
            print(f"CRust 16.0: {report['status']}. Evidence: {args.output}")
            return 0 if report["status"] == "READY_FOR_REVIEW" else 2
        result = verify_trial(args.output)
        if args.json:
            print(json.dumps(result, indent=2))
        else:
            print(f"Verified {result['verified_files']} files; status: {result['status']}; NO compilation reuse authorized.")
        return 0
    except (ValueError, KeyError, OSError, json.JSONDecodeError, RuntimeError) as exc:
        print(f"CRust surgical trial error: {exc}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    sys.exit(main())
