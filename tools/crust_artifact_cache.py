#!/usr/bin/env python3
"""CRust 22: opt-in, immutable, content-addressed *research* artifact store.

This is NOT a rustc or Cargo cache plugin. A caller supplies the complete
compilation-context manifest; CRust cannot prove that the claimed inputs are
complete or that a cached artifact is safe to execute/link. Remote imports
require an independently known SHA-256, not one obtained from the download URL.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import os
import subprocess
import urllib.error
from pathlib import Path
import re
import sys
import tempfile
from typing import Any

CHUNK = 1024 * 1024
HEX = re.compile(r"^[0-9a-f]{64}$")
CONTEXT_FIELDS = frozenset({
    'schema_version', 'crate', 'rustc_version', 'target', 'profile',
    'features', 'source_sha256', 'dependencies_sha256', 'rustflags_sha256'
})
HASH_FIELDS = ('source_sha256', 'dependencies_sha256', 'rustflags_sha256')


class CacheError(ValueError):
    pass


def canonical_json(data: Any) -> bytes:
    return json.dumps(data, sort_keys=True, separators=(',', ':'), ensure_ascii=True, allow_nan=False).encode('ascii')


def sha256_bytes(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def _validate_context(data: Any) -> dict:
    if not isinstance(data, dict) or set(data) != CONTEXT_FIELDS or type(data.get('schema_version')) is not int or data['schema_version'] != 1:
        raise CacheError('Context must have precisely the documented v1 fields')
    for key in CONTEXT_FIELDS - {'schema_version'}:
        if not isinstance(data[key], str) or not data[key] or len(data[key]) > 4096:
            raise CacheError(f'Missing/invalid context field: {key}')
    for key in HASH_FIELDS:
        if not HEX.fullmatch(data[key]):
            raise CacheError(f'Expected lowercase SHA-256 in context.{key}')
    return data


def read_context(file: Path) -> dict:
    if file.is_symlink() or not file.is_file():
        raise CacheError('Context must be a regular, non-symlink JSON file')
    if file.stat().st_size > 64 * 1024:
        raise CacheError('Context JSON too large')
    try:
        data = json.loads(file.read_text(encoding='utf-8'))
    except (ValueError, UnicodeError) as exc:
        raise CacheError(f'Invalid context JSON: {exc}') from exc
    return _validate_context(data)


def context_id(context: dict) -> str:
    return sha256_bytes(canonical_json(_validate_context(context)))


def _regular_file(path: Path) -> bool:
    return path.is_file() and not path.is_symlink()


def _file_hash(path: Path, limit: int | None = None) -> tuple[str, int]:
    if not _regular_file(path):
        raise CacheError(f'Not a regular non-symlink file: {path}')
    digest = hashlib.sha256()
    count = 0
    with path.open('rb') as stream:
        for block in iter(lambda: stream.read(CHUNK), b''):
            count += len(block)
            if limit is not None and count > limit:
                raise CacheError('Artifact exceeds maximum size')
            digest.update(block)
    return digest.hexdigest(), count


def _root(store: Path) -> Path:
    if store.is_symlink():
        raise CacheError('Cache root must not be a symlink')
    store.mkdir(mode=0o700, parents=True, exist_ok=True)
    if not store.is_dir():
        raise CacheError('Cache root is not a directory')
    for child in ('objects', 'records', 'staging'):
        directory = store / child
        if directory.is_symlink():
            raise CacheError(f'Unsafe symlink in cache: {directory}')
        directory.mkdir(mode=0o700, exist_ok=True)
        if not directory.is_dir():
            raise CacheError(f'Cache location is not directory: {directory}')
    directory = store / 'objects' / 'sha256'
    if directory.is_symlink():
        raise CacheError('Unsafe object directory symlink')
    directory.mkdir(mode=0o700, exist_ok=True)
    return store


def _object_path(store: Path, digest: str, *, create: bool = False) -> Path:
    if not HEX.fullmatch(digest):
        raise CacheError('Invalid object SHA-256')
    parent = store / 'objects' / 'sha256' / digest[:2]
    if parent.is_symlink():
        raise CacheError('Unsafe object prefix directory')
    if create:
        parent.mkdir(mode=0o700, exist_ok=True)
    if not parent.is_dir():
        raise CacheError('Object prefix not present')
    return parent / digest


def _record_path(store: Path, key: str) -> Path:
    if not HEX.fullmatch(key):
        raise CacheError('Invalid context hash')
    return store / 'records' / (key + '.json')


def _temp(directory: Path) -> Path:
    fd, name = tempfile.mkstemp(prefix='.crust-stage-', dir=directory)
    os.close(fd)
    return Path(name)


def _commit_immutable(staged: Path, destination: Path) -> bool:
    """Publish without replacing an existing entry; caller checks collisions."""
    try:
        os.link(staged, destination)
        return True
    except FileExistsError:
        return False


def put(store: Path, source: Path, context: dict, max_bytes: int = 1024**3) -> dict:
    store = _root(store)
    if not _regular_file(source):
        raise CacheError('Source must be a regular non-symlink file')
    if max_bytes < 1:
        raise CacheError('Maximum artifact size must be positive')
    staged = _temp(store / 'staging')
    try:
        before = source.stat()
        digest = hashlib.sha256()
        length = 0
        with source.open('rb') as reader, staged.open('wb') as out:
            for block in iter(lambda: reader.read(CHUNK), b''):
                length += len(block)
                if length > max_bytes:
                    raise CacheError('Artifact exceeds maximum size')
                digest.update(block)
                out.write(block)
        after = source.stat()
        if (before.st_size, before.st_mtime_ns, before.st_ino) != (after.st_size, after.st_mtime_ns, after.st_ino):
            raise CacheError('Source changed during capture; retry')
        blob = digest.hexdigest()
        dest = _object_path(store, blob, create=True)
        is_new = _commit_immutable(staged, dest)
        actual, actual_size = _file_hash(dest, max_bytes)
        if actual != blob or actual_size != length:
            raise CacheError('Object digest or size mismatch (possible cache corruption)')
        key = context_id(context)
        record = {
            'schema_version': 1, 'context_hash': key, 'context': context,
            'blob_sha256': blob, 'bytes': length,
        }
        record_data = canonical_json(record) + b'\n'
        meta = _temp(store / 'staging')
        try:
            meta.write_bytes(record_data)
            rec_path = _record_path(store, key)
            if not _commit_immutable(meta, rec_path):
                if not _regular_file(rec_path) or rec_path.read_bytes() != record_data:
                    raise CacheError('Same context has conflicting artifact; refusing overwrite')
        finally:
            meta.unlink(missing_ok=True)
        return {'context_hash': key, 'sha256': blob, 'bytes': length, 'new_blob': is_new,
                'status': 'stored', 'warning': 'Context was supplied by caller, not verified by rustc.'}
    finally:
        staged.unlink(missing_ok=True)


def _load_record(store: Path, context: dict) -> dict:
    key = context_id(context)
    path = _record_path(store, key)
    if not _regular_file(path) or path.stat().st_size > 100 * 1024:
        raise CacheError('Cache miss or unsafe record')
    try:
        rec = json.loads(path.read_text(encoding='utf-8'))
    except (UnicodeError, ValueError) as exc:
        raise CacheError('Invalid cache record') from exc
    if (not isinstance(rec, dict) or set(rec) != {'schema_version', 'context_hash', 'context', 'blob_sha256', 'bytes'}
            or type(rec.get('schema_version')) is not int or rec['schema_version'] != 1
            or rec['context_hash'] != key or rec['context'] != context
            or not isinstance(rec['blob_sha256'], str) or not HEX.fullmatch(rec['blob_sha256'])
            or type(rec['bytes']) is not int or rec['bytes'] < 0):
        raise CacheError('Malformed or mismatched cache record')
    return rec


def get(store: Path, context: dict, output: Path, max_bytes: int = 1024**3) -> dict:
    store = _root(store)
    if output.exists() or output.is_symlink():
        raise CacheError('Refusing to overwrite destination')
    if not output.parent.is_dir() or output.parent.is_symlink():
        raise CacheError('Output parent must be an existing real directory')
    rec = _load_record(store, context)
    if rec['bytes'] > max_bytes:
        raise CacheError('Artifact exceeds maximum retrieval size')
    source = _object_path(store, rec['blob_sha256'])
    staged = _temp(output.parent)
    try:
        digest = hashlib.sha256()
        count = 0
        if not _regular_file(source):
            raise CacheError('Cache object missing or symlinked')
        with source.open('rb') as reader, staged.open('wb') as writer:
            for block in iter(lambda: reader.read(CHUNK), b''):
                count += len(block)
                if count > max_bytes:
                    raise CacheError('Cache object exceeds maximum size')
                digest.update(block)
                writer.write(block)
        if digest.hexdigest() != rec['blob_sha256'] or count != rec['bytes']:
            raise CacheError('Cache object checksum/size mismatch; refused retrieval')
        if not _commit_immutable(staged, output):
            raise CacheError('Output appeared during retrieval; refusing overwrite')
        return {'status': 'retrieved', 'context_hash': rec['context_hash'],
                'sha256': rec['blob_sha256'], 'bytes': count,
                'warning': 'Verified bytes, NOT safe-to-link compiler compatibility.'}
    finally:
        staged.unlink(missing_ok=True)


def verify(store: Path) -> dict:
    store = _root(store)
    objects = {}
    base = store / 'objects' / 'sha256'
    for prefix in base.iterdir():
        if not prefix.is_dir() or prefix.is_symlink() or not re.fullmatch('[0-9a-f]{2}', prefix.name):
            raise CacheError('Unexpected object directory')
        for path in prefix.iterdir():
            if not HEX.fullmatch(path.name) or not path.name.startswith(prefix.name):
                raise CacheError('Unexpected object filename')
            digest, size = _file_hash(path)
            if digest != path.name:
                raise CacheError('Corrupt content-addressed object: ' + path.name)
            objects[path.name] = size
    records = 0
    logical_bytes = 0
    referenced = set()
    for path in (store / 'records').iterdir():
        if not re.fullmatch(r'[0-9a-f]{64}\.json', path.name) or not _regular_file(path) or path.stat().st_size > 100 * 1024:
            raise CacheError('Invalid cache record file')
        try:
            data = json.loads(path.read_text(encoding='utf-8'))
        except (ValueError, UnicodeError) as exc:
            raise CacheError('Invalid record JSON') from exc
        if not isinstance(data, dict) or not isinstance(data.get('context'), dict):
            raise CacheError('Invalid record structure')
        # Recheck the same context schema, even when a record was edited by hand.
        ctx_path = _record_path(store, context_id(data['context']))
        if ctx_path != path:
            raise CacheError('Record filename disagrees with context')
        data = _load_record(store, data['context'])
        if data['blob_sha256'] not in objects or objects[data['blob_sha256']] != data['bytes']:
            raise CacheError('Record references a missing or wrong-size object')
        records += 1
        logical_bytes += data['bytes']
        referenced.add(data['blob_sha256'])
    return {'status': 'verified', 'records': records, 'unique_blobs': len(objects),
            'referenced_blobs': len(referenced), 'unreferenced_blobs': len(objects)-len(referenced),
            'logical_bytes': logical_bytes, 'unique_bytes': sum(objects.values()),
            'potential_duplicate_bytes_saved': max(0, logical_bytes - sum(objects[k] for k in referenced)),
            'note': 'Logical bytes, not measured physical allocation. No compiler reuse is authorized.'}


def fetch(store: Path, context: dict, url: str, host: str, expected_hash: str, max_mib: int,
          timeout: int, backend: str = 'python', helper: str = '', allow_loopback_http: bool = False) -> dict:
    if not HEX.fullmatch(expected_hash):
        raise CacheError('Expected independently known lowercase SHA-256')
    if not 1 <= max_mib <= 1024 or not 1 <= timeout <= 300:
        raise CacheError('Invalid download size/time limit')
    store = _root(store)
    # Imported only on remote fetch: the compiler instrumentation remains dependency-free.
    import crust_network
    args = argparse.Namespace(url=url, allow_host=host, sha256=expected_hash, max_mib=max_mib,
                              timeout=timeout, backend=backend, helper=helper,
                              allow_loopback_http=allow_loopback_http)
    # Validate origin before any network work and never call user-supplied code.
    crust_network.approved_url(url, host, allow_loopback_http)
    with tempfile.TemporaryDirectory(prefix='crust-remote-', dir=store / 'staging') as tmp:
        received = Path(tmp) / 'received.bin'
        network_result = crust_network.transfer(args, received)
        result = put(store, received, context, max_bytes=max_mib*1024*1024)
        if result['sha256'] != expected_hash:
            raise CacheError('Imported object does not match expected hash')
        result['transfer'] = network_result
        return result


def build_parser():
    parser = argparse.ArgumentParser(description=__doc__)
    subs = parser.add_subparsers(dest='command', required=True)
    for name in ('put', 'get', 'verify', 'fetch'):
        p = subs.add_parser(name)
        p.add_argument('--store', required=True, help='CRust-owned artifact cache directory')
        if name in ('put', 'get', 'fetch'):
            p.add_argument('--context', required=True, help='Explicit full compilation context JSON')
        if name == 'put':
            p.add_argument('--file', required=True)
        elif name == 'get':
            p.add_argument('--out', required=True)
        elif name == 'fetch':
            p.add_argument('--url', required=True)
            p.add_argument('--allow-host', required=True)
            p.add_argument('--sha256', required=True)
            p.add_argument('--max-mib', type=int, default=64)
            p.add_argument('--timeout', type=int, default=30)
            p.add_argument('--backend', choices=('python', 'reqwest'), default='python')
            p.add_argument('--helper', default='experiments/crust-net-reqwest/target/release/crust-net-reqwest')
            p.add_argument('--allow-loopback-http', action='store_true')
    return parser


def main(argv=None):
    parser = build_parser()
    args = parser.parse_args(argv)
    try:
        store = Path(args.store)
        if args.command == 'verify':
            result = verify(store)
        else:
            ctx = read_context(Path(args.context))
            if args.command == 'put':
                result = put(store, Path(args.file), ctx)
            elif args.command == 'get':
                result = get(store, ctx, Path(args.out))
            else:
                result = fetch(store, ctx, args.url, args.allow_host, args.sha256,
                               args.max_mib, args.timeout, args.backend,
                               args.helper, args.allow_loopback_http)
        print(json.dumps(result, indent=2, sort_keys=True))
        return 0
    except (CacheError, OSError, ValueError, urllib.error.URLError, subprocess.TimeoutExpired) as exc:
        print(f'CRust Artifact Cache: {exc}', file=sys.stderr)
        return 2


if __name__ == '__main__':
    raise SystemExit(main())
