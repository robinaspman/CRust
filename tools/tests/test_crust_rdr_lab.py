"""CRust 19 offline RDR lab tests — work without Cargo/rustc installed."""
from __future__ import annotations

import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import crust_rdr_lab as lab


class FakeCompiler:
    def __init__(self, fail_on_check: int | None = None):
        self.check_calls = 0
        self.fail_on_check = fail_on_check
        self.envs = []

    def __call__(self, cmd, **kwargs):
        if '--version' in cmd:
            return subprocess.CompletedProcess(cmd, 0, 'test compiler v1', '')
        if len(cmd) >= 2 and cmd[0] == 'cargo' and cmd[1] in ('check','build'):
            self.check_calls += 1
            self.envs.append(kwargs['env'])
            target = Path(kwargs['env']['CARGO_TARGET_DIR']) / 'debug' / 'deps'
            target.mkdir(parents=True, exist_ok=True)
            (target / 'libcrust_case_core-deadbeef.rmeta').write_bytes(
                f'compiler-file-{self.check_calls}'.encode())
            if self.check_calls == self.fail_on_check:
                return subprocess.CompletedProcess(cmd, 101, '', 'secret compiler error')
            events = []
            for name in sorted(lab.VALID_CRATES):
                events.append(json.dumps({'reason':'compiler-artifact', 'target':{'name':name},
                                          'fresh': self.check_calls == 2}))
            return subprocess.CompletedProcess(cmd, 0, '\n'.join(events), '')
        raise AssertionError(f'Unexpected executable: {cmd[0]}')


class FixtureTests(unittest.TestCase):
    def test_all_edit_anchors_unique(self):
        self.assertEqual(len(lab.CASES), 8)
        for name, spec in lab.CASES.items():
            with self.subTest(case=name):
                self.assertEqual(lab.BASE_CORE.count(spec['old']), 1)
                self.assertNotEqual(lab.replace_exact(lab.BASE_CORE, spec['old'], spec['new']), lab.BASE_CORE)

    def test_fixture_has_no_remote_dependencies(self):
        with tempfile.TemporaryDirectory() as d:
            w, p, a, b = lab.generate(Path(d), 'private_equivalent')
            for manifest in w.rglob('Cargo.toml'):
                self.assertNotIn('https://', manifest.read_text())
                self.assertNotIn('git =', manifest.read_text())
            self.assertNotEqual(a,b)
            self.assertIn('crust_case_adapter', (w/'Cargo.lock').read_text())
            self.assertEqual(lab.sha256(p.read_bytes()), a)

    def test_only_core_changes_on_edit(self):
        with tempfile.TemporaryDirectory() as d:
            w, p, _, _ = lab.generate(Path(d), 'trait_impl')
            adapter_before = (w/'adapter/src/lib.rs').read_bytes()
            p.write_text(lab.replace_exact(p.read_text(), **{
                'old':lab.CASES['trait_impl']['old'], 'new':lab.CASES['trait_impl']['new']}))
            self.assertEqual(adapter_before, (w/'adapter/src/lib.rs').read_bytes())
            self.assertIn('impl Transform for u32', p.read_text())

    def test_invalid_case(self):
        with tempfile.TemporaryDirectory() as d:
            with self.assertRaises(ValueError):
                lab.generate(Path(d), 'unknown')

    def test_replace_exact_fails_closed(self):
        with self.assertRaises(ValueError):
            lab.replace_exact('x x', 'x', 'y')
        with self.assertRaises(ValueError):
            lab.replace_exact('x', 'other', 'y')

    def test_public_constant_case(self):
        with tempfile.TemporaryDirectory() as d:
            _, p, _, _ = lab.generate(Path(d), 'public_constant')
            s = lab.CASES['public_constant']
            self.assertIn('OFFSET: i32 = 8', lab.replace_exact(p.read_text(),s['old'],s['new']))


class EventTests(unittest.TestCase):
    def test_built_and_fresh(self):
        events = '\n'.join([
            json.dumps({'reason':'compiler-artifact','target':{'name':'crust_case_core'},'fresh':False}),
            json.dumps({'reason':'compiler-artifact','target':{'name':'crust_case_adapter'},'fresh':True}),
            json.dumps({'reason':'compiler-artifact','target':{'name':'other'},'fresh':False}),
            json.dumps({'reason':'compiler-message'}),
            json.dumps({'reason':'build-script-executed'}),
            'invalid output',
        ])
        r = lab.summarize_cargo_stdout(events)
        self.assertEqual(r['built']['crust_case_core'],1)
        self.assertEqual(r['fresh']['crust_case_adapter'],1)
        self.assertEqual(r['unknown_compilation_artifacts'],1)
        self.assertEqual(r['compiler_messages'],1)
        self.assertEqual(r['build_script_events'],1)
        self.assertEqual(r['malformed_lines'],1)

    def test_empty_stdout(self):
        self.assertEqual(sum(lab.summarize_cargo_stdout('')['built'].values()),0)

    def test_artifact_comparison(self):
        a={'file_count':2, 'files':[
            {'path_id':'a','sha256':'a'}, {'path_id':'b','sha256':'b'}]}
        b={'file_count':2,'files':[
            {'path_id':'a','sha256':'a'}, {'path_id':'c','sha256':'c'}]}
        self.assertEqual(lab.diff_artifacts(a,b), {'same_file_id_same_bytes':1,
            'same_file_id_changed_bytes':0,'new_files':1,'removed_files':1})

    def test_artifact_hashes_do_not_export_paths(self):
        with tempfile.TemporaryDirectory() as d:
            root=Path(d)/'target'
            (root/'debug').mkdir(parents=True)
            (root/'debug'/'sensitive_project_name.rmeta').write_bytes(b'abc')
            r=lab.artifact_evidence(root)
            self.assertEqual(r['file_count'],1)
            self.assertNotIn('sensitive_project_name', json.dumps(r))
            self.assertEqual(r['files'][0]['sha256'],lab.sha256(b'abc'))

    def test_symlink_is_not_scanned(self):
        with tempfile.TemporaryDirectory() as d:
            root=Path(d)/'target'; root.mkdir()
            outside=Path(d)/'secret.rmeta'; outside.write_bytes(b'abc')
            (root/'secret.rmeta').symlink_to(outside)
            self.assertEqual(lab.artifact_evidence(root)['file_count'],0)
            self.assertEqual(lab.allocated_bytes(root),0)


class PipelineTests(unittest.TestCase):
    def test_complete_three_phase_fake_cargo_run(self):
        with tempfile.TemporaryDirectory() as d:
            r=lab.run_case('private_equivalent',Path(d)/'report',runner=FakeCompiler())
            self.assertTrue(r['measurement_complete'])
            self.assertEqual(list(r['phases']), ['cold','warm','after_edit'])
            self.assertEqual(r['phases']['cold']['cargo_events']['built']['crust_case_core'],1)
            self.assertEqual(r['phases']['warm']['cargo_events']['fresh']['crust_case_core'],1)
            self.assertEqual(r['artifact_delta_warm_to_after']['same_file_id_changed_bytes'],1)
            self.assertEqual(r['source_after_observed_sha256'],r['source_after_expected_sha256'])
            self.assertFalse(r['recompilation_reuse_authorized'])
            self.assertFalse(r['compiler_public_api_hash_observed'])
            self.assertIn('not proven', (Path(d)/'report'/'report.md').read_text().lower())

    def test_second_run_cannot_overwrite_first(self):
        with tempfile.TemporaryDirectory() as d:
            out=Path(d)/'report'
            lab.run_case('private_equivalent',out,runner=FakeCompiler())
            with self.assertRaises(FileExistsError):
                lab.run_case('private_equivalent',out,runner=FakeCompiler())

    def test_symlink_output_rejected(self):
        with tempfile.TemporaryDirectory() as d:
            out=Path(d)/'out'; out.symlink_to(Path(d)/'not_there')
            with self.assertRaises(FileExistsError):
                lab.run_case('public_body',out,runner=FakeCompiler())

    def test_failed_phase_stops_early(self):
        with tempfile.TemporaryDirectory() as d:
            r=lab.run_case('private_behavior',Path(d)/'report',runner=FakeCompiler(fail_on_check=2))
            self.assertFalse(r['measurement_complete'])
            self.assertEqual(len(r['phases']),2)
            self.assertIsNone(r['artifact_delta_warm_to_after'])
            self.assertEqual(r['phases']['warm']['status'],'compiler_failed')
            self.assertFalse(r['recompilation_reuse_authorized'])

    def test_toolchain_unavailable(self):
        def missing(*_,**__):
            raise FileNotFoundError()
        with tempfile.TemporaryDirectory() as d:
            r=lab.run_case('doc_comment',Path(d)/'r',runner=missing)
            self.assertFalse(r['measurement_complete'])
            self.assertEqual(r['phases']['cold']['status'],'tool_unavailable')

    def test_environment_clears_unsafe_hooks(self):
        fake=FakeCompiler()
        with mock.patch.dict('os.environ',{'RUSTFLAGS':'--cfg impossible',
                                           'RUSTC_WRAPPER':'untrusted_wrapper'}):
            with tempfile.TemporaryDirectory() as d:
                lab.run_case('doc_comment',Path(d)/'r',runner=fake)
        self.assertEqual(fake.check_calls,3)
        self.assertNotIn('RUSTFLAGS', fake.envs[0])
        self.assertNotIn('RUSTC_WRAPPER',fake.envs[0])

    def test_invalid_operation_is_rejected_without_writing(self):
        with tempfile.TemporaryDirectory() as d:
            root=Path(d)/'report'
            with self.assertRaises(ValueError):
                lab.run_case('doc_comment',root,operation='delete')
            self.assertFalse(root.exists())

    def test_timeout_limit_is_enforced(self):
        with tempfile.TemporaryDirectory() as d:
            root=Path(d)/'report'
            with self.assertRaises(ValueError):
                lab.run_case('doc_comment',root,timeout=1)
            self.assertFalse(root.exists())

    def test_all_case_run_fake_compiler(self):
        with tempfile.TemporaryDirectory() as d:
            for name in lab.CASES:
                with self.subTest(name=name):
                    r=lab.run_case(name,Path(d)/name,runner=FakeCompiler())
                    self.assertTrue(r['measurement_complete'])
                    self.assertEqual(r['source_after_observed_sha256'],r['source_after_expected_sha256'])

    def test_no_rustc_proof_in_reports(self):
        with tempfile.TemporaryDirectory() as d:
            r=lab.run_case('inline_body',Path(d)/'run',runner=FakeCompiler())
            self.assertFalse(r['public_interface_equivalence_proven'])
            self.assertFalse(r['downstream_rebuild_unnecessary_proven'])
            self.assertFalse(r['recompilation_reuse_authorized'])
            self.assertEqual(r['schema'], lab.SCHEMA)

    def test_json_report_valid(self):
        with tempfile.TemporaryDirectory() as d:
            out=Path(d)/'report'
            r=lab.run_case('inline_body',out,runner=FakeCompiler())
            self.assertEqual(r, json.loads((out/'evidence.json').read_text()))
            self.assertNotIn(str(d), json.dumps(r))

    def test_list_subcommand(self):
        self.assertEqual(lab.main(['list']),0)

    def test_no_existing_dir_overwritten_by_cli(self):
        with tempfile.TemporaryDirectory() as d:
            root=Path(d)/'out'; root.mkdir()
            self.assertEqual(lab.main(['run','--case','doc_comment','--output',str(root)]),2)


if __name__ == '__main__':
    unittest.main()

# Intentional extra test class after the guarded unittest.main() block: test
# discovery imports this module and finds the class as expected.
class SuiteTests(unittest.TestCase):
    def test_all_cases_in_independent_dirs(self):
        with tempfile.TemporaryDirectory() as d:
            r=lab.run_suite(Path(d)/'suite',runner=FakeCompiler())
            self.assertTrue(r['complete'])
            self.assertEqual(r['cases_run'], 8)
            self.assertFalse(r['recompilation_reuse_authorized'])
            for name in lab.CASES:
                self.assertTrue((Path(d)/'suite'/name/'evidence.json').exists())
            self.assertIn('Public API hashes have NOT', (Path(d)/'suite'/'report.md').read_text())

    def test_suite_cannot_replace_existing(self):
        with tempfile.TemporaryDirectory() as d:
            p=Path(d)/'out';p.mkdir()
            with self.assertRaises(FileExistsError):
                lab.run_suite(p,runner=FakeCompiler())

    def test_suite_unknown_case_fails_before_writing(self):
        with tempfile.TemporaryDirectory() as d:
            p=Path(d)/'out'
            with self.assertRaises(ValueError):
                lab.run_suite(p,['nope'],runner=FakeCompiler())
            self.assertFalse(p.exists())

    def test_suite_duplicate_case_fails(self):
        with tempfile.TemporaryDirectory() as d:
            with self.assertRaises(ValueError):
                lab.run_suite(Path(d)/'out',['doc_comment','doc_comment'],runner=FakeCompiler())

    def test_streaming_artifact_hash_matches_standard(self):
        with tempfile.TemporaryDirectory() as d:
            p=Path(d)/'build';p.mkdir()
            blob=b'a'*2_000_000
            (p/'big.rmeta').write_bytes(blob)
            x=lab.artifact_evidence(p)
            self.assertEqual(x['files'][0]['sha256'],lab.sha256(blob))
