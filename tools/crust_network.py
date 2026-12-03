#!/usr/bin/env python3
"""CRust Network 21: opt-in, SHA-256-pinned, bounded HTTP download experiments.

Safe by default: HTTPS, explicit host approval, no redirect, no overwrite,
no arbitrary URL credentials. The optional reqwest helper uses the same contract.
This is a research utility, NOT a Cargo transport replacement or remote cache.
"""
from __future__ import annotations

import argparse
import hashlib
import ipaddress
import json
from pathlib import Path
import re
import statistics
import subprocess
import sys
import time
import urllib.error
import urllib.parse
import urllib.request

HEX = re.compile(r"^[0-9a-fA-F]{64}$")
CHUNK = 64 * 1024


class NetworkError(ValueError):
    pass


class NoRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, req, fp, code, msg, headers, newurl):
        raise NetworkError("Redirects disabled: source identity must stay fixed")


def approved_url(url: str, host: str, allow_loopback_http: bool = False) -> str:
    parts = urllib.parse.urlsplit(url)
    host = host.strip().lower().rstrip('.')
    if not host or parts.username is not None or parts.password is not None or parts.fragment:
        raise NetworkError("Host approval required; URLs cannot contain credentials or fragments")
    if not parts.hostname or parts.hostname.lower().rstrip('.') != host:
        raise NetworkError("URL hostname does not match --allow-host")
    if parts.scheme == 'https':
        pass
    elif parts.scheme == 'http' and allow_loopback_http and host in ('127.0.0.1', '::1'):
        pass
    else:
        raise NetworkError("HTTPS required (loopback HTTP allowed only for explicit tests)")
    if parts.port is not None and not 1 <= parts.port <= 65535:
        raise NetworkError("Invalid port")
    try:
        ip = ipaddress.ip_address(host)
    except ValueError:
        ip = None
    if ip and (ip.is_private or ip.is_loopback or ip.is_link_local or ip.is_multicast or ip.is_reserved):
        if not (parts.scheme == 'http' and allow_loopback_http and ip.is_loopback):
            raise NetworkError("Non-public IP endpoints are disabled")
    # Host allowlists are not DNS-rebinding protection; use with trusted endpoints.
    return host


def _target(path: Path) -> None:
    if path.exists() or path.is_symlink():
        raise NetworkError(f"Refusing to overwrite destination: {path}")
    if not path.parent.is_dir():
        raise NetworkError("Destination parent directory must already exist")


def python_fetch(url: str, output: Path, sha256: str, max_bytes: int, timeout: int) -> dict:
    _target(output)
    opener = urllib.request.build_opener(NoRedirect(), urllib.request.ProxyHandler({}))
    request = urllib.request.Request(url, headers={'User-Agent': 'CRust-Network/21.0', 'Accept-Encoding': 'identity'})
    digest = hashlib.sha256()
    count = 0
    start = time.monotonic()
    created = False
    try:
        with opener.open(request, timeout=timeout) as response:
            if response.status != 200:
                raise NetworkError(f"HTTP status {response.status}, expected 200")
            length = response.headers.get('Content-Length')
            if length and int(length) > max_bytes:
                raise NetworkError("Content-Length exceeds configured limit")
            with output.open('xb') as file:
                created = True
                while True:
                    block = response.read(CHUNK)
                    if not block:
                        break
                    count += len(block)
                    if count > max_bytes:
                        raise NetworkError("Streaming response exceeds configured limit")
                    digest.update(block)
                    file.write(block)
        actual = digest.hexdigest()
        if actual != sha256.lower():
            raise NetworkError("SHA-256 mismatch; downloaded bytes discarded")
        return {'backend': 'python', 'sha256': actual, 'bytes': count, 'elapsed_ms': round((time.monotonic()-start)*1000, 3), 'verified': True}
    except Exception:
        if created:
            output.unlink(missing_ok=True)
        raise


def rust_fetch(url: str, output: Path, sha256: str, max_bytes: int, timeout: int, helper: Path, host: str, allow_loopback_http: bool = False) -> dict:
    _target(output)
    if not helper.is_file():
        raise NetworkError(f"Rust reqwest helper not found: {helper}; build the optional crate first")
    argv = [str(helper.resolve()), '--url', url, '--out', str(output.resolve()), '--sha256', sha256.lower(),
            '--max-bytes', str(max_bytes), '--timeout-seconds', str(timeout), '--allow-host', host]
    if allow_loopback_http:
        argv.append('--allow-loopback-http')
    started = time.monotonic()
    try:
        proc = subprocess.run(argv, capture_output=True, text=True, timeout=timeout + 10, check=False)
        if proc.returncode != 0:
            raise NetworkError(f"reqwest helper failed (exit {proc.returncode}): {proc.stderr.strip()[:240]}")
        result = json.loads(proc.stdout)
        if not isinstance(result, dict) or result.get('sha256') != sha256.lower() or result.get('verified') is not True:
            raise NetworkError("reqwest helper returned invalid verification record")
        if not output.is_file() or output.stat().st_size > max_bytes:
            raise NetworkError("Output missing or over size budget")
        # Never trust a subprocess's claim of verification without verifying bytes locally.
        h = hashlib.sha256()
        size = 0
        with output.open('rb') as stream:
            for block in iter(lambda: stream.read(CHUNK), b''):
                size += len(block)
                if size > max_bytes:
                    raise NetworkError("Output exceeds configured limit")
                h.update(block)
        if h.hexdigest() != sha256.lower():
            raise NetworkError("Output verification failed")
        return {'backend': 'reqwest', 'sha256': h.hexdigest(), 'bytes': size,
                'elapsed_ms': round((time.monotonic()-started)*1000, 3), 'verified': True}
    except Exception:
        output.unlink(missing_ok=True)
        raise


def transfer(args, output: Path) -> dict:
    if not HEX.fullmatch(args.sha256):
        raise NetworkError("--sha256 must be 64 hexadecimal characters")
    if not 1 <= args.max_mib <= 1024:
        raise NetworkError("--max-mib must be between 1 and 1024")
    if not 1 <= args.timeout <= 300:
        raise NetworkError("--timeout must be between 1 and 300 seconds")
    host = approved_url(args.url, args.allow_host, args.allow_loopback_http)
    if args.backend == 'python':
        result = python_fetch(args.url, output, args.sha256, args.max_mib * 1024*1024, args.timeout)
    else:
        result = rust_fetch(args.url, output, args.sha256, args.max_mib * 1024*1024,
                            args.timeout, Path(args.helper), host, args.allow_loopback_http)
    result['hostname'] = host
    result['transport'] = args.backend
    return result


def main(argv=None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest='command', required=True)
    for name in ('fetch', 'bench'):
        p = sub.add_parser(name)
        p.add_argument('--url', required=True)
        p.add_argument('--allow-host', required=True, help='Exact expected download hostname')
        p.add_argument('--sha256', required=True, help='Expected SHA-256 of download')
        p.add_argument('--backend', choices=['python', 'reqwest'], default='python')
        p.add_argument('--helper', default='experiments/crust-net-reqwest/target/release/crust-net-reqwest')
        p.add_argument('--max-mib', type=int, default=64)
        p.add_argument('--timeout', type=int, default=30)
        p.add_argument('--allow-loopback-http', action='store_true', help='Testing only: permit 127.0.0.1/::1 HTTP')
    sub.choices['fetch'].add_argument('--out', required=True)
    sub.choices['bench'].add_argument('--output', required=True, help='New results directory')
    sub.choices['bench'].add_argument('--runs', type=int, default=3)
    args = parser.parse_args(argv)
    try:
        if args.command == 'fetch':
            result = transfer(args, Path(args.out))
            print(json.dumps(result, indent=2, sort_keys=True))
        else:
            root = Path(args.output)
            if root.exists() or root.is_symlink():
                raise NetworkError('Benchmark output directory must not exist')
            if not (2 <= args.runs <= 30):
                raise NetworkError('Use 2 to 30 benchmark runs')
            root.mkdir(parents=True)
            values = []
            try:
                for i in range(args.runs):
                    result = transfer(args, root / f'payload-{i+1:02d}.bin')
                    result['run'] = i + 1
                    values.append(result)
                record = {'schema_version': 1, 'experiment': 'single-backend-download',
                          'backend': args.backend, 'samples': values,
                          'median_ms': round(statistics.median(r['elapsed_ms'] for r in values), 3),
                          'verified_runs': len(values),
                          'interpretation': 'Measurements only; no claimed improvement or fair backend comparison.'}
                (root / 'report.json').write_text(json.dumps(record, indent=2) + '\n')
                print(json.dumps(record, indent=2))
            except Exception:
                # Preserve raw artifacts for troubleshooting but mark incomplete.
                (root / 'INCOMPLETE.txt').write_text('Benchmark incomplete. No valid performance conclusion.\n')
                raise
        return 0
    except (NetworkError, urllib.error.URLError, OSError, subprocess.TimeoutExpired, ValueError) as exc:
        print(f'CRust Network: {exc}', file=sys.stderr)
        return 2


if __name__ == '__main__':
    sys.exit(main())
