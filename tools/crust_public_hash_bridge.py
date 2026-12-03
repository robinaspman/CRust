#!/usr/bin/env python3
"""CRust 20: experimental rustc public-hash evidence bridge.

This never suppresses compilation, changes an artifact, or enables an unstable
compiler flag globally. It can ask a *trusted experimental rustc* to inspect an
already-produced metadata artifact, if that rustc supports -Zls=public_hash.

Hash evidence is *observational only*. It does NOT prove ABI/codegen compatibility,
correct Cargo integration, or safe reuse, even when two reported hashes match.
"""
from __future__ import annotations

import argparse
import hashlib
import json
from pathlib import Path
import re
import subprocess
import sys

VERSION = 20
MAX_ARTIFACT_BYTES = 512 * 1024 * 1024
MAX_OUTPUT_BYTES = 256 * 1024
MAX_RECORD_BYTES = 256 * 1024
MAX_CONTEXT_VALUE = 128
# Explicitly recognize labels; do not silently mistake crate hashes or raw file
# hashes for the experimental compiler's public interface hash.
_HASH_LINE = re.compile(
    r"^\s*(?:public(?:[_ -]api)?[_ -]hash|public[_ -]hash)\s*[:=]\s*(?:0x)?([a-fA-F0-9]{16,64})\s*$",
    re.IGNORECASE | re.MULTILINE,
)
_CONTEXT_KEYS = ("crate", "target", "profile", "features", "compiler_flags_id")


def digest(blob: bytes) -> str:
    return hashlib.sha256(blob).hexdigest()


def canonical(obj: dict) -> bytes:
    return json.dumps(obj, sort_keys=True, ensure_ascii=False,
                      separators=(",", ":"), allow_nan=False).encode("utf-8")


def parse_hash(output: str) -> tuple[str | None, str]:
    """Strictly parse the expected machine-readable line or fail closed."""
    matches = {x.lower() for x in _HASH_LINE.findall(output)}
    if len(matches) == 1:
        return next(iter(matches)), "parsed_experimental_public_hash"
    if not matches:
        return None, "no_recognized_public_hash_line"
    return None, "ambiguous_multiple_public_hashes"


def safe_artifact(path: Path) -> tuple[Path, str]:
    if path.is_symlink() or not path.is_file() or path.suffix not in (".rmeta", ".rlib"):
        raise ValueError("artifact must be a regular, non-symlink .rmeta or .rlib file")
    if path.stat().st_size > MAX_ARTIFACT_BYTES:
        raise ValueError("artifact exceeds 512 MiB inspection limit")
    # Hash file, not just its name, so reports are bound to an exact artifact.
    h = hashlib.sha256()
    with path.open("rb") as stream:
        while block := stream.read(1024 * 1024):
            h.update(block)
    return path, h.hexdigest()


def check_context(context: dict) -> dict:
    if set(context) != set(_CONTEXT_KEYS):
        raise ValueError("context requires crate, target, profile, features, compiler_flags_id")
    if not all(isinstance(v, str) and 1 <= len(v) <= MAX_CONTEXT_VALUE
               and not any(ord(ch) < 32 for ch in v) for v in context.values()):
        raise ValueError("invalid or missing caller-declared compilation context")
    return context


def build_record(*, artifact_digest: str, compiler_version: str,
                 inspection_output: str, inspection_rc: int, context: dict) -> dict:
    context = check_context(context)
    if len(inspection_output.encode("utf-8")) > MAX_OUTPUT_BYTES:
        raise ValueError("compiler inspection output too large")
    raw_hash, parse_status = parse_hash(inspection_output) if inspection_rc == 0 else (None, "compiler_inspection_failed")
    doc = {
        "schema_version": VERSION,
        "kind": "experimental_rustc_public_hash_observation",
        "compiler_version_sha256": digest(compiler_version.encode("utf-8")),
        "compiler_version_label": compiler_version.splitlines()[0][:120] if compiler_version else "unavailable",
        "artifact_sha256": artifact_digest,
        "compiler_output_sha256": digest(inspection_output.encode("utf-8")),
        "compiler_inspection_exit_code": inspection_rc,
        "parse_status": parse_status,
        "public_hash": raw_hash,
        "context": context,
        "context_is_caller_attested": True,
        "compiler_provenance_authenticated": False,
        "upstream_feature_stable": False,
        "recompilation_reuse_authorized": False,
        "warning": "Experimental observation only. Cargo and rustc must jointly prove safe reuse.",
    }
    doc["record_sha256"] = digest(canonical(doc))
    return doc


def verify_record(obj: dict) -> None:
    if not isinstance(obj, dict) or obj.get("schema_version") != VERSION:
        raise ValueError("unsupported public-hash evidence schema")
    if obj.get("kind") != "experimental_rustc_public_hash_observation":
        raise ValueError("invalid record kind")
    if obj.get("recompilation_reuse_authorized") is not False:
        raise ValueError("record cannot authorize recompilation reuse")
    if obj.get("compiler_provenance_authenticated") is not False:
        raise ValueError("unsupported compiler provenance claim")
    check_context(obj.get("context", {}))
    for key in ("compiler_version_sha256", "artifact_sha256", "compiler_output_sha256"):
        value = obj.get(key)
        if not isinstance(value, str) or re.fullmatch(r"[0-9a-f]{64}", value) is None:
            raise ValueError("invalid SHA-256 evidence: " + key)
    value = obj.get("public_hash")
    status = obj.get("parse_status")
    if status == "parsed_experimental_public_hash":
        if not isinstance(value, str) or re.fullmatch(r"[a-f0-9]{16,64}", value) is None:
            raise ValueError("parsed hash is invalid")
    elif value is not None:
        raise ValueError("non-parsed evidence contains a purported hash")
    stored = obj.get("record_sha256")
    without = {k: v for k, v in obj.items() if k != "record_sha256"}
    if stored != digest(canonical(without)):
        raise ValueError("evidence JSON has been modified since recording")


def compare_records(before: dict, after: dict) -> dict:
    verify_record(before)
    verify_record(after)
    toolchain_match = (before["compiler_version_sha256"] == after["compiler_version_sha256"])
    context_match = before["context"] == after["context"]
    both_parsed = (before["parse_status"] == after["parse_status"] == "parsed_experimental_public_hash")
    if not (toolchain_match and context_match):
        finding = "INCOMPARABLE_BUILD_CONTEXT"
    elif not both_parsed:
        finding = "NO_COMPARABLE_COMPILER_HASH"
    elif before["public_hash"] == after["public_hash"]:
        finding = "MATCHING_EXPERIMENTAL_COMPILER_HASH"
    else:
        finding = "CHANGED_EXPERIMENTAL_COMPILER_HASH"
    return {
        "schema_version": VERSION,
        "kind": "crust_public_hash_comparison",
        "finding": finding,
        "compiler_versions_match": toolchain_match,
        "caller_attested_context_matches": context_match,
        "both_hashes_parsed": both_parsed,
        "before_record_sha256": before["record_sha256"],
        "after_record_sha256": after["record_sha256"],
        "before_artifact_sha256": before["artifact_sha256"],
        "after_artifact_sha256": after["artifact_sha256"],
        "artifact_bytes_identical": before["artifact_sha256"] == after["artifact_sha256"],
        "compiler_provenance_authenticated": False,
        "recompilation_reuse_authorized": False,
        "note": "An experimental public hash is not an ABI guarantee or a safe Cargo cache-reuse decision.",
    }


def read_record(path: Path) -> dict:
    if path.is_symlink() or not path.is_file() or path.stat().st_size > MAX_RECORD_BYTES:
        raise ValueError("record must be a non-symlink JSON file <=256 KiB")
    data = json.loads(path.read_text(encoding="utf-8"))
    verify_record(data)
    return data


def save_new(path: Path, doc: dict) -> None:
    if path.is_symlink():
        raise ValueError("refusing to write through symlink")
    with path.open("x", encoding="utf-8") as file:
        file.write(json.dumps(doc, indent=2, sort_keys=True, ensure_ascii=False) + "\n")


def run_compiler(args: list[str], timeout: int) -> subprocess.CompletedProcess:
    return subprocess.run(args, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                          timeout=timeout, check=False)


def decode(output: bytes) -> str:
    return output[:MAX_OUTPUT_BYTES + 1].decode("utf-8", errors="replace")


def run_probe(compiler: str, timeout: int) -> dict:
    try:
        ver = run_compiler([compiler, "--version", "--verbose"], timeout)
        flags = run_compiler([compiler, "-Z", "help"], timeout)
        if len(flags.stdout) + len(flags.stderr) > MAX_OUTPUT_BYTES:
            raise ValueError("compiler output exceeds limit")
        flag_text = decode(flags.stdout + flags.stderr)
        return {
            "compiler_usable": ver.returncode == 0,
            "compiler_version_sha256": digest(ver.stdout) if ver.returncode == 0 else None,
            "experimental_flag_advertised": flags.returncode == 0 and bool(re.search(r"\bpublic-api-hash\b", flag_text)),
            "public_hash_metadata_listing_advertised": flags.returncode == 0 and bool(re.search(r"\bls\b", flag_text)),
            "recompilation_reuse_authorized": False,
            "note": "Flag listing is informational, not proof of usable RDR support.",
        }
    except (OSError, subprocess.TimeoutExpired, ValueError) as exc:
        return {"compiler_usable": False, "error": type(exc).__name__,
                "recompilation_reuse_authorized": False}


def collect(artifact: Path, *, compiler: str, timeout: int, context: dict) -> dict:
    path, artifact_hash = safe_artifact(artifact)
    version = run_compiler([compiler, "--version", "--verbose"], timeout)
    if version.returncode != 0:
        raise ValueError("compiler --version failed")
    if len(version.stdout) + len(version.stderr) > MAX_OUTPUT_BYTES:
        raise ValueError("compiler version output too large")
    # -Zls=public_hash is tracked as a proposed/experimental rustc introspection
    # command. It may not exist on stable or upstream nightly: treat that as
    # unsupported and RECORD it, never silently assume a hash.
    result = run_compiler([compiler, "-Z", "ls=public_hash", str(path.resolve())], timeout)
    raw = result.stdout + result.stderr
    if len(raw) > MAX_OUTPUT_BYTES:
        raise ValueError("compiler inspection output too large")
    return build_record(artifact_digest=artifact_hash,
                        compiler_version=decode(version.stdout),
                        inspection_output=decode(raw),
                        inspection_rc=result.returncode, context=context)


def markdown(doc: dict) -> str:
    return "\n".join([
        "# CRust 20.0 — Experimental rustc Public Hash Bridge", "",
        f"**Finding:** `{doc['finding']}`", "",
        f"- Same rustc version: **{doc['compiler_versions_match']}**",
        f"- Same caller-attested build context: **{doc['caller_attested_context_matches']}**",
        f"- Both experimental hashes extracted: **{doc['both_hashes_parsed']}**",
        f"- Artifact contents byte-identical: **{doc['artifact_bytes_identical']}**", "",
        "**No compilation reuse is authorized.** The experimental API and upstream Cargo integration are not yet a safe production cache contract.", "",
    ])


def cli(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="command", required=True)
    probe = sub.add_parser("probe", help="Safe compiler capability discovery")
    probe.add_argument("--rustc", default="rustc")
    probe.add_argument("--timeout", type=int, default=15)
    collect_cmd = sub.add_parser("collect", help="Opt-in experiment on an existing, trusted .rmeta/.rlib")
    collect_cmd.add_argument("--rustc", default="rustc")
    collect_cmd.add_argument("--artifact", required=True, type=Path)
    collect_cmd.add_argument("--output", required=True, type=Path)
    collect_cmd.add_argument("--crate", required=True)
    collect_cmd.add_argument("--target", required=True)
    collect_cmd.add_argument("--profile", required=True)
    collect_cmd.add_argument("--features", required=True, help="Caller-known feature set identifier")
    collect_cmd.add_argument("--compiler-flags-id", required=True, help="Caller-known rustc flags fingerprint")
    collect_cmd.add_argument("--timeout", type=int, default=15)
    collect_cmd.add_argument("--trust-artifact-and-compiler", action="store_true", required=True)
    comp = sub.add_parser("compare", help="Compare two evidence JSON files, never make cache decisions")
    comp.add_argument("--before", type=Path, required=True)
    comp.add_argument("--after", type=Path, required=True)
    comp.add_argument("--output", type=Path, required=True)
    check = sub.add_parser("verify", help="Check one evidence JSON record integrity")
    check.add_argument("--record", type=Path, required=True)
    args = parser.parse_args(argv)
    try:
        if hasattr(args, "timeout") and not (1 <= args.timeout <= 120):
            raise ValueError("timeout must be between 1 and 120 seconds")
        if args.command == "probe":
            result = run_probe(args.rustc, args.timeout)
        elif args.command == "collect":
            context = check_context({"crate": args.crate, "target": args.target,
                "profile": args.profile, "features": args.features,
                "compiler_flags_id": args.compiler_flags_id})
            record = collect(args.artifact, compiler=args.rustc, timeout=args.timeout,
                             context=context)
            save_new(args.output, record)
            result = {"record_written": True, "parse_status": record["parse_status"],
                      "path": str(args.output), "recompilation_reuse_authorized": False}
        elif args.command == "compare":
            record = compare_records(read_record(args.before), read_record(args.after))
            # Refuse any existing output directory to avoid contaminating evidence.
            args.output.mkdir(mode=0o700, parents=False, exist_ok=False)
            save_new(args.output / "comparison.json", record)
            with (args.output / "comparison.md").open("x", encoding="utf-8") as dest:
                dest.write(markdown(record))
            result = record
        else:
            read_record(args.record)
            result = {"record_integrity": "pass", "compiler_provenance_authenticated": False,
                      "recompilation_reuse_authorized": False}
    except (OSError, ValueError, json.JSONDecodeError, subprocess.TimeoutExpired) as exc:
        print(json.dumps({"status": "error", "error_type": type(exc).__name__,
                          "message": str(exc)[:300], "recompilation_reuse_authorized": False}), file=sys.stderr)
        return 2
    print(json.dumps(result, indent=2, sort_keys=True))
    return 0


if __name__ == "__main__":
    raise SystemExit(cli())
