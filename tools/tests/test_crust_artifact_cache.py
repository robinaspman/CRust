"""Offline artifact-store tests; no Cargo, Internet access or third-party packages."""
import hashlib
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import importlib.util
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import threading
import unittest
from unittest import mock

HERE = Path(__file__).resolve().parents[1]
SOURCE = HERE / 'crust_artifact_cache.py'
spec = importlib.util.spec_from_file_location('crust_artifact_cache', SOURCE)
mod = importlib.util.module_from_spec(spec)
spec.loader.exec_module(mod)
DATA = (b'CRust artifact data \x00' * 97)
HASH = hashlib.sha256(DATA).hexdigest()


def context(**kwargs):
    record = dict(schema_version=1, crate='sample-lib', rustc_version='rustc test-1.0',
                  target='x86_64-unknown-linux-gnu', profile='debug', features='default',
                  source_sha256='1'*64, dependencies_sha256='2'*64, rustflags_sha256='3'*64)
    record.update(kwargs)
    return record


class ServerHandler(BaseHTTPRequestHandler):
    def do_GET(self):
        if self.path == '/redirect':
            self.send_response(302)
            self.send_header('Location', '/artifact')
            self.end_headers()
            return
        self.send_response(200)
        self.send_header('Content-Length', str(len(DATA)))
        self.end_headers()
        self.wfile.write(DATA)

    def log_message(self, *_):
        pass


class CacheTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.root = Path(self.temp.name)
        self.store = self.root / 'cache'
        self.source = self.root / 'source.rlib'
        self.source.write_bytes(DATA)
        self.ctx = context()

    def tearDown(self):
        self.temp.cleanup()

    def test_roundtrip(self):
        first = mod.put(self.store, self.source, self.ctx)
        self.assertTrue(first['new_blob'])
        output = self.root / 'recovered.rlib'
        self.assertEqual(mod.get(self.store, self.ctx, output)['status'], 'retrieved')
        self.assertEqual(output.read_bytes(), DATA)

    def test_repeated_put_is_idempotent(self):
        mod.put(self.store, self.source, self.ctx)
        self.assertFalse(mod.put(self.store, self.source, self.ctx)['new_blob'])
        self.assertEqual(mod.verify(self.store)['records'], 1)

    def test_deduplicates_distinct_contexts(self):
        mod.put(self.store, self.source, self.ctx)
        mod.put(self.store, self.source, context(crate='second'))
        report = mod.verify(self.store)
        self.assertEqual((report['records'], report['unique_blobs']), (2, 1))
        self.assertEqual(report['potential_duplicate_bytes_saved'], len(DATA))

    def test_same_context_changed_bytes_conflicts(self):
        mod.put(self.store, self.source, self.ctx)
        self.source.write_bytes(b'different')
        with self.assertRaises(mod.CacheError):
            mod.put(self.store, self.source, self.ctx)
        out = self.root / 'good'
        mod.get(self.store, self.ctx, out)
        self.assertEqual(out.read_bytes(), DATA)

    def test_context_hash_changes_with_compiler(self):
        self.assertNotEqual(mod.context_id(self.ctx), mod.context_id(context(rustc_version='rustc newer')))

    def test_rejects_incomplete_context(self):
        bad = dict(self.ctx)
        del bad['source_sha256']
        with self.assertRaises(mod.CacheError):
            mod.context_id(bad)

    def test_rejects_additional_context_field(self):
        with self.assertRaises(mod.CacheError):
            mod.context_id(context(undocumented='discarded'))

    def test_rejects_bad_hash_context(self):
        with self.assertRaises(mod.CacheError):
            mod.context_id(context(source_sha256='bad'))

    def test_rejects_changed_compilation_context(self):
        mod.put(self.store, self.source, self.ctx)
        with self.assertRaises(mod.CacheError):
            mod.get(self.store, context(rustflags_sha256='4'*64), self.root / 'wrong')

    def test_rejects_oversized_input(self):
        with self.assertRaises(mod.CacheError):
            mod.put(self.store, self.source, self.ctx, max_bytes=8)
        self.assertEqual(list((self.store / 'staging').iterdir()), [])

    def test_rejects_source_symlink(self):
        link = self.root / 'source-link'
        link.symlink_to(self.source)
        with self.assertRaises(mod.CacheError):
            mod.put(self.store, link, self.ctx)

    def test_preexisting_destination_not_overwritten(self):
        mod.put(self.store, self.source, self.ctx)
        target = self.root / 'taken'
        target.write_bytes(b'leave me')
        with self.assertRaises(mod.CacheError):
            mod.get(self.store, self.ctx, target)
        self.assertEqual(target.read_bytes(), b'leave me')

    def test_retrieval_rejects_corrupted_blob(self):
        res = mod.put(self.store, self.source, self.ctx)
        blob = mod._object_path(self.store, res['sha256'])
        blob.write_bytes(b'corrupted')
        with self.assertRaises(mod.CacheError):
            mod.get(self.store, self.ctx, self.root / 'output')
        self.assertFalse((self.root / 'output').exists())

    def test_verify_rejects_corrupted_blob(self):
        res = mod.put(self.store, self.source, self.ctx)
        mod._object_path(self.store, res['sha256']).write_bytes(b'corrupted')
        with self.assertRaises(mod.CacheError):
            mod.verify(self.store)

    def test_rejects_tampered_record(self):
        result = mod.put(self.store, self.source, self.ctx)
        manifest = mod._record_path(self.store, result['context_hash'])
        data = json.loads(manifest.read_text())
        data['bytes'] = 99999
        manifest.write_text(json.dumps(data))
        with self.assertRaises(mod.CacheError):
            mod.verify(self.store)

    def test_detects_malformed_record_context(self):
        result = mod.put(self.store, self.source, self.ctx)
        manifest = mod._record_path(self.store, result['context_hash'])
        data = json.loads(manifest.read_text())
        data['context']['features'] = None
        manifest.write_text(json.dumps(data))
        with self.assertRaises(mod.CacheError):
            mod.verify(self.store)

    def test_rejects_symlinked_blob(self):
        result = mod.put(self.store, self.source, self.ctx)
        blob = mod._object_path(self.store, result['sha256'])
        blob.unlink()
        blob.symlink_to(self.source)
        with self.assertRaises(mod.CacheError):
            mod.verify(self.store)

    def test_unreferenced_artifact_accounted(self):
        mod.put(self.store, self.source, self.ctx)
        different = self.root / 'different'
        different.write_bytes(b'other')
        with self.assertRaises(mod.CacheError):
            mod.put(self.store, different, self.ctx)
        self.assertEqual(mod.verify(self.store)['unreferenced_blobs'], 1)

    def test_cli_put_get_verify(self):
        ctx = self.root / 'context.json'
        ctx.write_text(json.dumps(self.ctx))
        cli = [sys.executable, str(SOURCE)]
        def run(*extra):
            return subprocess.run(cli + list(extra), text=True, capture_output=True, timeout=10)
        a = run('put', '--store', str(self.store), '--context', str(ctx), '--file', str(self.source))
        self.assertEqual(a.returncode, 0, a.stderr)
        b = run('verify', '--store', str(self.store))
        self.assertEqual(b.returncode, 0, b.stderr)
        out = self.root / 'output'
        c = run('get', '--store', str(self.store), '--context', str(ctx), '--out', str(out))
        self.assertEqual(c.returncode, 0, c.stderr)
        self.assertEqual(out.read_bytes(), DATA)

    def test_empty_store_verifies(self):
        self.assertEqual(mod.verify(self.store)['unique_blobs'], 0)

    def test_empty_artifact_allowed(self):
        self.source.write_bytes(b'')
        mod.put(self.store, self.source, self.ctx)
        self.assertEqual(mod.verify(self.store)['unique_bytes'], 0)


class RemoteCacheTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.server = ThreadingHTTPServer(('127.0.0.1', 0), ServerHandler)
        cls.thread = threading.Thread(target=cls.server.serve_forever, daemon=True)
        cls.thread.start()
        cls.url = f'http://127.0.0.1:{cls.server.server_address[1]}/artifact'

    @classmethod
    def tearDownClass(cls):
        cls.server.shutdown()
        cls.server.server_close()
        cls.thread.join(timeout=3)

    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.root = Path(self.temp.name)
        self.store = self.root / 'cache'
        self.ctx = context()
        # Import the other module the same way CLI does, without installing a package.
        sys.path.insert(0, str(HERE))

    def tearDown(self):
        sys.path.remove(str(HERE))
        self.temp.cleanup()

    def test_pinned_local_http_import(self):
        result = mod.fetch(self.store, self.ctx, self.url, '127.0.0.1', HASH, 1, 5,
                           allow_loopback_http=True)
        self.assertTrue(result['transfer']['verified'])
        output = self.root / 'output'
        mod.get(self.store, self.ctx, output)
        self.assertEqual(output.read_bytes(), DATA)

    def test_remote_wrong_digest_rejected(self):
        with self.assertRaises(Exception):
            mod.fetch(self.store, self.ctx, self.url, '127.0.0.1', '0'*64, 1, 5,
                      allow_loopback_http=True)
        self.assertEqual(mod.verify(self.store)['records'], 0)

    def test_remote_wrong_host_rejected(self):
        with self.assertRaises(Exception):
            mod.fetch(self.store, self.ctx, self.url, 'example.org', HASH, 1, 5,
                      allow_loopback_http=True)

    def test_remote_http_requires_opt_in(self):
        with self.assertRaises(Exception):
            mod.fetch(self.store, self.ctx, self.url, '127.0.0.1', HASH, 1, 5)

    def test_remote_redirect_rejected(self):
        with self.assertRaises(Exception):
            mod.fetch(self.store, self.ctx, self.url.replace('artifact', 'redirect'), '127.0.0.1', HASH, 1, 5,
                      allow_loopback_http=True)
        self.assertEqual(mod.verify(self.store)['records'], 0)


if __name__ == '__main__':
    unittest.main()
