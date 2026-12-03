#!/usr/bin/env python3
"""Verify CRust release file hashes against PACKAGE_SHA256.json, offline."""
from pathlib import Path
import hashlib
import json
import sys

ROOT = Path(__file__).resolve().parents[1]
MANIFEST = ROOT / 'PACKAGE_SHA256.json'


def package_release() -> str:
    """MAJOR.MINOR of the package version in Cargo.toml (no tomllib: runs on Python 3.8+)."""
    in_package = False
    for line in (ROOT / 'Cargo.toml').read_text(encoding='utf-8').splitlines():
        stripped = line.strip()
        if stripped.startswith('['):
            in_package = stripped == '[package]'
        elif in_package and stripped.startswith('version') and '=' in stripped:
            version = stripped.split('=', 1)[1].strip().strip('"')
            return '.'.join(version.split('.')[:2])
    raise ValueError('no [package] version in Cargo.toml')


def write_manifest() -> int:
    """Regenerate PACKAGE_SHA256.json for the current release (after a deliberate change)."""
    files = {}
    for path in sorted(ROOT.rglob('*')):
        if '__pycache__' in path.parts or path.suffix == '.pyc' or path.name == 'PACKAGE_SHA256.json':
            continue
        if path.is_symlink():
            raise ValueError(f'unsafe symlink: {path}')
        if path.is_file():
            files[path.relative_to(ROOT).as_posix()] = hashlib.sha256(path.read_bytes()).hexdigest()
    doc = {'algorithm': 'sha256', 'release': package_release(), 'files': files}
    MANIFEST.write_text(json.dumps(doc, indent=2, sort_keys=True) + '\n', encoding='utf-8')
    print(f'WROTE: {len(files)} files for CRust {doc["release"]}.')
    return 0


def main():
    if sys.argv[1:] == ['--write']:
        return write_manifest()
    doc = json.loads(MANIFEST.read_text(encoding='utf-8'))
    release = package_release()
    if doc.get('algorithm') != 'sha256' or doc.get('release') != release:
        raise ValueError(f"unsupported manifest format or release {doc.get('release')!r} (Cargo.toml: {release})")
    expected = doc['files']
    observed = {}
    for path in ROOT.rglob('*'):
        if '__pycache__' in path.parts or path.suffix in ('.pyc',):
            continue
        if path.is_symlink():
            raise ValueError(f'unsafe symlink: {path}')
        if not path.is_file() or path.name == 'PACKAGE_SHA256.json':
            continue
        rel = path.relative_to(ROOT).as_posix()
        observed[rel] = hashlib.sha256(path.read_bytes()).hexdigest()
    if observed.keys() != expected.keys():
        raise ValueError(f'file-list mismatch: missing={sorted(expected.keys()-observed.keys())}, '
                         f'extra={sorted(observed.keys()-expected.keys())}')
    for name in sorted(expected):
        if observed[name] != expected[name]:
            raise ValueError(f'hash mismatch: {name}')
    print(f'PASS: {len(expected)} CRust {release} files verified by SHA-256.')
    return 0


if __name__ == '__main__':
    try:
        sys.exit(main())
    except (ValueError, KeyError, OSError) as exc:
        print(f'FAIL: {exc}', file=sys.stderr)
        sys.exit(1)
