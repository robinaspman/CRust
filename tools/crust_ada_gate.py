#!/usr/bin/env python3
"""CRust 15: Ada-inspired evidence contracts for controlled Cargo experiments.

This is NOT a SPARK proof of Rust or a substitute for compiler verification.
It neither modifies Cargo caches nor approves binary reuse. All source builds
performed by ``test-attest`` may execute build scripts: run TRUSTED sources only.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import math
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time
from typing import Any

from crust_surgery_bench import IGNORED, compiler_version, verify_source, within

SCHEMA = 1
GIB = 1024 ** 3
ROOT = Path(__file__).resolve().parents[1]
DEFAULT_POLICY = ROOT / "policies" / "ada-contracts-default.json"
HEX = set("0123456789abcdef")


def require(condition: bool, message: str) -> None:
    if not condition:
        raise ValueError(message)


def number(value: Any, label: str, *, minimum: float = 0.0, integer: bool = False) -> float:
    if isinstance(value, bool) or not isinstance(value, (int, float)) or not math.isfinite(value):
        raise ValueError(f"{label}: expected a finite number")
    if integer and (not isinstance(value, int) or value != int(value)):
        raise ValueError(f"{label}: expected an integer")
    if value < minimum:
        raise ValueError(f"{label}: value below {minimum}")
    return float(value)


def sha256(value: Any, label: str) -> str:
    if not isinstance(value, str) or len(value) != 64 or any(c not in HEX for c in value):
        raise ValueError(f"{label}: expected a lowercase SHA-256 digest")
    return value


def load_json(path: Path) -> dict:
    data = json.loads(path.read_text(encoding="utf-8"))
    require(isinstance(data, dict), f"{path.name}: expected a JSON object")
    return data


def read_policy(path: Path) -> dict:
    p = load_json(path)
    expected = {"schema", "min_repeats", "min_cold_speedup_pct", "max_warm_regression_pct",
                "max_disk_regression_pct", "max_retained_gib", "require_tests", "require_matching_toolchain"}
    require(set(p) == expected, "policy: missing/unknown keys")
    require(type(p["schema"]) is int and p["schema"] == SCHEMA, "policy: unsupported schema")
    number(p["min_repeats"], "min_repeats", minimum=2, integer=True)
    require(p["min_repeats"] <= 50, "min_repeats exceeds 50")
    for key in ("min_cold_speedup_pct", "max_warm_regression_pct", "max_disk_regression_pct", "max_retained_gib"):
        number(p[key], key)
    require(p["max_retained_gib"] > 0, "max_retained_gib must be positive")
    require(p["max_retained_gib"] < 1024 * 1024, "storage budget unrealistically high")
    require(p["min_cold_speedup_pct"] <= 100, "minimum percentage must not exceed 100")
    for key in ("require_tests", "require_matching_toolchain"):
        require(type(p[key]) is bool, f"{key} must be a boolean")
    return p


def check_evidence(data: dict) -> dict:
    require(data.get("schema_version") == SCHEMA, "evidence: unsupported schema")
    require(data.get("operation") in ("check", "build", "test"), "evidence: unknown Cargo operation")
    require(type(data.get("lockfile_identical")) is bool, "evidence: lockfile comparison unavailable")
    sources = data.get("sources")
    require(isinstance(sources, dict), "evidence: missing sources")
    for variant in ("baseline", "candidate"):
        require(isinstance(sources.get(variant), dict), f"evidence: missing {variant} source")
        sha256(sources[variant].get("sha256"), f"evidence.{variant}.sha256")
    for key in ("cargo_version", "rustc_version"):
        require(isinstance(data.get(key), str), f"evidence: {key} missing")
    samples = data.get("samples")
    require(isinstance(samples, list) and samples, "evidence: no samples")
    collected: dict[str, dict[int, dict]] = {"baseline": {}, "candidate": {}}
    for sample in samples:
        require(isinstance(sample, dict), "evidence: invalid sample")
        label, repeat = sample.get("variant"), sample.get("repeat")
        require(label in collected, "evidence: invalid sample label")
        number(repeat, "repeat", minimum=1, integer=True)
        require(repeat not in collected[label], "evidence: duplicate sample repetition")
        collected[label][repeat] = sample
        for phase in ("cold", "warm"):
            record = sample.get(phase)
            require(isinstance(record, dict), "evidence: missing build phase")
            number(record.get("elapsed_seconds"), "elapsed_seconds", minimum=0.000001)
            number(record.get("exit_code"), "exit_code", integer=True)
            require(type(record.get("cargo_success")) is bool, "evidence: missing cargo_success")
            events = record.get("events")
            require(isinstance(events, dict), "evidence: missing Cargo events")
            require(type(events.get("build_finished")) in (bool, type(None)), "evidence: invalid build-finished event")
            number(events.get("compiler_errors"), "compiler_errors", integer=True)
            disk = record.get("disk_after")
            require(isinstance(disk, dict), "evidence: missing disk measurement")
            number(disk.get("logical_bytes"), "logical_bytes", integer=True)
    # No result is accepted if repetitions are missing from either arm.
    require(set(collected["baseline"]) == set(collected["candidate"]), "evidence: unpaired A/B repetitions")
    return collected


def validate_attestation(att: dict | None) -> dict | None:
    if att is None:
        return None
    require(att.get("schema_version") == SCHEMA, "attestation: unsupported schema")
    require(att.get("generator") == "CRust Ada Gate test-attest", "attestation: unknown generator")
    require(isinstance(att.get("cargo_version"), str), "attestation: missing cargo version")
    require(isinstance(att.get("rustc_version"), str), "attestation: missing rustc version")
    records = att.get("tests")
    require(isinstance(records, dict) and set(records) == {"baseline", "candidate"}, "attestation: missing test results")
    for label, item in records.items():
        require(isinstance(item, dict), f"attestation: bad {label} result")
        sha256(item.get("source_sha256"), f"attestation.{label}.sha256")
        require(type(item.get("passed")) is bool, f"attestation: missing {label} pass status")
        require(type(item.get("exit_code")) is int, f"attestation: missing {label} exit code")
    return att


def verdict(evidence: dict, policy: dict, attestation: dict | None = None) -> dict:
    runs = check_evidence(evidence)
    attestation = validate_attestation(attestation)
    checks: list[dict] = []

    def add(key: str, ok: bool | None, detail: str) -> None:
        checks.append({"id": key, "status": "PASS" if ok is True else "FAIL" if ok is False else "UNKNOWN", "detail": detail})

    source_different = evidence["sources"]["baseline"]["sha256"] != evidence["sources"]["candidate"]["sha256"]
    add("PRE-DIFFERENT-SOURCE", source_different, "candidate source must differ from baseline source; identical-source controls cannot claim improvements")
    add("PRE-LOCKFILE", evidence["lockfile_identical"], "Cargo.lock must match between A/B variants")
    repeat_count = len(runs["baseline"])
    add("PRE-SAMPLE-COUNT", repeat_count >= policy["min_repeats"], f"{repeat_count} paired repetitions, policy minimum {policy['min_repeats']}")

    toolchain_known = all(evidence[k] not in ("unavailable", "") for k in ("cargo_version", "rustc_version"))
    add("PRE-TOOLCHAIN-KNOWN", toolchain_known, "recorded Cargo/rustc versions must be available")
    passing_builds = all(r[phase]["cargo_success"] and r[phase]["exit_code"] == 0
                         and r[phase]["events"]["build_finished"] is True
                         and r[phase]["events"]["compiler_errors"] == 0
                         for label in runs for r in runs[label].values() for phase in ("cold", "warm"))
    add("INV-ALL-BUILDS-PASS", passing_builds, "all cold and warm builds must finish successfully with no reported compiler errors")

    def med(label: str, phase: str, kind: str) -> float:
        import statistics
        seq = []
        for r in runs[label].values():
            value = r[phase]["disk_after"]["logical_bytes"] if kind == "disk" else r[phase]["elapsed_seconds"]
            seq.append(value)
        return float(statistics.median(seq))

    b_cold, c_cold = med("baseline", "cold", "time"), med("candidate", "cold", "time")
    b_warm, c_warm = med("baseline", "warm", "time"), med("candidate", "warm", "time")
    b_disk, c_disk = med("baseline", "warm", "disk"), med("candidate", "warm", "disk")
    changes = {"cold_time_pct": round(100 * (c_cold - b_cold) / b_cold, 4),
               "warm_time_pct": round(100 * (c_warm - b_warm) / b_warm, 4),
               "retained_disk_pct": round(100 * (c_disk - b_disk) / b_disk, 4) if b_disk else None,
               "candidate_retained_gib": round(c_disk / GIB, 6),
               "baseline_retained_gib": round(b_disk / GIB, 6)}

    add("POST-COLD-SPEED", changes["cold_time_pct"] <= -policy["min_cold_speedup_pct"],
        f"measured {changes['cold_time_pct']:+.3f}%; require at least {policy['min_cold_speedup_pct']}% reduction")
    add("POST-WARM-REGRESSION", changes["warm_time_pct"] <= policy["max_warm_regression_pct"],
        f"measured {changes['warm_time_pct']:+.3f}%; max tolerated slowdown {policy['max_warm_regression_pct']}%")
    add("POST-DISK-REGRESSION", None if changes["retained_disk_pct"] is None else
        changes["retained_disk_pct"] <= policy["max_disk_regression_pct"],
        f"measured {changes['retained_disk_pct']}%; max tolerated increase {policy['max_disk_regression_pct']}%")
    add("INV-STORAGE-CEILING", c_disk <= policy["max_retained_gib"] * GIB,
        f"candidate median retained disk {changes['candidate_retained_gib']} GiB; ceiling {policy['max_retained_gib']} GiB; peak disk NOT measured")

    if policy["require_tests"]:
        if attestation is None:
            add("INV-TESTS-BOUND", None, "no independently generated test attestation supplied")
        else:
            source_bound = all(attestation["tests"][label]["source_sha256"] == evidence["sources"][label]["sha256"]
                               for label in ("baseline", "candidate"))
            add("INV-TESTS-BOUND", source_bound, "tests must refer to the identical source bytes as the benchmark")
            tests_pass = all(attestation["tests"][label]["passed"] and attestation["tests"][label]["exit_code"] == 0
                             for label in ("baseline", "candidate"))
            add("INV-TESTS-PASSED", tests_pass, "both variants must pass cargo test")
            if policy["require_matching_toolchain"]:
                match = (attestation["cargo_version"] == evidence["cargo_version"]
                         and attestation["rustc_version"] == evidence["rustc_version"])
                add("PRE-TEST-TOOLCHAIN", match, "test attestation toolchain must match benchmark toolchain")
    elif policy["require_matching_toolchain"] and attestation is not None:
        add("PRE-TEST-TOOLCHAIN", attestation["cargo_version"] == evidence["cargo_version"]
            and attestation["rustc_version"] == evidence["rustc_version"],
            "attestation toolchain must match benchmark toolchain")

    status = "REJECTED" if any(c["status"] == "FAIL" for c in checks) else \
             "INCOMPLETE" if any(c["status"] == "UNKNOWN" for c in checks) else "READY_FOR_REVIEW"
    return {"schema_version": SCHEMA, "release": "15.0", "status": status,
            "contracts": checks, "measurements": changes, "paired_repeats": repeat_count,
            "correctness_proven": False, "compiler_reuse_authorized": False,
            "formal_spark_proof": False,
            "scope": "Experiment acceptance only. Passing tests do not prove semantic equivalence. Does not measure peak disk or RAM."}


def markdown(result: dict) -> str:
    rows = ["# CRust 15.0 — Ada-Inspired Contract Gate", "", f"**Status: {result['status']}**", "",
            "| Contract | Result | Meaning |", "|---|---|---|"]
    for item in result["contracts"]:
        rows.append(f"| `{item['id']}` | {item['status']} | {item['detail'].replace('|', '/')} |")
    rows += ["", "## Measurements", "", "```json", json.dumps(result["measurements"], indent=2), "```", "",
             "**No formal proof of rustc or semantic equivalence. No recompilation-skipping authorization.**",
             "Disk values are retained logical bytes, not peak disk or filesystem-allocated bytes.", ""]
    return "\n".join(rows)


def new_output(dirpath: Path, payloads: dict[str, str]) -> None:
    absolute = dirpath.resolve()
    require(absolute.parent.is_dir(), "output parent directory does not exist")
    absolute.mkdir(exist_ok=False)
    for name, content in payloads.items():
        (absolute / name).write_text(content, encoding="utf-8")


def test_attestation(baseline: Path, candidate: Path, output: Path, cargo: str,
                     timeout: int, jobs: int | None, trusted_source: bool) -> dict:
    require(trusted_source, "--trusted-source is required: Cargo build scripts can execute arbitrary code")
    require(0 < timeout <= 3600, "timeout must be between 1 and 3600 seconds")
    if jobs is not None:
        require(1 <= jobs <= 64, "jobs must be between 1 and 64")
    sources = {"baseline": baseline.resolve(strict=True), "candidate": candidate.resolve(strict=True)}
    target = output.resolve()
    require(not target.exists() and target.parent.is_dir(), "output must be a new directory")
    for path in sources.values():
        require(not within(target, path) and not within(path, target), "output cannot overlap source")
    hashes = {label: verify_source(path)[0] for label, path in sources.items()}
    for path in sources.values():
        require((path / "Cargo.lock").is_file(), "Cargo.lock is required for locked/offline test attestation")
    # The output path is deliberately created only after preconditions succeed.
    target.mkdir()
    result: dict = {"schema_version": SCHEMA, "generator": "CRust Ada Gate test-attest",
                    "cargo_version": compiler_version(cargo), "rustc_version": compiler_version("rustc"), "tests": {}}
    for label in ("baseline", "candidate"):
        stage = target / label / "source"
        dest = target / label / "target"
        shutil.copytree(sources[label], stage, ignore=shutil.ignore_patterns(*IGNORED), symlinks=False)
        # Reject races or modified source during staging.
        require(verify_source(stage)[0] == hashes[label], "source changed during staging")
        command = [cargo, "test", "--locked", "--offline"]
        if jobs:
            command.extend(["--jobs", str(jobs)])
        import os
        env = os.environ.copy()
        env["CARGO_TARGET_DIR"] = str(dest)
        start = time.perf_counter()
        with tempfile.TemporaryFile() as stdout, tempfile.TemporaryFile() as stderr:
            try:
                proc = subprocess.run(command, cwd=stage, env=env, stdout=stdout, stderr=stderr, timeout=timeout)
                code = proc.returncode
                timed_out = False
            except subprocess.TimeoutExpired:
                code = 124
                timed_out = True
        result["tests"][label] = {"source_sha256": hashes[label], "passed": code == 0,
                                   "exit_code": code, "timed_out": timed_out,
                                   "elapsed_seconds": round(time.perf_counter() - start, 6)}
        (target / "attestation.json").write_text(json.dumps(result, indent=2) + "\n", encoding="utf-8")
        if code != 0:
            break
    return result


def parser() -> argparse.ArgumentParser:
    p = argparse.ArgumentParser(description="CRust 15: Ada-inspired experimental correctness / resource contracts")
    sub = p.add_subparsers(dest="cmd", required=True)
    check = sub.add_parser("check", help="compare benchmark evidence against explicit contracts, no code executed")
    check.add_argument("--evidence", type=Path, required=True)
    check.add_argument("--policy", type=Path, default=DEFAULT_POLICY)
    check.add_argument("--attestation", type=Path)
    check.add_argument("--output", type=Path, help="write report.json and report.md to NEW directory")
    check.add_argument("--json", action="store_true")
    att = sub.add_parser("test-attest", help="run Cargo tests on isolated copies of TRUSTED sources")
    att.add_argument("--baseline", type=Path, required=True)
    att.add_argument("--candidate", type=Path, required=True)
    att.add_argument("--output", type=Path, required=True)
    att.add_argument("--cargo", default="cargo")
    att.add_argument("--timeout", type=int, default=300)
    att.add_argument("--jobs", type=int)
    att.add_argument("--trusted-source", action="store_true")
    return p


def main(argv: list[str] | None = None) -> int:
    args = parser().parse_args(argv)
    try:
        if args.cmd == "check":
            data = load_json(args.evidence)
            policy = read_policy(args.policy)
            attestation = load_json(args.attestation) if args.attestation else None
            report = verdict(data, policy, attestation)
            if args.output:
                new_output(args.output, {"report.json": json.dumps(report, indent=2) + "\n",
                                         "report.md": markdown(report)})
            print(json.dumps(report, indent=2) if args.json else f"{report['status']}: {len(report['contracts'])} contracts; no formal proof or compiler reuse")
            return {"READY_FOR_REVIEW": 0, "REJECTED": 1, "INCOMPLETE": 2}[report["status"]]
        results = test_attestation(args.baseline, args.candidate, args.output, args.cargo,
                                   args.timeout, args.jobs, args.trusted_source)
        print("PASS" if len(results["tests"]) == 2 and all(r["passed"] for r in results["tests"].values()) else "FAILED/INCOMPLETE")
        return 0 if len(results["tests"]) == 2 and all(r["passed"] for r in results["tests"].values()) else 1
    except (ValueError, KeyError, TypeError, OSError, json.JSONDecodeError, subprocess.SubprocessError) as error:
        print(f"CRust Ada Gate error: {error}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    sys.exit(main())
