#!/usr/bin/env python3
"""CRust 17: real rustc invocation observability without changing compiler decisions.

When used as Cargo's RUSTC_WRAPPER, Cargo invokes this file as
`crust_rustc_trace.py /path/to/rustc ...rustc args...`. The tool forwards the
invocation unchanged, preserves its exit status, and writes minimal JSON event
records into CRUST_RUSTC_TRACE_DIR. Raw arguments, compiler output, filesystem
paths, source text and environment variables are never included in records.

The `summarize` subcommand is safe/offline. Do not execute Cargo on untrusted
source: build scripts and procedural macros can run code.
"""
from __future__ import annotations

import argparse
from collections import defaultdict
import hashlib
import json
import math
import os
from pathlib import Path
import subprocess
import sys
import time
import uuid

SCHEMA = 1
MAX_EVENT_BYTES = 16_384


def option(args: list[str], flag: str) -> str | None:
    for i, x in enumerate(args):
        if x == flag and i + 1 < len(args):
            return args[i + 1]
        if x.startswith(flag + "="):
            return x[len(flag) + 1:]
    return None


def safe_token(text: str) -> str:
    """Use a short identifier without preserving path or private crate names."""
    return hashlib.sha256(text.encode("utf-8", "surrogateescape")).hexdigest()[:16]


HEX_CHARS = frozenset("0123456789abcdef")
TOKEN_CHARS = frozenset("abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789_-.")


def codegen_options(argv: list[str]) -> dict[str, str]:
    """`-C key=value` / `-Ckey=value` options, last one wins (as rustc does)."""
    found: dict[str, str] = {}
    for i, x in enumerate(argv):
        value = argv[i + 1] if x == "-C" and i + 1 < len(argv) else x[2:] if x.startswith("-C") and len(x) > 2 else None
        if value and "=" in value:
            key, _, val = value.partition("=")
            found[key] = val
    return found


def cfg_features(argv: list[str]) -> list[str]:
    feats = []
    for i, x in enumerate(argv):
        value = argv[i + 1] if x == "--cfg" and i + 1 < len(argv) else x[6:] if x.startswith("--cfg=") else None
        if value and value.startswith("feature="):
            feats.append(value[len("feature="):].strip('"'))
    return sorted(set(feats))


def attestation(argv: list[str]) -> dict:
    """CRust 23 (A3): what Cargo decided for this unit, as hashes and short tokens only.

    ``cargo_metadata`` is Cargo's own unit hash (-C metadata: features, profile, dependencies, rustc and
    target as Cargo saw them); the features are kept only as a SHA-256 of their sorted list."""
    out: dict = {}
    cg = codegen_options(argv)
    meta = cg.get("metadata", "")
    if 0 < len(meta) <= 64 and set(meta) <= HEX_CHARS:
        out["cargo_metadata"] = meta
    level = cg.get("opt-level")
    if level and len(level) <= 4 and set(level) <= TOKEN_CHARS:
        out["opt_level"] = level
    target = option(argv, "--target")
    if target and len(target) <= 64 and set(target) <= TOKEN_CHARS:
        out["target_triple"] = target
    if option(argv, "--crate-name") is not None:
        out["features_sha256"] = hashlib.sha256(json.dumps(cfg_features(argv)).encode()).hexdigest()
    return out


def classify(argv: list[str]) -> dict:
    name = option(argv, "--crate-name")
    kind = option(argv, "--crate-type")
    # Version/configuration probes run by Cargo are not crate compilations.
    probe = name is None
    return {
        "crate_id": safe_token(name) if name else None,
        "crate_type": kind if kind and all(c.isascii() and (c.isalnum() or c in "_,-") for c in kind) and len(kind) <= 48 else None,
        "is_probe": probe,
        **attestation(argv),
    }


def save_event(trace_dir: Path, event: dict) -> None:
    if not trace_dir.is_dir() or trace_dir.is_symlink():
        raise ValueError("trace directory must be an existing, ordinary directory")
    name = uuid.uuid4().hex
    temp = trace_dir / (name + ".tmp")
    final = trace_dir / (name + ".json")
    contents = (json.dumps(event, sort_keys=True, separators=(",", ":")) + "\n").encode("utf-8")
    # Each invocation uses a distinct file to avoid concurrency and write races.
    with temp.open("xb") as stream:
        stream.write(contents)
        stream.flush()
        os.fsync(stream.fileno())
    os.replace(temp, final)


def wrapped_rustc(cmd: list[str]) -> int:
    if not cmd:
        print("CRust wrapper: missing rustc executable", file=sys.stderr)
        return 2
    trace_var = os.environ.get("CRUST_RUSTC_TRACE_DIR")
    trace_dir = Path(trace_var) if trace_var else None
    # Do not silently drop instrumentation in controlled CRust trials.
    if trace_dir is not None and (not trace_dir.is_dir() or trace_dir.is_symlink()):
        print("CRust wrapper: invalid trace directory", file=sys.stderr)
        return 2
    info = classify(cmd[1:])
    start = time.perf_counter()
    error = None
    try:
        # close_fds=False: rustc must inherit Cargo's jobserver pipe (CARGO_MAKEFLAGS --jobserver-auth=R,W);
        # Python closes inherited descriptors by default, and rustc then runs outside Cargo's job limit.
        status = subprocess.call(cmd, close_fds=False)
    except FileNotFoundError:
        status, error = 127, "rustc_not_found"
    except PermissionError:
        status, error = 126, "rustc_permission_denied"
    except OSError:
        status, error = 125, "rustc_os_error"
    # On a signal, subprocess returns a negative number. Map it to a process
    # exit code; the runner never claims this means a successful build.
    status = 128 + abs(status) if status < 0 else status
    event = {"schema_version": SCHEMA, **info,
             "elapsed_ms": round((time.perf_counter() - start) * 1000, 3),
             "exit_code": status, "success": status == 0}
    if error:
        event["error_code"] = error
    if trace_dir is not None:
        try:
            save_event(trace_dir, event)
        except (ValueError, OSError):
            print("CRust wrapper: unable to write compiler trace", file=sys.stderr)
            # Never claim successful measurement or compilation when evidence
            # collection failed. Cargo itself is not allowed to treat a failed
            # telemetry phase as a compiler success.
            return status if status else 3
    return status


def read_events(trace_dir: Path) -> list[dict]:
    if not trace_dir.is_dir() or trace_dir.is_symlink():
        raise ValueError("invalid or missing trace directory")
    result = []
    paths = sorted(trace_dir.iterdir())
    if len(paths) > 250_000:
        raise ValueError("trace contains too many compiler events")
    for p in paths:
        if p.is_symlink():
            raise ValueError("symlink in trace directory")
        if p.suffix == ".tmp":
            raise ValueError("partial compiler trace detected")
        if p.suffix != ".json":
            raise ValueError("unknown file in trace directory")
        if not p.is_file() or p.stat().st_size > MAX_EVENT_BYTES:
            raise ValueError("invalid trace event file")
        obj = json.loads(p.read_text(encoding="utf-8"))
        if not isinstance(obj, dict) or obj.get("schema_version") != SCHEMA:
            raise ValueError("unexpected trace event schema")
        if (type(obj.get("elapsed_ms")) not in (float, int)
                or not (math.isfinite(obj["elapsed_ms"]) and 0 <= obj["elapsed_ms"] < 86400000)
                or type(obj.get("exit_code")) is not int
                or type(obj.get("success")) is not bool
                or obj["success"] != (obj["exit_code"] == 0)
                or type(obj.get("is_probe")) is not bool):
            raise ValueError("malformed trace event")
        if set(obj) - {"schema_version", "crate_id", "crate_type", "is_probe",
                        "elapsed_ms", "exit_code", "success", "error_code",
                        "cargo_metadata", "features_sha256", "opt_level", "target_triple"}:
            raise ValueError("unknown trace event fields")
        # CRust 23 attestation fields: optional, hashes and short tokens only
        for key, limit, chars in (("cargo_metadata", 64, HEX_CHARS), ("features_sha256", 64, HEX_CHARS),
                                  ("opt_level", 4, TOKEN_CHARS), ("target_triple", 64, TOKEN_CHARS)):
            val = obj.get(key)
            if val is not None and (not isinstance(val, str) or not 0 < len(val) <= limit or not set(val) <= chars):
                raise ValueError(f"invalid {key}")
        kind = obj.get("crate_type")
        if kind is not None and (not isinstance(kind, str) or len(kind) > 48 or
                                 not all(c.isascii() and (c.isalnum() or c in "_,-") for c in kind)):
            raise ValueError("invalid crate type")
        identifier = obj.get("crate_id")
        if identifier is not None and (not isinstance(identifier, str) or len(identifier) != 16
                                      or any(c not in "0123456789abcdef" for c in identifier)):
            raise ValueError("invalid crate identifier")
        result.append(obj)
    return result


def summarize(trace_dir: Path) -> dict:
    events = read_events(trace_dir)
    compilations = [e for e in events if not e["is_probe"]]
    probes = [e for e in events if e["is_probe"]]
    by_crate: dict[str, list[float]] = defaultdict(list)
    for e in compilations:
        by_crate[e.get("crate_id") or "unknown"].append(e["elapsed_ms"])
    hot = sorted(
        ({"crate_id": crate_id, "invocations": len(times), "total_ms": round(sum(times), 3)}
         for crate_id, times in by_crate.items()),
        key=lambda x: (-x["total_ms"], x["crate_id"]),
    )
    return {
        "schema_version": SCHEMA,
        "real_compiler_invocation_evidence": True,
        "total_invocations": len(events),
        "crate_compilations": len(compilations),
        "compiler_probes": len(probes),
        "failed_invocations": sum(not e["success"] for e in events),
        "summed_compiler_wall_ms": round(sum(e["elapsed_ms"] for e in compilations), 3),
        "max_single_invocation_ms": max((e["elapsed_ms"] for e in compilations), default=0),
        "slowest_crates": hot[:10],
        "compiler_reuse_authorized": False,
        "correctness_proven": False,
    }


def print_summary(trace_dir: Path, json_output: bool) -> int:
    result = summarize(trace_dir)
    if json_output:
        print(json.dumps(result, indent=2))
    else:
        print(f"Compiler calls: {result['crate_compilations']}; "
              f"probes: {result['compiler_probes']}; failures: {result['failed_invocations']}")
        print(f"Summed crate compiler wall-time: {result['summed_compiler_wall_ms']} ms "
              "(overlapping calls: NOT total build duration)")
    return 0


def main(argv: list[str] | None = None) -> int:
    args = list(sys.argv[1:] if argv is None else argv)
    if args and args[0] == "summarize":
        parser = argparse.ArgumentParser(description="CRust 17 read-only compiler trace summary")
        parser.add_argument("--dir", type=Path, required=True)
        parser.add_argument("--json", action="store_true")
        sub = parser.parse_args(args[1:])
        try:
            return print_summary(sub.dir, sub.json)
        except (OSError, ValueError, json.JSONDecodeError) as exc:
            print(f"Invalid trace evidence: {type(exc).__name__}", file=sys.stderr)
            return 2
    return wrapped_rustc(args)


if __name__ == "__main__":
    raise SystemExit(main())
