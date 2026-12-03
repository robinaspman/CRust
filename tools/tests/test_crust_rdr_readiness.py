"""CRust 18.0 tests: run without an installed Rust compiler."""
from __future__ import annotations

import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest import mock

TOOLS = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(TOOLS))
import crust_rdr_readiness as rdr
import crust_rustc_trace as trace


class CapabilityTests(unittest.TestCase):
    def test_upstream_flag_advertised_but_not_approved(self):
        def fake(cmd, **kwargs):
            if '--version' in cmd:
                return subprocess.CompletedProcess(cmd, 0, 'rustc experimental 1.101.0\n', '')
            return subprocess.CompletedProcess(cmd, 0, '  public-api-hash  Hash public interface\n', '')
        doc = rdr.compiler_probe('rustc-fork', runner=fake)
        self.assertEqual(doc['status'], 'EXPERIMENTAL_FLAG_ADVERTISED')
        self.assertTrue(doc['public_api_hash_advertised'])
        self.assertFalse(doc['recompilation_reuse_authorized'])
        self.assertNotIn('rustc-fork', json.dumps(doc))

    def test_stable_rustc_not_advertised(self):
        def fake(cmd, **kwargs):
            return subprocess.CompletedProcess(cmd, 0 if '--version' in cmd else 1,
                                               'rustc 1.101.0' if '--version' in cmd else '',
                                               'nightly only')
        self.assertEqual(rdr.compiler_probe('rustc', runner=fake)['status'], 'NOT_ADVERTISED')

    def test_timeout_unavailable(self):
        def fake(cmd, **kwargs):
            raise subprocess.TimeoutExpired(cmd, 10)
        self.assertEqual(rdr.compiler_probe('x', runner=fake)['status'], 'UNAVAILABLE')

    def test_file_not_found_unavailable(self):
        def fake(cmd, **kwargs):
            raise FileNotFoundError()
        self.assertEqual(rdr.compiler_probe('x', runner=fake)['status'], 'UNAVAILABLE')

    def test_similar_option_does_not_count(self):
        def fake(cmd, **kwargs):
            if '--version' in cmd:
                return subprocess.CompletedProcess(cmd, 0, 'rustc abc', '')
            return subprocess.CompletedProcess(cmd, 0, 'no-public-api-hashing\n', '')
        self.assertFalse(rdr.compiler_probe('x', runner=fake)['public_api_hash_advertised'])


class CompareTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.before = self.root / 'before'
        self.after = self.root / 'after'
        self.before.mkdir()
        self.after.mkdir()

    def write(self, folder, name='core', time_ms=12.5, *, success=True, probe=False, kind='lib'):
        e = {"schema_version": 1,
             "crate_id": None if probe else trace.safe_token(name),
             "crate_type": None if probe else kind,
             "is_probe": probe,
             "elapsed_ms": time_ms, "exit_code": 0 if success else 1,
             "success": success}
        p = folder / f'{len(list(folder.iterdir())):04d}.json'
        p.write_text(json.dumps(e) + '\n', encoding='utf-8')
        return p

    def test_empty_traces(self):
        doc = rdr.compare(self.before, self.after)
        self.assertEqual(doc['before_compiler_calls'], 0)
        self.assertEqual(doc['after_compiler_calls'], 0)
        self.assertFalse(doc['recompilation_reuse_authorized'])

    def test_crate_group_counts_and_hotspots(self):
        self.write(self.before, 'core', 30)
        self.write(self.after, 'core', 18)
        self.write(self.after, 'app', 22)
        doc = rdr.compare(self.before, self.after)
        self.assertEqual(doc['before_compiler_calls'], 1)
        self.assertEqual(doc['after_compiler_calls'], 2)
        self.assertEqual(doc['tracked_crate_name_groups'], 2)
        self.assertEqual(doc['after_compilation_hotspots'][0]['after_summed_ms'], 22)
        self.assertFalse(doc['unique_compilation_units_known'])
        self.assertFalse(doc['public_api_hashes_observed'])
        self.assertFalse(doc['downstream_rebuild_necessity_proven'])

    def test_same_name_different_type_is_separated(self):
        self.write(self.after, 'core', 10, kind='lib')
        self.write(self.after, 'core', 25, kind='bin')
        doc = rdr.compare(self.before, self.after)
        self.assertEqual(doc['tracked_crate_name_groups'], 2)

    def test_probes_excluded(self):
        self.write(self.before, probe=True)
        self.write(self.after, probe=True)
        doc = rdr.compare(self.before, self.after)
        self.assertEqual(doc['after_compiler_probes'], 1)
        self.assertEqual(doc['after_compiler_calls'], 0)

    def test_failed_compiler_rejected(self):
        self.write(self.after, success=False)
        with self.assertRaisesRegex(ValueError, 'failed rustc'):
            rdr.compare(self.before, self.after)

    def test_partial_trace_rejected(self):
        (self.after/'leftover.tmp').write_text('x')
        with self.assertRaises(ValueError):
            rdr.compare(self.before, self.after)

    def test_symlink_trace_rejected(self):
        (self.after/'outside.json').symlink_to(self.root/'does-not-exist')
        with self.assertRaises(ValueError):
            rdr.compare(self.before, self.after)

    def test_bad_event_rejected(self):
        (self.after/'0000.json').write_text('{"oops":true}')
        with self.assertRaises(ValueError):
            rdr.compare(self.before, self.after)

    def test_digest_changes_when_evidence_tampered(self):
        p = self.write(self.after, 'core')
        d1 = rdr.compare(self.before, self.after)['after_trace_sha256']
        p.write_text(p.read_text().replace('12.5', '12.6'))
        d2 = rdr.compare(self.before, self.after)['after_trace_sha256']
        self.assertNotEqual(d1, d2)

    def test_cli_writes_markdown_and_json(self):
        self.write(self.after, 'core')
        out = self.root/'report'
        res = rdr.main(['compare', '--before', str(self.before), '--after', str(self.after), '--output', str(out)])
        self.assertEqual(res, 0)
        self.assertIn('recompilation was avoided', (out/'report.md').read_text())
        self.assertFalse(json.loads((out/'comparison.json').read_text())['recompilation_reuse_authorized'])

    def test_cli_wont_overwrite_report(self):
        out = self.root / 'exists'
        out.mkdir()
        self.assertEqual(rdr.main(['compare', '--before', str(self.before), '--after', str(self.after),
                                   '--output', str(out)]), 2)

    def test_missing_trace_directory_fail_closed(self):
        self.assertEqual(rdr.main(['compare','--before',str(self.root/'missing'),
                                   '--after',str(self.after)]), 2)

    def test_no_private_crate_names_in_report(self):
        self.write(self.after, 'secret_client_crate')
        doc = rdr.compare(self.before, self.after)
        self.assertNotIn('secret_client_crate', json.dumps(doc))
        self.assertNotIn(str(self.root), json.dumps(doc))

    def test_markdown_explicit_nonproof(self):
        doc = rdr.compare(self.before, self.after)
        md = rdr.markdown(doc)
        self.assertIn('must NEVER be used to bypass rustc', md)


if __name__ == '__main__':
    unittest.main()
