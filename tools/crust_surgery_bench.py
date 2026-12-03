#!/usr/bin/env python3
"""CRust 14.0: isolated, evidence-first A/B Rust compilation benchmark.

This never reuses or edits Cargo's normal target directory, never invokes
cargo clean, and never authorizes skipping compilations. No third-party Python
packages are required. Run only on Rust projects whose build scripts you trust.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import statistics
import subprocess
import sys
import tempfile
import time
from typing import Any, Iterable

# Some existing offline tests load this module by importlib without adding
# the tools directory to sys.path. Resolve the sibling wrapper explicitly.
TOOLS_DIR = str(Path(__file__).resolve().parent)
if TOOLS_DIR not in sys.path:
    sys.path.insert(0, TOOLS_DIR)
import crust_rustc_trace as rustc_trace


def rustc_wrapper_program() -> str:
    """The program Cargo runs as RUSTC_WRAPPER.

    The trace module itself when it can be executed; otherwise (a FAT/exFAT
    drive mounted with ``showexec``/``noexec``, or a checkout without the
    executable bit) a two-line launcher in a private cache directory that runs
    it with this interpreter. Cargo needs a single program path here.
    """
    module = Path(rustc_trace.__file__).resolve()
    if os.access(module, os.X_OK):
        return str(module)
    import shlex
    body = f"#!/bin/sh\nexec {shlex.quote(sys.executable)} {shlex.quote(str(module))} \"$@\"\n"
    base = Path(os.environ.get("XDG_CACHE_HOME") or Path.home() / ".cache") / "crust" / "wrapper"
    base.mkdir(parents=True, exist_ok=True, mode=0o700)
    launcher = base / f"rustc-trace-{hashlib.sha256(body.encode()).hexdigest()[:16]}.sh"
    if not launcher.is_file() or launcher.is_symlink() or launcher.read_text() != body:
        tmp = base / f".{launcher.name}.{os.getpid()}.tmp"
        tmp.write_text(body)
        tmp.chmod(0o700)
        os.replace(tmp, launcher)
    if not os.access(launcher, os.X_OK):
        raise ValueError(f"cannot make an executable RUSTC_WRAPPER launcher in {base}")
    return str(launcher)

ROOT = Path(__file__).resolve().parents[1]
CATALOG = ROOT / "research" / "compiler_surgery_catalog.json"
IGNORED = {".git", "target", ".hg", ".svn", "__pycache__", ".venv", "node_modules"}
SCHEMA = 1


def validate_candidate(candidate_id: str | None, catalog: Path = CATALOG) -> dict | None:
    if candidate_id is None:
        return None
    obj = json.loads(catalog.read_text(encoding="utf-8"))
    for item in obj.get("entries", []):
        if item.get("id") == candidate_id:
            return {k: item[k] for k in ("id", "origin", "idea", "issues", "guard")}
    raise ValueError(f"unknown surgery ID: {candidate_id}")


def within(child: Path, parent: Path) -> bool:
    try:
        child.resolve().relative_to(parent.resolve())
        return True
    except ValueError:
        return False


def verify_source(root: Path, max_bytes: int = 5 * 1024**3) -> tuple[str, int, int]:
    """Hash source contents deterministically; reject symlinks and special files.

    This is a data integrity fingerprint, *not* a compilation-compatibility hash.
    """
    if not (root / "Cargo.toml").is_file():
        raise ValueError(f"missing Cargo.toml: {root}")
    h = hashlib.sha256()
    count = total = 0
    for base, dirs, names in os.walk(root, topdown=True, followlinks=False):
        basepath = Path(base)
        dirs[:] = sorted(d for d in dirs if d not in IGNORED)
        for name in dirs:
            if (basepath / name).is_symlink():
                raise ValueError("symlinked directories are not allowed in staged benchmark sources")
        for name in sorted(names):
            file = basepath / name
            if file.is_symlink():
                raise ValueError("symlinked files are not allowed in staged benchmark sources")
            if not file.is_file():
                raise ValueError("special files are not allowed in staged benchmark sources")
            size = file.stat().st_size
            total += size
            if total > max_bytes:
                raise ValueError("source directory is larger than --max-source-gib")
            rel = file.relative_to(root).as_posix().encode("utf-8", "surrogateescape")
            h.update(len(rel).to_bytes(8, "big"))
            h.update(rel)
            h.update(size.to_bytes(8, "big"))
            with file.open("rb") as stream:
                while block := stream.read(1024 * 1024):
                    h.update(block)
            count += 1
    return h.hexdigest(), count, total


def tree_usage(root: Path) -> dict[str, int | None]:
    logical = allocated = files = 0
    supports_blocks = True
    for base, dirs, names in os.walk(root, followlinks=False):
        dirs[:] = [d for d in dirs if not (Path(base) / d).is_symlink()]
        for name in names:
            file = Path(base) / name
            if file.is_symlink() or not file.is_file():
                continue
            st = file.stat()
            files += 1
            logical += st.st_size
            if hasattr(st, "st_blocks"):
                allocated += st.st_blocks * 512
            else:
                supports_blocks = False
    return {"logical_bytes": logical, "allocated_bytes": allocated if supports_blocks else None,
            "file_count": files}


def parse_cargo_lines(text: str | Iterable[str]) -> dict[str, Any]:
    """Use Cargo's documented compiler-artifact `fresh` field, not file mtimes."""
    artifacts: list[dict] = []
    errors = 0
    finished: bool | None = None
    bad_json = 0
    for line in (text.splitlines() if isinstance(text, str) else text):
        if not line.startswith("{"):
            continue
        try:
            obj = json.loads(line)
        except json.JSONDecodeError:
            bad_json += 1
            continue
        if not isinstance(obj, dict):
            continue
        reason = obj.get("reason")
        if reason == "compiler-artifact":
            target = obj.get("target") or {}
            artifacts.append({
                "package_id_hash": hashlib.sha256(str(obj.get("package_id", "unknown")).encode("utf-8")).hexdigest()[:16],
                "target": str(target.get("name", "unknown")) if isinstance(target, dict) else "unknown",
                "kind": target.get("kind", []) if isinstance(target, dict) else [],
                "fresh": obj.get("fresh") if type(obj.get("fresh")) is bool else None,
            })
        elif reason == "compiler-message":
            message = obj.get("message", {})
            if isinstance(message, dict) and message.get("level") == "error":
                errors += 1
        elif reason == "build-finished":
            if type(obj.get("success")) is bool:
                finished = obj["success"]
    fresh = sum(a["fresh"] is True for a in artifacts)
    compiled = sum(a["fresh"] is False for a in artifacts)
    return {"artifact_events": len(artifacts), "fresh": fresh, "compiled": compiled,
            "unknown_freshness": len(artifacts) - fresh - compiled,
            "compiler_errors": errors, "build_finished": finished,
            "bad_json_lines": bad_json, "artifacts": artifacts}


def compiler_version(binary: str) -> str:
    try:
        result = subprocess.run([binary, "--version"], capture_output=True, text=True, timeout=10)
        return result.stdout.strip()[:400] if result.returncode == 0 else "unavailable"
    except (OSError, subprocess.TimeoutExpired):
        return "unavailable"


def one_build(cargo: str, staged: Path, target: Path, operation: str,
              offline: bool, jobs: int | None, timeout_seconds: int | None = None,
              trace_dir: Path | None = None) -> dict:
    command = [cargo, operation, "--locked", "--message-format=json"]
    if offline:
        command.append("--offline")
    if operation == "test":
        # `test --no-run` records compilation only, never runs test executables.
        command.append("--no-run")
    if jobs:
        command.extend(["--jobs", str(jobs)])
    env = os.environ.copy()
    env["CARGO_TARGET_DIR"] = str(target)
    if trace_dir is not None:
        if os.name == "nt":
            raise ValueError("compiler wrapper tracing currently requires POSIX; use Cargo JSON on Windows")
        if env.get("RUSTC_WRAPPER"):
            raise ValueError("refusing to replace an existing RUSTC_WRAPPER")
        if not trace_dir.parent.is_dir():
            raise ValueError("trace parent does not exist")
        trace_dir.mkdir(exist_ok=False)
        env["RUSTC_WRAPPER"] = rustc_wrapper_program()
        env["CRUST_RUSTC_TRACE_DIR"] = str(trace_dir.resolve())
    # Cargo is the only component allowed to make compilation/reuse decisions.
    begin = time.perf_counter()
    # Bounded Python memory: spool Cargo's potentially large JSON log into
    # temporary files, then parse line-by-line. Logs are removed automatically.
    with tempfile.TemporaryFile(mode="w+t", encoding="utf-8") as stdout_log, \
         tempfile.TemporaryFile(mode="w+t", encoding="utf-8") as stderr_log:
        timed_out = False
        try:
            result = subprocess.run(command, cwd=staged, env=env,
                                    stdout=stdout_log, stderr=stderr_log,
                                    timeout=timeout_seconds)
            exit_code = result.returncode
        except subprocess.TimeoutExpired:
            # subprocess.run terminates its direct child. Descendant build
            # scripts may survive; use only trusted source in isolated dirs.
            exit_code = 124
            timed_out = True
        elapsed = time.perf_counter() - begin
        stdout_log.seek(0)
        events = parse_cargo_lines(stdout_log)
    # Intentional: no raw compiler stdout/stderr is persisted; it can contain
    # absolute paths, credentials embedded in build-script output, or source.
    rustc_evidence = None
    if trace_dir is not None:
        rustc_evidence = rustc_trace.summarize(trace_dir)
        if (exit_code == 0 and events["compiled"] > 0 and
                rustc_evidence["crate_compilations"] == 0):
            raise ValueError("Cargo reported compiled artifacts but the rustc wrapper recorded none")
    return {"elapsed_seconds": round(elapsed, 6), "exit_code": exit_code, "timed_out": timed_out,
            "cargo_success": exit_code == 0 and events["build_finished"] is True,
            "events": events, "disk_after": tree_usage(target),
            **({"rustc_trace": rustc_evidence} if trace_dir is not None else {})}


def median(numbers: list[float | int]) -> float:
    return float(statistics.median(numbers))


def percentage(new: float, old: float) -> float | None:
    if old <= 0:
        return None
    return round(100.0 * (new - old) / old, 3)


def compare_runs(data: dict, min_repeats: int = 3,
                 speed_target_pct: float = 5.0, disk_max_regression_pct: float = 5.0) -> dict:
    samples = data.get("samples", [])
    base = [s for s in samples if s.get("variant") == "baseline"]
    cand = [s for s in samples if s.get("variant") == "candidate"]
    if not base or not cand:
        raise ValueError("both baseline and candidate samples are required")
    for s in base + cand:
        if any(not s[phase]["cargo_success"] for phase in ("cold", "warm")):
            return {"verdict": "BUILD_FAILURE", "speed_gain_pct": None,
                    "reason": "at least one Cargo build failed; no optimization claim"}
    def phase_stats(items: list[dict]) -> dict:
        return {
            "cold_seconds_median": median([s["cold"]["elapsed_seconds"] for s in items]),
            "warm_seconds_median": median([s["warm"]["elapsed_seconds"] for s in items]),
            "retained_disk_bytes_median": median([s["warm"]["disk_after"]["logical_bytes"] for s in items]),
            "cold_compiled_events_median": median([s["cold"]["events"]["compiled"] for s in items]),
            "warm_compiled_events_median": median([s["warm"]["events"]["compiled"] for s in items]),
        }
    bs, cs = phase_stats(base), phase_stats(cand)
    cold = percentage(cs["cold_seconds_median"], bs["cold_seconds_median"])
    warm = percentage(cs["warm_seconds_median"], bs["warm_seconds_median"])
    disk = percentage(cs["retained_disk_bytes_median"], bs["retained_disk_bytes_median"])
    repeat_count = min(len(base), len(cand))
    sources = data.get("sources") or {}
    same_sources = bool(sources.get("baseline") and sources.get("candidate")
                        and sources["baseline"].get("sha256") == sources["candidate"].get("sha256"))
    if same_sources:
        verdict, reason = "IDENTICAL_SOURCES_CONTROL", "both source trees have identical bytes; observed variation is measurement noise, not an optimization"
    elif data.get("lockfile_identical") is False:
        verdict, reason = "CONFOUNDED_LOCKFILE", "dependency lockfiles differ; results are not a controlled compiler comparison"
    elif repeat_count < min_repeats:
        verdict, reason = "INSUFFICIENT_EVIDENCE", "too few independent measurements"
    elif cold is None or warm is None or disk is None:
        verdict, reason = "INCONCLUSIVE", "a metric denominator was zero"
    elif cold <= -speed_target_pct and warm <= disk_max_regression_pct and disk <= disk_max_regression_pct:
        verdict, reason = "CANDIDATE_FOR_REVIEW", "cold-build improvement met the configured threshold; validate correctness and reproducibility separately"
    elif cold >= speed_target_pct or warm > disk_max_regression_pct or disk > disk_max_regression_pct:
        verdict, reason = "REGRESSION_OR_TRADEOFF", "performance or storage crossed a regression threshold"
    else:
        verdict, reason = "INCONCLUSIVE", "no reliable threshold-crossing improvement"
    return {"verdict": verdict, "reason": reason, "repetitions_per_variant": repeat_count,
            "baseline": bs, "candidate": cs, "cold_time_change_pct": cold,
            "warm_time_change_pct": warm, "retained_disk_change_pct": disk,
            "speed_gain_pct": None if cold is None else -cold,
            "reuse_authorized": False, "correctness_proven": False,
            "caveat": "wall-clock measurements are noisy; compilation success does not prove semantic equivalence"}


def render_markdown(data: dict, report: dict) -> str:
    def pct(v: float | None) -> str:
        return "n/a" if v is None else f"{v:+.2f}%"
    out = ["# CRust 14.0 — Surgical Benchmark Evidence", "",
           f"**Research candidate:** {data.get('candidate_id') or 'unassigned'}",
           f"**Operation:** `cargo {data['operation']}` · **Repetitions per variant:** {data['repeats']}",
           f"**Verdict:** **{report['verdict']}**", "", report["reason"], "",
           "| Metric | Baseline median | Candidate median | Change |",
           "|---|---:|---:|---:|"]
    if "baseline" in report:
        metrics = [("Cold build", "cold_seconds_median", "s", "cold_time_change_pct"),
                   ("Warm build", "warm_seconds_median", "s", "warm_time_change_pct"),
                   ("Retained disk", "retained_disk_bytes_median", "bytes", "retained_disk_change_pct")]
        for name, key, unit, diff in metrics:
            out.append(f"| {name} | {report['baseline'][key]:,.2f} {unit} | "
                       f"{report['candidate'][key]:,.2f} {unit} | {pct(report[diff])} |")
    out += ["", "**No compiler-reuse authorization.** No rustc internals were modified.",
            "A successful build alone does not establish correctness or compatibility.",
            "Memory use and peak transient disk usage are **not measured** by this experiment.",
            "Cached dependencies, environmental load and hardware can affect the measurements.", "",
            "## Reproduction context", "",
            f"- Cargo: `{data['cargo_version']}`",
            f"- Rustc: `{data['rustc_version']}`",
            f"- Cargo network permitted: `{not data['offline']}`",
            "- The two source hashes are file-content snapshots, not Rust interface hashes.",
            "- Build outputs were isolated and never copied into existing Cargo caches.", ""]
    return "\n".join(out)


def output_exclusive(path: Path) -> None:
    if not path.parent.is_dir():
        raise ValueError("output's parent directory must exist")
    path.mkdir(exist_ok=False)


def run_benchmark(args: argparse.Namespace) -> dict:
    baseline = args.baseline.resolve(strict=True)
    candidate = args.candidate.resolve(strict=True)
    dest = args.output.resolve()
    if dest.exists():
        raise ValueError("output already exists: refuse to overwrite")
    if any(within(dest, source) or within(source, dest) for source in (baseline, candidate)):
        raise ValueError("output must be outside both source trees")
    if not (1 <= args.repeats <= 20):
        raise ValueError("repeats must be between 1 and 20")
    if args.jobs is not None and not (1 <= args.jobs <= 128):
        raise ValueError("jobs must be between 1 and 128")
    if getattr(args, "timeout", None) is not None and not (1 <= args.timeout <= 3600):
        raise ValueError("timeout must be between 1 and 3600 seconds")
    candidate_desc = validate_candidate(args.candidate_id)
    max_bytes = int(args.max_source_gib * 1024**3)
    if max_bytes <= 0:
        raise ValueError("max-source-gib must be positive")
    base_hash, bn, bb = verify_source(baseline, max_bytes)
    cand_hash, cn, cb = verify_source(candidate, max_bytes)
    locks = [p / "Cargo.lock" for p in (baseline, candidate)]
    if not all(p.is_file() for p in locks):
        raise ValueError("Cargo.lock is required in both projects for --locked builds")
    if locks[0].read_bytes() != locks[1].read_bytes() and not args.allow_lockfile_difference:
        raise ValueError("Cargo.lock files differ; use --allow-lockfile-difference to acknowledge this")
    if getattr(args, "trace_rustc", False):
        if os.name == "nt":
            raise ValueError("CRust 17 rustc tracing currently requires Linux/macOS")
        if os.environ.get("RUSTC_WRAPPER"):
            raise ValueError("existing RUSTC_WRAPPER: refuse conflicting instrumentation")
    output_exclusive(dest)
    cargo_version = compiler_version(args.cargo)
    rustc_version = compiler_version("rustc")
    data: dict = {
        "schema_version": SCHEMA, "release": "14.0", "candidate_id": args.candidate_id,
        "candidate_research": candidate_desc, "operation": args.operation,
        "repeats": args.repeats, "offline": not args.allow_network, "jobs": args.jobs,
        "build_timeout_seconds": getattr(args, "timeout", None),
        "cargo_version": cargo_version, "rustc_version": rustc_version,
        "sources": {"baseline": {"sha256": base_hash, "files": bn, "bytes": bb},
                    "candidate": {"sha256": cand_hash, "files": cn, "bytes": cb}},
        "lockfile_identical": locks[0].read_bytes() == locks[1].read_bytes(),
        "samples": [], "rustc_wrapper_trace_enabled": bool(getattr(args, "trace_rustc", False)),
        "compiler_reuse_authorized": False,
    }
    # Alternate A/B order to reduce systematic first-run bias.
    for index in range(args.repeats):
        labels = ("baseline", "candidate") if index % 2 == 0 else ("candidate", "baseline")
        for label in labels:
            source = baseline if label == "baseline" else candidate
            sample_path = dest / "runs" / f"{index + 1:02d}-{label}"
            staged = sample_path / "source"
            target = sample_path / "target"
            sample_path.mkdir(parents=True, exist_ok=False)
            shutil.copytree(source, staged, ignore=shutil.ignore_patterns(*IGNORED), symlinks=False)
            tracing = bool(getattr(args, "trace_rustc", False))
            cold = one_build(args.cargo, staged, target, args.operation, not args.allow_network, args.jobs,
                             getattr(args, "timeout", None),
                             sample_path / "rustc-traces-cold" if tracing else None)
            warm = one_build(args.cargo, staged, target, args.operation, not args.allow_network, args.jobs,
                             getattr(args, "timeout", None),
                             sample_path / "rustc-traces-warm" if tracing else None) if cold["cargo_success"] else cold
            data["samples"].append({"repeat": index + 1, "variant": label,
                                    "cold": cold, "warm": warm})
            # Persist as we go, including on build failures; no raw stdout is stored.
            (dest / "evidence.json").write_text(json.dumps(data, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
            if not cold["cargo_success"] or not warm["cargo_success"]:
                break
        if any(not s[phase]["cargo_success"] for s in data["samples"] for phase in ("cold", "warm")):
            break
    # A build failure might leave only one variant; report it, never claim success.
    try:
        summary = compare_runs(data, min_repeats=args.min_repeats,
                               speed_target_pct=args.min_speed_gain,
                               disk_max_regression_pct=args.max_regression)
    except ValueError:
        summary = {"verdict": "BUILD_FAILURE", "reason": "an incomplete experiment; inspect toolchain setup and Cargo.lock",
                   "reuse_authorized": False, "correctness_proven": False}
    (dest / "summary.json").write_text(json.dumps(summary, indent=2) + "\n", encoding="utf-8")
    (dest / "report.md").write_text(render_markdown(data, summary), encoding="utf-8")
    return summary


def build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(description="CRust 14: read-only Cargo compilation A/B research lab")
    commands = parser.add_subparsers(dest="command", required=True)
    p = commands.add_parser("bench", help="stage trusted projects and compare independent cold/warm Cargo builds")
    p.add_argument("--baseline", type=Path, required=True)
    p.add_argument("--candidate", type=Path, required=True)
    p.add_argument("--output", type=Path, required=True, help="must be a new directory outside both projects")
    p.add_argument("--candidate-id", help="ID from research/compiler_surgery_catalog.json")
    p.add_argument("--repeats", type=int, default=3)
    p.add_argument("--timeout", type=int, default=None, help="per-Cargo-build timeout in seconds (CRust 16.0)")
    p.add_argument("--min-repeats", type=int, default=3)
    p.add_argument("--operation", choices=("check", "build", "test"), default="build")
    p.add_argument("--cargo", default="cargo", help="Cargo executable; only run trusted executables")
    p.add_argument("--trace-rustc", action="store_true", help="CRust 17: real rustc invocation evidence (Linux/macOS)")
    p.add_argument("--jobs", type=int)
    p.add_argument("--allow-network", action="store_true", help="Cargo offline by default")
    p.add_argument("--allow-lockfile-difference", action="store_true")
    p.add_argument("--max-source-gib", type=float, default=5.0)
    p.add_argument("--min-speed-gain", type=float, default=5.0)
    p.add_argument("--max-regression", type=float, default=5.0)
    p2 = commands.add_parser("compare", help="re-assess an existing evidence file without building anything")
    p2.add_argument("--evidence", type=Path, required=True)
    p2.add_argument("--min-repeats", type=int, default=3)
    p2.add_argument("--min-speed-gain", type=float, default=5.0)
    p2.add_argument("--max-regression", type=float, default=5.0)
    p2.add_argument("--json", action="store_true")
    return parser


def main(argv: list[str] | None = None) -> int:
    args = build_parser().parse_args(argv)
    try:
        for field in ("min_repeats",):
            if getattr(args, field) < 1:
                raise ValueError("min-repeats must be positive")
        if args.min_speed_gain < 0 or args.max_regression < 0:
            raise ValueError("thresholds must be nonnegative")
        if args.command == "bench":
            result = run_benchmark(args)
            print(f"{result['verdict']}: {result['reason']}")
            print(f"Evidence written under {args.output}")
            return 0 if result["verdict"] != "BUILD_FAILURE" else 2
        data = json.loads(args.evidence.read_text(encoding="utf-8"))
        if data.get("schema_version") != SCHEMA:
            raise ValueError("unsupported benchmark evidence schema")
        result = compare_runs(data, min_repeats=args.min_repeats,
                              speed_target_pct=args.min_speed_gain,
                              disk_max_regression_pct=args.max_regression)
        if args.json:
            print(json.dumps(result, indent=2))
        else:
            print(render_markdown(data, result))
        return 0 if result["verdict"] != "BUILD_FAILURE" else 2
    except (ValueError, FileNotFoundError, FileExistsError, OSError, json.JSONDecodeError) as e:
        print(f"CRust benchmark error: {e}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    sys.exit(main())
