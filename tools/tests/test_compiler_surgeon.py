"""Offline regression tests for the CRust 13.0 research catalogue and CLI."""
from pathlib import Path
import importlib.util
import json
import subprocess
import sys
import tempfile
import unittest
from contextlib import redirect_stdout, redirect_stderr
from io import StringIO

SCRIPT = Path(__file__).resolve().parents[1] / 'compiler_surgeon.py'
spec = importlib.util.spec_from_file_location('compiler_surgeon', SCRIPT)
surgeon = importlib.util.module_from_spec(spec)
spec.loader.exec_module(surgeon)


class CompilerSurgeonTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.entries = surgeon.load_catalog()
        cls.issues = surgeon.load_issues()

    def run_cli(self, *args):
        return subprocess.run([sys.executable, str(SCRIPT), *map(str, args)],
                              capture_output=True, text=True, timeout=15)

    def test_01_catalog_valid(self):
        stats = surgeon.validate(self.entries, self.issues)
        self.assertEqual(stats['candidates'], 29)
        self.assertEqual(stats['mapped_problems'], 44)

    def test_02_all_84_problems(self):
        self.assertEqual(set(self.issues), set(range(1,85)))

    def test_03_no_duplicate_ids(self):
        ids = [e['id'] for e in self.entries]
        self.assertEqual(len(ids),len(set(ids)))

    def test_04_unknown_problem_rejected(self):
        modified = json.loads(json.dumps(self.entries))
        modified[0]['issues'] = [85]
        with self.assertRaisesRegex(ValueError,'unknown Rust problem'):
            surgeon.validate(modified, self.issues)

    def test_05_duplicate_candidates_rejected(self):
        with self.assertRaisesRegex(ValueError,'duplicate candidate'):
            surgeon.validate(self.entries + [self.entries[0]], self.issues)

    def test_06_bad_license_reference_rejected(self):
        modified = json.loads(json.dumps(self.entries))
        modified[0]['upstream_docs']=['file:///etc/passwd']
        with self.assertRaisesRegex(ValueError,'https'):
            surgeon.validate(modified, self.issues)

    def test_07_audit_cli(self):
        result=self.run_cli('audit')
        self.assertEqual(result.returncode,0, result.stderr)
        self.assertIn('29 proposed surgeries',result.stdout)

    def test_08_filter_priority(self):
        result=self.run_cli('list','--priority','P0')
        self.assertEqual(result.returncode,0,result.stderr)
        self.assertNotIn('P3 JAVA-JVM-HOTSWAP',result.stdout)
        self.assertIn('GO-CACHE-EXPLAIN',result.stdout)

    def test_09_filter_language(self):
        result=self.run_cli('list','--origin','Roslyn')
        self.assertEqual(result.returncode,0,result.stderr)
        self.assertIn('CSHARP-INCREMENTAL-GENERATORS',result.stdout)
        self.assertNotIn('GO-CACHE-EXPLAIN',result.stdout)

    def test_10_issue_three(self):
        result=self.run_cli('issue','3')
        self.assertEqual(result.returncode,0,result.stderr)
        self.assertIn('downstream',result.stdout.lower())
        self.assertIn('CPP-MODULE-INTERFACES',result.stdout)

    def test_11_issue_unmapped_explicit(self):
        result=self.run_cli('issue','81')
        self.assertEqual(result.returncode,0,result.stderr)
        self.assertIn('No cross-language transplant mapped',result.stdout)

    def test_12_show_guardrails(self):
        result=self.run_cli('show','CSHARP-INCREMENTAL-GENERATORS')
        self.assertEqual(result.returncode,0,result.stderr)
        self.assertIn('Safety:',result.stdout)
        self.assertIn('https://',result.stdout)

    def test_13_unknown_candidate_rejected(self):
        result=self.run_cli('show','DOES-NOT-EXIST')
        self.assertEqual(result.returncode,2)
        self.assertIn('unknown candidate',result.stderr)

    def test_14_exclusive_plan_creation(self):
        with tempfile.TemporaryDirectory() as tmp:
            path=Path(tmp)/'plan.md'
            res=self.run_cli('plan','GO-CACHE-EXPLAIN','--output',path)
            self.assertEqual(res.returncode,0,res.stderr)
            self.assertTrue(path.is_file())
            text=path.read_text()
            self.assertIn('NO SKIP AUTHORIZATION',text)
            self.assertIn('peak RAM',text)
            again=self.run_cli('plan','GO-CACHE-EXPLAIN','--output',path)
            self.assertEqual(again.returncode,2)
            self.assertEqual(path.read_text(),text)

    def test_15_cannot_write_into_missing_directory(self):
        with tempfile.TemporaryDirectory() as tmp:
            path=Path(tmp)/'missing'/'plan.md'
            res=self.run_cli('plan','GO-CACHE-EXPLAIN','--output',path)
            self.assertEqual(res.returncode,2)
            self.assertFalse(path.exists())

    def test_16_negative_limit_rejected(self):
        res=self.run_cli('list','--limit','-1')
        self.assertEqual(res.returncode,2)

    def test_17_missing_candidate_required_field(self):
        modified=json.loads(json.dumps(self.entries))
        del modified[0]['guard']
        with self.assertRaisesRegex(ValueError,'missing fields'):
            surgeon.validate(modified,self.issues)

    def test_18_crosswalk_written_for_84(self):
        crosswalk=(surgeon.ROOT/'docs/CRUST_13_CROSSWALK_84.md').read_text()
        for i in range(1,85):
            self.assertIn(f'| {i} |',crosswalk)

if __name__ == '__main__':
    unittest.main()
