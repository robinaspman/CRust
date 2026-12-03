"""Offline unit and smoke tests; no GitHub access required."""
import io
import json
from pathlib import Path
import stat
import subprocess
import sys
import tempfile
import unittest
import zipfile
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import crust_mit_fetch as f

MIT = """MIT License
Copyright (c) 2026 Example Authors
Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the \"Software\"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:
The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.
THE SOFTWARE IS PROVIDED \"AS IS\", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY.
"""
APACHE = "Apache License Version 2.0 January 2004"


def make_zip(path, contents=None, *, symlink=False):
    with zipfile.ZipFile(path, 'w', compression=zipfile.ZIP_DEFLATED) as z:
        for name, content in (contents or {
            'demo-123/LICENSE-MIT': MIT,
            'demo-123/src/lib.rs': 'pub fn hi() {}',
        }).items():
            z.writestr(name, content)
        if symlink:
            link = zipfile.ZipInfo('demo-123/link')
            link.create_system = 3
            link.external_attr = (stat.S_IFLNK | 0o777) << 16
            z.writestr(link, '../../etc/passwd')


class MITFetcherTests(unittest.TestCase):
    def test_license_detection(self):
        self.assertTrue(f.is_mit_text(MIT))
        self.assertFalse(f.is_mit_text(APACHE))
        self.assertFalse(f.is_mit_text('MIT'))

    def test_license_candidate_paths(self):
        from pathlib import PurePosixPath
        for name in ['LICENSE', 'LICENSE-MIT', 'LICENSE-MIT.txt', 'LICENSES/MIT.txt', 'MIT.md']:
            self.assertTrue(f.candidate_license(PurePosixPath(name)), name)
        for name in ['LICENSE-APACHE', 'vendor/LICENSE-MIT', 'LICENSES/GPL.txt']:
            self.assertFalse(f.candidate_license(PurePosixPath(name)), name)

    def test_repo_validation(self):
        self.assertEqual(f.valid_repo('tokio-rs/tracing'), 'tokio-rs/tracing')
        for bad in ['https://github.com/x/y', '../evil', 'a/../../b', 'owner/repo/a', '', 'foo']:
            with self.assertRaises(ValueError):
                f.valid_repo(bad)

    def test_curated_groups(self):
        catalog = f.load_catalog(f.ROOT / 'catalog.json')
        self.assertGreaterEqual(len(catalog), 15)
        chosen = f.choose_projects(catalog, ['core'], False, ['other/sample'])
        self.assertTrue(any(x['repo'] == 'other/sample' for x in chosen))
        self.assertFalse(any(x['group'] == 'benchmark' for x in chosen))
        self.assertEqual(len(f.choose_projects(catalog, [], True, [])), len(catalog))

    def test_mit_archive(self):
        with tempfile.TemporaryDirectory() as d:
            path = Path(d) / 'source.zip'
            make_zip(path)
            root, name, data = f.inspect_archive(path, 'MIT')
            self.assertEqual(root, 'demo-123')
            self.assertEqual(name, 'LICENSE-MIT')
            self.assertEqual(data.decode(), MIT)

    def test_dual_license(self):
        with tempfile.TemporaryDirectory() as d:
            path = Path(d) / 'source.zip'
            make_zip(path, {'demo-123/LICENSE-MIT': MIT, 'demo-123/LICENSE-APACHE': APACHE})
            self.assertEqual(f.inspect_archive(path, 'NOASSERTION')[1], 'LICENSE-MIT')

    def test_reuse_license_layout(self):
        with tempfile.TemporaryDirectory() as d:
            path = Path(d) / 'source.zip'
            make_zip(path, {'demo-123/LICENSES/MIT.txt': MIT})
            self.assertEqual(f.inspect_archive(path, 'NOASSERTION')[1], 'LICENSES/MIT.txt')

    def test_refuse_nonmit(self):
        with tempfile.TemporaryDirectory() as d:
            path = Path(d) / 'source.zip'
            make_zip(path, {'demo-123/LICENSE': APACHE})
            with self.assertRaisesRegex(ValueError, 'No valid root MIT'):
                f.inspect_archive(path, 'NOASSERTION')

    def test_refuse_declared_apache_with_mit_file(self):
        with tempfile.TemporaryDirectory() as d:
            path = Path(d) / 'source.zip'
            make_zip(path)
            with self.assertRaisesRegex(ValueError, 'non-MIT'):
                f.inspect_archive(path, 'Apache-2.0')

    def test_extract_sanitizes(self):
        with tempfile.TemporaryDirectory() as d:
            root = Path(d)
            path = root / 'source.zip'
            make_zip(path)
            dest = root / 'src'
            f.safe_extract(path, dest, 'demo-123')
            self.assertEqual((dest / 'src/lib.rs').read_text(), 'pub fn hi() {}')
            self.assertTrue((dest / 'LICENSE-MIT').exists())
            with self.assertRaises(FileExistsError):
                f.safe_extract(path, dest, 'demo-123')

    def test_refuse_path_traversal(self):
        with tempfile.TemporaryDirectory() as d:
            root = Path(d)
            path = root / 'source.zip'
            make_zip(path, {'demo-123/LICENSE-MIT': MIT, 'demo-123/../evil': 'x'})
            with self.assertRaisesRegex(ValueError, 'Unsafe'):
                f.safe_extract(path, root / 'src', 'demo-123')
            self.assertFalse((root / 'evil').exists())

    def test_refuse_windows_path_traversal(self):
        with tempfile.TemporaryDirectory() as d:
            root = Path(d)
            path = root / 'source.zip'
            make_zip(path, {'demo-123/LICENSE-MIT': MIT, r'demo-123/src\..\..\evil': 'x'})
            with self.assertRaisesRegex(ValueError, 'Unsafe'):
                f.safe_extract(path, root / 'src', 'demo-123')
            self.assertFalse((root / 'src').exists())

    def test_refuse_archive_symlink(self):
        with tempfile.TemporaryDirectory() as d:
            root = Path(d)
            path = root / 'source.zip'
            make_zip(path, symlink=True)
            with self.assertRaisesRegex(ValueError, 'symlink'):
                f.safe_extract(path, root / 'src', 'demo-123')
            self.assertFalse((root / 'src').exists())

    def test_hash_and_manifest(self):
        with tempfile.TemporaryDirectory() as d:
            p = Path(d)
            file = p / 'one.txt'
            file.write_bytes(b'abc')
            self.assertEqual(f.sha256(file), 'ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad')
            f.write_manifest(p, [], [])
            self.assertEqual(json.loads((p / 'source-manifest.json').read_text())['downloaded'], [])
            self.assertIn('Third-party MIT', (p / 'ATTRIBUTIONS.md').read_text())

    def test_cli_dry_run_no_network(self):
        script = f.ROOT / 'crust_mit_fetch.py'
        completed = subprocess.run([sys.executable, str(script), '--all', '--dry-run'], capture_output=True, text=True, timeout=10)
        self.assertEqual(completed.returncode, 0, completed.stderr)
        self.assertIn('rust-lang/cargo', completed.stdout)

    def test_end_to_end_offline_with_stubbed_github(self):
        with tempfile.TemporaryDirectory() as d:
            root = Path(d)
            fixture = root / 'fixture.zip'
            make_zip(fixture)
            cat = root / 'catalog.json'
            cat.write_text(json.dumps({'schema_version': 1, 'projects': [{'repo': 'example/demo', 'group': 'core', 'use': 'test', 'mode': 'research-only'}]}))
            argv = ['--catalog', str(cat), '--output', str(root / 'result'), '--extract']
            def fake_download(url, dest, limit):
                dest.write_bytes(fixture.read_bytes())
            with mock.patch.object(f, 'github_commit', return_value=('a' * 40, 'main', 'MIT')):
                with mock.patch.object(f, 'download_zip', side_effect=fake_download):
                    result = f.main(argv)
            self.assertEqual(result, 0)
            output = root / 'result'
            meta = json.loads((output / 'source-manifest.json').read_text())
            self.assertEqual(len(meta['downloaded']), 1)
            self.assertEqual(meta['downloaded'][0]['commit'], 'a' * 40)
            self.assertEqual((output / ('sources/example__demo__' + 'a'*12) / 'src/lib.rs').read_text(), 'pub fn hi() {}')
            self.assertTrue((output / ('licenses/example__demo__' + 'a'*12 + '__MIT.txt')).exists())


    def test_no_token_redirect_to_unknown_domain(self):
        import urllib.request
        guard = f.GitHubAPIRedirectGuard()
        req = urllib.request.Request('https://api.github.com/repos/example/demo',
                                     headers={'Authorization': 'Bearer secret'})
        with self.assertRaisesRegex(ValueError, 'redirect'):
            guard.redirect_request(req, None, 302, 'Found', {},
                                   'https://evil.example/steal-token')
        with self.assertRaisesRegex(ValueError, 'api.github.com'):
            f.get_json('https://evil.example/repos/a/b', 'secret')

    def test_mit_and_restrictive_spdx_is_not_mit_only(self):
        with tempfile.TemporaryDirectory() as d:
            path = Path(d) / 'source.zip'
            make_zip(path)
            with self.assertRaisesRegex(ValueError, 'non-MIT-only-option'):
                f.inspect_archive(path, 'MIT AND GPL-3.0-only')
            self.assertEqual(f.inspect_archive(path, 'MIT OR Apache-2.0')[1], 'LICENSE-MIT')

    def test_archive_rejects_traversal_even_without_extract(self):
        with tempfile.TemporaryDirectory() as d:
            path = Path(d) / 'bad.zip'
            make_zip(path, {'demo-123/LICENSE-MIT': MIT, 'demo-123/../evil': 'bad'})
            with self.assertRaisesRegex(ValueError, 'Unsafe'):
                f.inspect_archive(path, 'MIT')

    def test_archive_rejects_symlink_even_without_extract(self):
        with tempfile.TemporaryDirectory() as d:
            path = Path(d) / 'bad.zip'
            make_zip(path, symlink=True)
            with self.assertRaisesRegex(ValueError, 'symlink'):
                f.inspect_archive(path, 'MIT')

    def test_archive_rejects_duplicate_members(self):
        import warnings
        with tempfile.TemporaryDirectory() as d:
            path = Path(d) / 'bad.zip'
            with warnings.catch_warnings():
                warnings.simplefilter('ignore')
                with zipfile.ZipFile(path, 'w') as z:
                    z.writestr('demo-123/LICENSE-MIT', MIT)
                    z.writestr('demo-123/LICENSE-MIT', MIT)
            with self.assertRaisesRegex(ValueError, 'Duplicate'):
                f.inspect_archive(path, None)

    def test_archive_rejects_case_collision(self):
        with tempfile.TemporaryDirectory() as d:
            path = Path(d) / 'bad.zip'
            make_zip(path, {'demo-123/LICENSE-MIT': MIT,
                            'demo-123/foo': 'a', 'demo-123/FOO': 'b'})
            with self.assertRaisesRegex(ValueError, 'case-conflicting'):
                f.inspect_archive(path, None)

    def test_reproducible_lock_verify_and_frozen_no_network(self):
        with tempfile.TemporaryDirectory() as d:
            root = Path(d)
            zip_fixture = root / 'fixture.zip'
            make_zip(zip_fixture)
            catalog = root / 'catalog.json'
            catalog.write_text(json.dumps({'schema_version': 1, 'projects': [
                {'repo': 'example/demo', 'group': 'core', 'use': 'test', 'mode': 'research-only'}]}))
            out = root / 'sources'
            argv = ['--catalog', str(catalog), '--output', str(out), '--extract']
            with mock.patch.object(f, 'github_commit', return_value=('a' * 40, 'main', 'MIT')):
                with mock.patch.object(f, 'download_zip', side_effect=lambda url, p, mb: p.write_bytes(zip_fixture.read_bytes())):
                    self.assertEqual(f.main(argv), 0)
            lock = out / 'sources.lock.json'
            entries = f.read_lock(lock)
            self.assertEqual(len(entries), 1)
            self.assertEqual(entries[0]['source_path'], 'sources/example__demo__' + 'a'*12)
            with mock.patch.object(f, 'github_commit', side_effect=AssertionError('unexpected network')):
                with mock.patch.object(f, 'download_zip', side_effect=AssertionError('unexpected network')):
                    self.assertEqual(f.main(['--output', str(out), '--verify', '--verify-extracted']), 0)
                    self.assertEqual(f.main(['--output', str(out), '--frozen']), 0)
            # Tampering with source is detected ONLY when explicitly requested.
            (out / entries[0]['source_path'] / 'src/lib.rs').write_text('tampered')
            self.assertEqual(f.main(['--output', str(out), '--verify']), 0)
            self.assertEqual(f.main(['--output', str(out), '--verify', '--verify-extracted']), 2)

    def test_pinned_zip_tampering_is_detected(self):
        with tempfile.TemporaryDirectory() as d:
            root = Path(d)
            fixture = root / 'fixture.zip'
            make_zip(fixture)
            catalog = root / 'cat.json'
            catalog.write_text(json.dumps({'schema_version': 1, 'projects': [
                {'repo': 'org/repo', 'group': 'core', 'use': 'test', 'mode': 'research-only'}]}))
            out = root / 'out'
            with mock.patch.object(f, 'github_commit', return_value=('b'*40, 'main', 'MIT')):
                with mock.patch.object(f, 'download_zip', side_effect=lambda url, p, mb: p.write_bytes(fixture.read_bytes())):
                    self.assertEqual(f.main(['--catalog', str(catalog), '--output', str(out)]), 0)
            entry = f.read_lock(out / 'sources.lock.json')[0]
            with (out / entry['archive']).open('ab') as stream:
                stream.write(b'TAMPER')
            self.assertEqual(f.main(['--output', str(out), '--verify']), 2)

    def test_lock_rejects_escaping_source_path(self):
        with tempfile.TemporaryDirectory() as d:
            p = Path(d) / 'lock.json'
            row = {'repo':'org/repo', 'commit': 'c'*40, 'archive_sha256':'d'*64,
                   'license_sha256':'e'*64, 'archive': 'archives/org__repo__'+'c'*12+'.zip',
                   'license_copy_path': 'licenses/org__repo__'+'c'*12+'__MIT.txt',
                   'source_path': '../outside'}
            p.write_text(json.dumps({'schema_version':2, 'sources':[row]}))
            with self.assertRaisesRegex(ValueError, 'Unexpected source path'):
                f.read_lock(p)

    def test_extracted_tree_detects_extraneous_files(self):
        with tempfile.TemporaryDirectory() as d:
            root = Path(d)
            archive = root / 'fixture.zip'
            make_zip(archive)
            target = root / 'extract'
            f.safe_extract(archive, target, 'demo-123')
            f.verify_extracted_tree(archive, target, 'demo-123')
            (target / 'new_file.txt').write_text('extra')
            with self.assertRaisesRegex(ValueError, 'differs'):
                f.verify_extracted_tree(archive, target, 'demo-123')

    def test_second_checkout_revision_does_not_replace_first(self):
        with tempfile.TemporaryDirectory() as d:
            root = Path(d)
            fixture = root / 'fixture.zip'
            make_zip(fixture)
            cat = root / 'catalog.json'
            cat.write_text(json.dumps({'schema_version': 1, 'projects': [
                {'repo': 'org/repo', 'group': 'core', 'use': 'test', 'mode': 'research-only'}]}))
            out = root / 'out'
            for revision in ('a'*40, 'b'*40):
                with mock.patch.object(f, 'github_commit', return_value=(revision, 'main', 'MIT')):
                    with mock.patch.object(f, 'download_zip', side_effect=lambda url, p, mb: p.write_bytes(fixture.read_bytes())):
                        self.assertEqual(f.main(['--catalog', str(cat), '--output', str(out), '--extract']), 0)
            self.assertTrue((out / ('sources/org__repo__'+'a'*12)).exists())
            self.assertTrue((out / ('sources/org__repo__'+'b'*12)).exists())
            self.assertEqual(f.read_lock(out / 'sources.lock.json')[0]['commit'], 'b'*40)

    def test_missing_offline_archive_fails(self):
        with tempfile.TemporaryDirectory() as d:
            root = Path(d)
            p = root / 'sources.lock.json'
            p.write_text(json.dumps({'schema_version': 2, 'sources': [
                {'repo':'org/repo', 'commit':'c'*40, 'archive_sha256':'a'*64,
                 'license_sha256':'b'*64, 'license_copy_path':'licenses/org__repo__'+'c'*12+'__MIT.txt',
                 'archive':'archives/org__repo__'+'c'*12+'.zip',
                 'source_path':'sources/org__repo__'+'c'*12,
                 'license_file':'LICENSE-MIT'}]}))
            self.assertEqual(f.main(['--output', str(root), '--verify']), 2)


if __name__ == '__main__':
    unittest.main()
