import hashlib
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import importlib.util
import json
import os
from pathlib import Path
import tempfile
import threading
import unittest
from unittest import mock
import subprocess
import sys

SOURCE = Path(__file__).resolve().parents[1] / 'crust_network.py'
spec = importlib.util.spec_from_file_location('crust_network', SOURCE)
mod = importlib.util.module_from_spec(spec)
spec.loader.exec_module(mod)
PAYLOAD = (b'CRust-fixture-' * 32768)
DIGEST = hashlib.sha256(PAYLOAD).hexdigest()


class Handler(BaseHTTPRequestHandler):
    def do_GET(self):
        if self.path == '/redirect':
            self.send_response(302)
            self.send_header('Location', '/payload')
            self.end_headers()
            return
        self.send_response(200)
        self.send_header('Content-Length', str(len(PAYLOAD)))
        self.end_headers()
        self.wfile.write(PAYLOAD)

    def log_message(self, *_):
        return


class NetworkTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.server = ThreadingHTTPServer(('127.0.0.1', 0), Handler)
        cls.thread = threading.Thread(target=cls.server.serve_forever, daemon=True)
        cls.thread.start()
        cls.url = f'http://127.0.0.1:{cls.server.server_address[1]}/payload'

    @classmethod
    def tearDownClass(cls):
        cls.server.shutdown()
        cls.server.server_close()
        cls.thread.join(timeout=3)

    def test_https_allowed_with_explicit_host(self):
        self.assertEqual(mod.approved_url('https://example.com/archive', 'example.com'), 'example.com')

    def test_host_mismatch_is_rejected(self):
        with self.assertRaises(mod.NetworkError):
            mod.approved_url('https://unapproved.org', 'example.com')

    def test_credentials_rejected(self):
        with self.assertRaises(mod.NetworkError):
            mod.approved_url('https://user:pass@example.com', 'example.com')

    def test_fragments_rejected(self):
        with self.assertRaises(mod.NetworkError):
            mod.approved_url('https://example.com/p#fragment', 'example.com')

    def test_http_external_rejected(self):
        with self.assertRaises(mod.NetworkError):
            mod.approved_url('http://example.com/path', 'example.com', True)

    def test_loopback_requires_explicit_opt_in(self):
        with self.assertRaises(mod.NetworkError):
            mod.approved_url(self.url, '127.0.0.1')
        mod.approved_url(self.url, '127.0.0.1', True)

    def test_correct_download_and_hash(self):
        with tempfile.TemporaryDirectory() as dir:
            out = Path(dir) / 'data.bin'
            result = mod.python_fetch(self.url, out, DIGEST, 1024*1024, 5)
            self.assertTrue(result['verified'])
            self.assertEqual(out.read_bytes(), PAYLOAD)
            self.assertEqual(result['bytes'], len(PAYLOAD))

    def test_bad_hash_is_deleted(self):
        with tempfile.TemporaryDirectory() as dir:
            out = Path(dir) / 'data.bin'
            with self.assertRaises(mod.NetworkError):
                mod.python_fetch(self.url, out, '0'*64, 1024*1024, 5)
            self.assertFalse(out.exists())

    def test_small_limit_rejected_and_deleted(self):
        with tempfile.TemporaryDirectory() as dir:
            out = Path(dir) / 'data.bin'
            with self.assertRaises(mod.NetworkError):
                mod.python_fetch(self.url, out, DIGEST, 32, 5)
            self.assertFalse(out.exists())

    def test_redirect_rejected(self):
        with tempfile.TemporaryDirectory() as dir:
            with self.assertRaises(Exception):
                mod.python_fetch(self.url.replace('/payload','/redirect'), Path(dir) / 'p.bin', DIGEST, 1024*1024, 5)
            self.assertFalse((Path(dir) / 'p.bin').exists())

    def test_no_overwrite(self):
        with tempfile.TemporaryDirectory() as dir:
            out = Path(dir) / 'data.bin'
            out.write_text('existing')
            with self.assertRaises(mod.NetworkError):
                mod.python_fetch(self.url, out, DIGEST, 1024*1024, 5)
            self.assertEqual(out.read_text(), 'existing')

    def test_valid_cli_download(self):
        with tempfile.TemporaryDirectory() as dir:
            result = subprocess.run([sys.executable, str(SOURCE), 'fetch', '--url', self.url,
                '--allow-host', '127.0.0.1', '--sha256', DIGEST, '--allow-loopback-http',
                '--out', str(Path(dir)/'data.bin')], capture_output=True, text=True, timeout=10)
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertTrue(json.loads(result.stdout)['verified'])

    def test_benchmark_report(self):
        with tempfile.TemporaryDirectory() as dir:
            result = subprocess.run([sys.executable, str(SOURCE), 'bench', '--url', self.url,
                '--allow-host', '127.0.0.1', '--sha256', DIGEST, '--allow-loopback-http',
                '--output', str(Path(dir)/'benchmark'), '--runs', '2'], capture_output=True, text=True, timeout=10)
            self.assertEqual(result.returncode, 0, result.stderr)
            record = json.loads((Path(dir)/'benchmark'/'report.json').read_text())
            self.assertEqual(record['verified_runs'], 2)
            self.assertEqual(len(record['samples']), 2)

    def test_refuse_existing_benchmark_dir(self):
        with tempfile.TemporaryDirectory() as dir:
            result = subprocess.run([sys.executable, str(SOURCE), 'bench', '--url', self.url,
                '--allow-host', '127.0.0.1', '--sha256', DIGEST, '--allow-loopback-http',
                '--output', dir, '--runs', '2'], capture_output=True, text=True, timeout=10)
            self.assertEqual(result.returncode, 2)

    def test_missing_rust_helper_is_cleanly_rejected(self):
        with tempfile.TemporaryDirectory() as dir:
            out = Path(dir)/'x'
            with self.assertRaises(mod.NetworkError):
                mod.rust_fetch(self.url, out, DIGEST, len(PAYLOAD)+1, 5, Path(dir)/'missing', '127.0.0.1', True)
            self.assertFalse(out.exists())

    @unittest.skipUnless(os.environ.get('CRUST_REQWEST_HELPER'), 'reqwest helper not built in local Python environment')
    def test_real_reqwest_helper_loopback(self):
        helper = Path(os.environ['CRUST_REQWEST_HELPER'])
        with tempfile.TemporaryDirectory() as dir:
            out = Path(dir) / 'rust.bin'
            result = mod.rust_fetch(self.url, out, DIGEST, 1024*1024, 10, helper, '127.0.0.1', True)
            self.assertTrue(result['verified'])
            self.assertEqual(out.read_bytes(), PAYLOAD)

    def test_fake_rust_helper_checked_independently(self):
        with tempfile.TemporaryDirectory() as dir:
            helper = Path(dir)/'helper'; helper.touch()
            out = Path(dir)/'data.bin'
            def run_fake(args, **kwargs):
                out.write_bytes(PAYLOAD)
                return subprocess.CompletedProcess(args, 0, json.dumps({'sha256': DIGEST, 'verified': True}), '')
            with mock.patch.object(mod.subprocess, 'run', side_effect=run_fake):
                result = mod.rust_fetch(self.url, out, DIGEST, len(PAYLOAD)+1, 5, helper, '127.0.0.1', True)
            self.assertTrue(result['verified'])

    def test_fake_rust_helper_lies_rejected(self):
        with tempfile.TemporaryDirectory() as dir:
            helper = Path(dir)/'helper'; helper.touch()
            out = Path(dir)/'data.bin'
            def run_fake(args, **kwargs):
                out.write_bytes(b'wrong')
                return subprocess.CompletedProcess(args, 0, json.dumps({'sha256': DIGEST, 'verified': True}), '')
            with mock.patch.object(mod.subprocess, 'run', side_effect=run_fake):
                with self.assertRaises(mod.NetworkError):
                    mod.rust_fetch(self.url, out, DIGEST, len(PAYLOAD)+1, 5, helper, '127.0.0.1', True)
            self.assertFalse(out.exists())


if __name__ == '__main__':
    unittest.main()
