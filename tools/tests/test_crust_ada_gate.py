"""Offline unit tests. Synthetic benchmark measurements are NOT performance evidence."""
import importlib.util
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest import mock

TOOLS = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(TOOLS))
import crust_ada_gate as m

A = 'a' * 64
B = 'b' * 64


def fixture(*, repeat=3, cold=8.0, warm=1.0, disk=50_000_000, same=False):
    samples = []
    for i in range(repeat):
        for variant in ('baseline', 'candidate'):
            cand = variant == 'candidate'
            def phase(seconds):
                return {
                    'elapsed_seconds': seconds,
                    'exit_code': 0,
                    'cargo_success': True,
                    'events': {'build_finished': True, 'compiler_errors': 0, 'compiled': 1},
                    'disk_after': {'logical_bytes': disk if cand else disk * 2},
                }
            samples.append({'repeat': i + 1, 'variant': variant,
                            'cold': phase(cold if cand else cold * 2),
                            'warm': phase(warm if cand else warm)})
    return {'schema_version': 1, 'operation': 'build', 'lockfile_identical': True,
            'cargo_version': 'cargo 1.100', 'rustc_version': 'rustc 1.100',
            'sources': {'baseline': {'sha256': A}, 'candidate': {'sha256': A if same else B}},
            'samples': samples}


def attestation(ok=True):
    return {'schema_version': 1, 'generator': 'CRust Ada Gate test-attest',
            'cargo_version': 'cargo 1.100', 'rustc_version': 'rustc 1.100',
            'tests': {'baseline': {'source_sha256': A, 'passed': True, 'exit_code': 0},
                      'candidate': {'source_sha256': B, 'passed': ok, 'exit_code': 0 if ok else 1}}}


class AdaGateTests(unittest.TestCase):
    def setUp(self):
        self.policy = m.read_policy(m.DEFAULT_POLICY)

    def evaluate(self, data=None, att=None, policy=None):
        return m.verdict(data or fixture(), policy or self.policy,
                         att if att is not None else attestation())

    def test_candidate_pass_for_review_not_proven(self):
        report = self.evaluate()
        self.assertEqual(report['status'], 'READY_FOR_REVIEW')
        self.assertFalse(report['correctness_proven'])
        self.assertFalse(report['formal_spark_proof'])
        self.assertFalse(report['compiler_reuse_authorized'])

    def test_no_tests_incomplete(self):
        self.assertEqual(m.verdict(fixture(), self.policy)['status'], 'INCOMPLETE')

    def test_failed_tests_reject(self):
        self.assertEqual(self.evaluate(att=attestation(False))['status'], 'REJECTED')

    def test_source_mismatch_reject(self):
        att = attestation()
        att['tests']['candidate']['source_sha256'] = A
        self.assertEqual(self.evaluate(att=att)['status'], 'REJECTED')

    def test_identical_source_control_reject(self):
        self.assertEqual(self.evaluate(data=fixture(same=True))['status'], 'REJECTED')

    def test_wrong_lockfile_reject(self):
        dat = fixture()
        dat['lockfile_identical'] = False
        self.assertEqual(self.evaluate(data=dat)['status'], 'REJECTED')

    def test_insufficient_runs_reject(self):
        self.assertEqual(self.evaluate(data=fixture(repeat=1))['status'], 'REJECTED')

    def test_partial_runs_invalid(self):
        dat = fixture()
        dat['samples'].pop()
        with self.assertRaises(ValueError):
            self.evaluate(data=dat)

    def test_duplicate_run_invalid(self):
        dat = fixture()
        dat['samples'].append(dat['samples'][0])
        with self.assertRaises(ValueError):
            self.evaluate(data=dat)

    def test_fake_pass_flag_cannot_override_failed_exit(self):
        dat = fixture()
        dat['samples'][0]['cold']['exit_code'] = 1
        self.assertEqual(self.evaluate(data=dat)['status'], 'REJECTED')

    def test_missing_build_finished_reject(self):
        dat = fixture()
        dat['samples'][0]['warm']['events']['build_finished'] = None
        self.assertEqual(self.evaluate(data=dat)['status'], 'REJECTED')

    def test_compiler_error_reject(self):
        dat = fixture()
        dat['samples'][1]['warm']['events']['compiler_errors'] = 1
        self.assertEqual(self.evaluate(data=dat)['status'], 'REJECTED')

    def test_warm_regression_reject(self):
        self.assertEqual(self.evaluate(data=fixture(warm=1.1))['status'], 'READY_FOR_REVIEW')
        dat = fixture()
        for run in dat['samples']:
            if run['variant'] == 'candidate':
                run['warm']['elapsed_seconds'] = 2.0
        self.assertEqual(self.evaluate(data=dat)['status'], 'REJECTED')

    def test_disk_ceiling_reject(self):
        dat = fixture(disk=80*m.GIB)
        self.assertEqual(self.evaluate(data=dat)['status'], 'REJECTED')

    def test_disk_regression_reject(self):
        dat = fixture()
        for run in dat['samples']:
            if run['variant'] == 'candidate':
                run['warm']['disk_after']['logical_bytes'] = 150_000_000
        self.assertEqual(self.evaluate(data=dat)['status'], 'REJECTED')

    def test_slow_candidate_reject(self):
        dat = fixture()
        for run in dat['samples']:
            if run['variant'] == 'candidate':
                run['cold']['elapsed_seconds'] = 18.0
        self.assertEqual(self.evaluate(data=dat)['status'], 'REJECTED')

    def test_mismatched_toolchain_reject(self):
        att = attestation()
        att['rustc_version'] = 'rustc unknown'
        self.assertEqual(self.evaluate(att=att)['status'], 'REJECTED')

    def test_unavailable_toolchain_reject(self):
        dat = fixture()
        dat['cargo_version'] = 'unavailable'
        self.assertEqual(self.evaluate(data=dat)['status'], 'REJECTED')

    def test_malformed_digest_invalid(self):
        dat = fixture()
        dat['sources']['candidate']['sha256'] = 'fake'
        with self.assertRaises(ValueError):
            self.evaluate(data=dat)

    def test_nonfinite_metric_invalid(self):
        dat = fixture()
        dat['samples'][0]['cold']['elapsed_seconds'] = float('nan')
        with self.assertRaises(ValueError):
            self.evaluate(data=dat)

    def test_negative_bytes_invalid(self):
        dat = fixture()
        dat['samples'][0]['warm']['disk_after']['logical_bytes'] = -1
        with self.assertRaises(ValueError):
            self.evaluate(data=dat)

    def test_boolean_numbers_invalid(self):
        with self.assertRaises(ValueError):
            m.number(True, 'metric')

    def test_unknown_policy_key_invalid(self):
        with tempfile.TemporaryDirectory() as td:
            doc = dict(self.policy, magic='yes')
            path = Path(td)/'p.json'
            path.write_text(json.dumps(doc))
            with self.assertRaises(ValueError):
                m.read_policy(path)

    def test_negative_policy_invalid(self):
        with tempfile.TemporaryDirectory() as td:
            doc = dict(self.policy, min_cold_speedup_pct=-2)
            path = Path(td)/'p.json'
            path.write_text(json.dumps(doc))
            with self.assertRaises(ValueError):
                m.read_policy(path)

    def test_relaxed_policy_does_not_claim_proof(self):
        doc = dict(self.policy, require_tests=False)
        report = m.verdict(fixture(), doc, None)
        self.assertEqual(report['status'], 'READY_FOR_REVIEW')
        self.assertFalse(report['correctness_proven'])

    def test_report_contains_contracts(self):
        rendered = m.markdown(self.evaluate())
        self.assertIn('PRE-DIFFERENT-SOURCE', rendered)
        self.assertIn('No formal proof', rendered)

    def test_safe_report_creation_no_overwrite(self):
        with tempfile.TemporaryDirectory() as td:
            out = Path(td) / 'new'
            m.new_output(out, {'report.json': '{}'})
            self.assertTrue((out / 'report.json').is_file())
            with self.assertRaises(FileExistsError):
                m.new_output(out, {'report.json': '{}'})

    def test_cli_json_exit(self):
        with tempfile.TemporaryDirectory() as td:
            base = Path(td)
            evidence = base/'evidence.json'
            attest = base/'attestation.json'
            evidence.write_text(json.dumps(fixture()))
            attest.write_text(json.dumps(attestation()))
            result = subprocess.run([sys.executable, str(TOOLS/'crust_ada_gate.py'), 'check',
                                     '--evidence', str(evidence), '--attestation', str(attest),
                                     '--output', str(base/'report'), '--json'], text=True, capture_output=True)
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertEqual(json.loads(result.stdout)['status'], 'READY_FOR_REVIEW')
            self.assertTrue((base/'report'/'report.md').exists())

    def test_cli_missing_attestation_exit2(self):
        with tempfile.TemporaryDirectory() as td:
            path = Path(td)/'e.json'
            path.write_text(json.dumps(fixture()))
            result = subprocess.run([sys.executable, str(TOOLS/'crust_ada_gate.py'), 'check',
                                     '--evidence', str(path)], text=True, capture_output=True)
            self.assertEqual(result.returncode, 2)

    def test_attestation_requires_trust_optin(self):
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            for label in ('baseline','candidate'):
                x = root / label
                x.mkdir()
                (x / 'Cargo.toml').write_text('[package]\nname="example"\nversion="0.1.0"\nedition="2021"\n')
                (x / 'Cargo.lock').write_text('version = 3\n')
            with self.assertRaises(ValueError):
                m.test_attestation(root/'baseline', root/'candidate', root/'out', 'cargo', 10, None, False)
            self.assertFalse((root/'out').exists())

    def test_attestation_fake_cargo_offline_and_locked(self):
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            for label in ('baseline', 'candidate'):
                src = root / label
                src.mkdir()
                (src/'Cargo.toml').write_text(f'[package]\nname="{label}"\nversion="0.1.0"\nedition="2021"\n')
                (src/'Cargo.lock').write_text('version = 3\n')
            fake = root / 'fake-cargo.py'
            fake.write_text('#!/usr/bin/env python3\nimport sys\nif "--version" in sys.argv:\n print("cargo mock 0.1")\nelse:\n assert "--locked" in sys.argv and "--offline" in sys.argv\n assert sys.argv[1] == "test"\n')
            fake.chmod(0o755)
            report = m.test_attestation(root/'baseline', root/'candidate', root/'out', str(fake), 10, 2, True)
            self.assertEqual(set(report['tests']), {'baseline','candidate'})
            self.assertTrue(all(item['passed'] for item in report['tests'].values()))
            self.assertTrue((root/'out'/'attestation.json').exists())
            self.assertFalse((root/'baseline'/'target').exists())

    def test_attestation_rejects_source_symlink(self):
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            for label in ('baseline','candidate'):
                src = root/label
                src.mkdir()
                (src/'Cargo.toml').write_text('[package]\nname="x"\nversion="0.1.0"\n')
                (src/'Cargo.lock').write_text('version=3')
            (root/'baseline'/'reference').symlink_to(root/'candidate'/'Cargo.toml')
            with self.assertRaises(ValueError):
                m.test_attestation(root/'baseline', root/'candidate', root/'out', 'cargo', 10, None, True)


if __name__ == '__main__':
    unittest.main()
