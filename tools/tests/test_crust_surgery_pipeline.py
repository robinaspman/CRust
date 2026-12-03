"""CRust 16.0 offline tests. Fake Cargo never compiles Rust."""
from __future__ import annotations

import argparse
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest import mock

TOOLS = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(TOOLS))
import crust_surgery_pipeline as pipe
import crust_surgery_bench as bench
import crust_ada_gate as gate


def make_projects(root: Path):
    projects = []
    for variant, value in (("baseline", "1"), ("candidate", "2")):
        p = root / variant
        (p / "src").mkdir(parents=True)
        (p / "Cargo.toml").write_text('[package]\nname="example"\nversion="0.1.0"\nedition="2021"\n')
        (p / "Cargo.lock").write_text('version = 3\n')
        (p / "src/main.rs").write_text(f'fn main() {{ println!("{value}"); }}\n')
        projects.append(p)
    policy = json.loads(gate.DEFAULT_POLICY.read_text())
    policy["min_repeats"] = 2
    (root / "policy.json").write_text(json.dumps(policy))
    return projects[0], projects[1], root / "policy.json"


def arguments(baseline, candidate, root, policy):
    return argparse.Namespace(
        trusted_source=True, baseline=baseline, candidate=candidate,
        output=root / "trial", policy=policy, cargo="cargo", candidate_id=None,
        repeats=2, jobs=1, operation="build", build_timeout=10,
        test_timeout=10, max_source_gib=1.0)


class PreflightTests(unittest.TestCase):
    def test_refuses_untrusted_source(self):
        with tempfile.TemporaryDirectory() as d:
            root = Path(d)
            b, c, p = make_projects(root)
            args = arguments(b, c, root, p)
            args.trusted_source = False
            with self.assertRaisesRegex(ValueError, "trusted-source"):
                pipe.run_trial(args)
            self.assertFalse(args.output.exists())

    def test_preflight_valid(self):
        with tempfile.TemporaryDirectory() as d:
            root = Path(d)
            b, c, p = make_projects(root)
            x = pipe.preflight(b, c, root / "trial", p, 2, 1, 10, 10, 1)
            self.assertNotEqual(x["source_sha256"]["baseline"], x["source_sha256"]["candidate"])

    def test_output_overlap_rejected(self):
        with tempfile.TemporaryDirectory() as d:
            root = Path(d)
            b, c, p = make_projects(root)
            with self.assertRaisesRegex(ValueError, "output cannot"):
                pipe.preflight(b, c, b / "trial", p, 2, 1, 10, 10, 1)

    def test_lockfile_difference_rejected(self):
        with tempfile.TemporaryDirectory() as d:
            root = Path(d)
            b, c, p = make_projects(root)
            (c / "Cargo.lock").write_text("version=4\n")
            with self.assertRaisesRegex(ValueError, "lock"):
                pipe.preflight(b, c, root / "trial", p, 2, 1, 10, 10, 1)

    def test_insufficient_runs_preflight(self):
        with tempfile.TemporaryDirectory() as d:
            root = Path(d)
            b, c, p = make_projects(root)
            with self.assertRaisesRegex(ValueError, "min_repeats"):
                pipe.preflight(b, c, root / "trial", p, 1, 1, 10, 10, 1)

    def test_reject_same_source(self):
        with tempfile.TemporaryDirectory() as d:
            root = Path(d)
            b, c, p = make_projects(root)
            with self.assertRaisesRegex(ValueError, "non-overlapping"):
                pipe.preflight(b, b, root / "trial", p, 2, 1, 10, 10, 1)

    def test_reject_symlinked_source(self):
        with tempfile.TemporaryDirectory() as d:
            root = Path(d)
            b, c, p = make_projects(root)
            try:
                (b / "link.rs").symlink_to(b / "src/main.rs")
            except OSError:
                self.skipTest("symlink creation unavailable")
            with self.assertRaisesRegex(ValueError, "symlink"):
                pipe.preflight(b, c, root / "trial", p, 2, 1, 10, 10, 1)

    def test_invalid_budget(self):
        with tempfile.TemporaryDirectory() as d:
            root = Path(d)
            b, c, p = make_projects(root)
            with self.assertRaisesRegex(ValueError, "max source"):
                pipe.preflight(b, c, root / "trial", p, 2, 1, 10, 10, -1)

    def test_report_contains_safety(self):
        text = pipe.stage_report("REJECTED", "No", None)
        self.assertIn("do not prove semantic equivalence", text)
        self.assertIn("NOT peak disk", text)

    @unittest.skipIf(os.name == "nt", "POSIX fake-shell harness")
    def test_timed_out_cargo_build_never_claims_success(self):
        with tempfile.TemporaryDirectory() as d:
            root = Path(d)
            b, c, _ = make_projects(root)
            fake = root / "hang-cargo"
            fake.write_text("#!/usr/bin/env python3\nimport time\ntime.sleep(3)\n")
            fake.chmod(0o755)
            result = bench.one_build(str(fake), b, root / "output-target", "build", True, 1, 1)
            self.assertTrue(result["timed_out"])
            self.assertEqual(result["exit_code"], 124)
            self.assertFalse(result["cargo_success"])

    def test_no_manifest_rejected(self):
        with tempfile.TemporaryDirectory() as d:
            with self.assertRaises(FileNotFoundError):
                pipe.verify_trial(Path(d))

    def test_manifest_rejects_false_compiler_permission(self):
        with tempfile.TemporaryDirectory() as d:
            root = Path(d)
            (root / pipe.INDEX).write_text(json.dumps({
                "schema_version": 1, "release": "16.0", "hash_algorithm": "sha256",
                "compiler_reuse_authorized": True, "formal_proof": False, "artifacts": {},
            }))
            with self.assertRaisesRegex(ValueError, "permission"):
                pipe.verify_trial(root)


@unittest.skipIf(os.name == "nt", "offline fake-shell Cargo harness uses POSIX shebang")
class FakeCargoIntegration(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.tmp = tempfile.TemporaryDirectory()
        cls.addClassCleanup(cls.tmp.cleanup)
        cls.root = Path(cls.tmp.name)
        cls.base, cls.cand, cls.policy = make_projects(cls.root)
        fake = cls.root / "fake-cargo"
        fake.write_text('''#!/usr/bin/env python3
import json, os, pathlib, sys
if '--version' in sys.argv:
    print('cargo 1.100.0-synthetic'); sys.exit(0)
target = pathlib.Path(os.environ['CARGO_TARGET_DIR'])
target.mkdir(exist_ok=True, parents=True)
marker = target / 'compiled'
fresh = marker.exists()
marker.write_bytes(b'fake build output')
print(json.dumps({'reason':'compiler-artifact','package_id':'fake',
 'target':{'name':'fake','kind':['bin']},'fresh':fresh}))
print(json.dumps({'reason':'build-finished','success':True}))
''')
        fake.chmod(0o755)
        cls.args = arguments(cls.base, cls.cand, cls.root, cls.policy)
        cls.args.cargo = str(fake)
        cls.result = pipe.run_trial(cls.args)

    def test_complete_fake_pipeline(self):
        self.assertIn(self.result["status"], ("READY_FOR_REVIEW", "REJECTED"))
        self.assertIsNotNone(self.result["contract_result"])
        self.assertFalse(self.result["compiler_reuse_authorized"])
        self.assertEqual(len(json.loads((self.args.output / 'benchmark/evidence.json').read_text())['samples']), 4)
        self.assertTrue((self.args.output / 'tests/attestation.json').exists())
        self.assertFalse((self.base / 'target').exists())
        self.assertFalse((self.cand / 'target').exists())

    def test_verify_offline(self):
        r = pipe.verify_trial(self.args.output)
        self.assertTrue(r['checksums_valid'])
        self.assertGreaterEqual(r['verified_files'], 7)
        self.assertFalse(r['correctness_proven'])

    def test_repeat_output_denied(self):
        with self.assertRaisesRegex(ValueError, "NEW"):
            pipe.run_trial(self.args)

    def test_tampering_detected(self):
        path = self.args.output / "benchmark/summary.json"
        original = path.read_bytes()
        try:
            path.write_bytes(original + b' ')
            with self.assertRaisesRegex(ValueError, "changed"):
                pipe.verify_trial(self.args.output)
        finally:
            path.write_bytes(original)

    def test_cli_verify(self):
        cmd = [sys.executable, str(TOOLS / 'crust_surgery_pipeline.py'),
               'verify', '--output', str(self.args.output), '--json']
        r = subprocess.run(cmd, capture_output=True, text=True, timeout=10)
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertEqual(json.loads(r.stdout)['release'], '16.0')

    def test_cannot_present_partial_as_ready(self):
        result = json.loads((self.args.output / "verdict.json").read_text())
        self.assertFalse(result["correctness_proven"])
        self.assertFalse(result["formal_spark_proof"])


if __name__ == "__main__":
    unittest.main()
