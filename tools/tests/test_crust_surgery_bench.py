import importlib.util
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from contextlib import redirect_stdout
from io import StringIO

SCRIPT = Path(__file__).resolve().parents[1] / 'crust_surgery_bench.py'
spec = importlib.util.spec_from_file_location('crust_surgery_bench', SCRIPT)
bench = importlib.util.module_from_spec(spec)
spec.loader.exec_module(bench)


def event(fresh, crate='sample', success=True):
    return '\n'.join([
        json.dumps({'reason':'compiler-artifact','package_id':crate,'target':{'name':crate,'kind':['lib']},'fresh':fresh}),
        json.dumps({'reason':'build-finished','success':success})
    ])


def sample(variant, cold_time, warm_time, cold_size, warm_size, success=True):
    def build(t, n):
        return {'elapsed_seconds':t,'cargo_success':success,'events':{'compiled': 1},
                'disk_after':{'logical_bytes':n}}
    return {'variant':variant, 'cold':build(cold_time,cold_size),'warm':build(warm_time,warm_size)}


def evidence(base, cand):
    return {'schema_version':1,'repeats':min(len(base),len(cand)), 'operation':'build',
            'cargo_version':'cargo test','rustc_version':'rustc test','offline': True,
            'samples':base+cand}

class SurgeryBenchTests(unittest.TestCase):
    def test_01_parse_artifacts(self):
        p = bench.parse_cargo_lines(event(False) + '\n' + event(True))
        self.assertEqual(p['compiled'], 1)
        self.assertEqual(p['fresh'], 1)
        self.assertEqual(p['artifact_events'], 2)
        self.assertTrue(p['build_finished'])

    def test_02_parse_compiler_error(self):
        line=json.dumps({'reason':'compiler-message','message':{'level':'error'}})
        self.assertEqual(bench.parse_cargo_lines(line)['compiler_errors'],1)

    def test_03_bad_json_and_noise(self):
        p=bench.parse_cargo_lines('noise\n{invalid}\n' + event(False))
        self.assertEqual(p['bad_json_lines'],1)
        self.assertEqual(p['artifact_events'],1)

    def test_04_unknown_freshness_not_compiled(self):
        line=json.dumps({'reason':'compiler-artifact','target':{'name':'x'},'fresh':'false'})
        p=bench.parse_cargo_lines(line)
        self.assertEqual(p['compiled'],0)
        self.assertEqual(p['unknown_freshness'],1)

    def test_05_empty_json(self):
        self.assertEqual(bench.parse_cargo_lines('{}')['artifact_events'],0)

    def test_06_median(self):
        self.assertEqual(bench.median([10,1,4]),4.0)

    def test_07_percent_zero_guard(self):
        self.assertIsNone(bench.percentage(9,0))

    def test_08_percent_change(self):
        self.assertEqual(bench.percentage(50,100),-50.0)

    def test_09_hash_deterministic(self):
        with tempfile.TemporaryDirectory() as tmp:
            root=Path(tmp)
            (root/'Cargo.toml').write_text('[package]\nname="a"\n')
            (root/'src').mkdir(); (root/'src/lib.rs').write_text('pub fn a() {}')
            a=bench.verify_source(root)
            b=bench.verify_source(root)
            self.assertEqual(a,b)
            self.assertEqual(a[1],2)
            (root/'src/lib.rs').write_text('pub fn b() {}')
            self.assertNotEqual(a[0],bench.verify_source(root)[0])

    def test_10_reject_missing_manifest(self):
        with tempfile.TemporaryDirectory() as tmp:
            with self.assertRaisesRegex(ValueError,'Cargo.toml'):
                bench.verify_source(Path(tmp))

    def test_11_reject_oversize(self):
        with tempfile.TemporaryDirectory() as tmp:
            root=Path(tmp)
            (root/'Cargo.toml').write_text('something')
            with self.assertRaisesRegex(ValueError,'larger'):
                bench.verify_source(root,1)

    def test_12_reject_symlink(self):
        with tempfile.TemporaryDirectory() as tmp:
            root=Path(tmp)
            (root/'Cargo.toml').write_text('something')
            (root/'b').symlink_to(root/'Cargo.toml')
            with self.assertRaisesRegex(ValueError,'symlink'):
                bench.verify_source(root)

    def test_13_ignored_target(self):
        with tempfile.TemporaryDirectory() as tmp:
            root=Path(tmp)
            (root/'Cargo.toml').write_text('a')
            (root/'target').mkdir(); (root/'target/massive').write_text('a'*10_000)
            self.assertEqual(bench.verify_source(root)[1],1)

    def test_14_file_allocations(self):
        with tempfile.TemporaryDirectory() as tmp:
            (Path(tmp)/'file').write_bytes(b'abc')
            d=bench.tree_usage(Path(tmp))
            self.assertEqual(d['logical_bytes'],3)
            self.assertEqual(d['file_count'],1)

    def test_15_disk_symlink_not_counted(self):
        with tempfile.TemporaryDirectory() as tmp:
            root=Path(tmp)
            (root/'file').write_text('abc')
            (root/'other').symlink_to(root/'file')
            self.assertEqual(bench.tree_usage(root)['logical_bytes'],3)

    def test_16_candidate_catalog_found(self):
        self.assertEqual(bench.validate_candidate('GO-CACHE-EXPLAIN')['id'],'GO-CACHE-EXPLAIN')

    def test_17_unknown_candidate_rejected(self):
        with self.assertRaisesRegex(ValueError,'unknown surgery ID'):
            bench.validate_candidate('FAKE-CANDIDATE')

    def test_18_comparison_success_gate(self):
        base=[sample('baseline', 10, 1, 200, 200) for _ in range(3)]
        cand=[sample('candidate', 8, 1, 190, 190) for _ in range(3)]
        r=bench.compare_runs(evidence(base,cand))
        self.assertEqual(r['verdict'],'CANDIDATE_FOR_REVIEW')
        self.assertFalse(r['reuse_authorized'])
        self.assertFalse(r['correctness_proven'])

    def test_19_too_few_repetitions(self):
        r=bench.compare_runs(evidence([sample('baseline',10,1,100,100)],
                                       [sample('candidate',5,1,50,50)]))
        self.assertEqual(r['verdict'],'INSUFFICIENT_EVIDENCE')

    def test_20_regression(self):
        base=[sample('baseline',10,1,100,100) for _ in range(3)]
        cand=[sample('candidate',9,1,200,200) for _ in range(3)]
        self.assertEqual(bench.compare_runs(evidence(base,cand))['verdict'],'REGRESSION_OR_TRADEOFF')

    def test_21_failed_build_has_no_gain(self):
        base=[sample('baseline',10,1,100,100) for _ in range(3)]
        cand=[sample('candidate',1,1,100,100,False) for _ in range(3)]
        self.assertEqual(bench.compare_runs(evidence(base,cand))['verdict'],'BUILD_FAILURE')

    def test_22_missing_variant(self):
        with self.assertRaisesRegex(ValueError,'both baseline'):
            bench.compare_runs(evidence([sample('baseline',1,1,1,1)],[]))

    def test_23_no_fake_claim_in_report(self):
        base=[sample('baseline',10,1,100,100) for _ in range(3)]
        cand=[sample('candidate',8,1,100,100) for _ in range(3)]
        e=evidence(base,cand); r=bench.compare_runs(e)
        md=bench.render_markdown(e,r)
        self.assertIn('No compiler-reuse authorization', md)
        self.assertIn('not measured', md)

    def test_24_no_overwrite_output(self):
        with tempfile.TemporaryDirectory() as tmp:
            with self.assertRaises(FileExistsError):
                bench.output_exclusive(Path(tmp))

    def test_25_path_nesting(self):
        with tempfile.TemporaryDirectory() as tmp:
            root=Path(tmp)
            self.assertTrue(bench.within(root/'a',root))
            self.assertFalse(bench.within(root.parent,root))

    def test_26_cli_offline_compare(self):
        with tempfile.TemporaryDirectory() as tmp:
            base=[sample('baseline',10,1,100,100) for _ in range(3)]
            cand=[sample('candidate',8,1,100,100) for _ in range(3)]
            path=Path(tmp)/'evidence.json'
            path.write_text(json.dumps(evidence(base,cand)))
            p=subprocess.run([sys.executable,str(SCRIPT),'compare','--evidence',str(path),'--json'],capture_output=True,text=True)
            self.assertEqual(p.returncode,0,p.stderr)
            self.assertEqual(json.loads(p.stdout)['verdict'],'CANDIDATE_FOR_REVIEW')

    def test_27_reject_bad_evidence_schema(self):
        with tempfile.TemporaryDirectory() as tmp:
            p=Path(tmp)/'bad.json'; p.write_text('{"schema_version": 9}')
            r=subprocess.run([sys.executable,str(SCRIPT),'compare','--evidence',str(p)],capture_output=True,text=True)
            self.assertEqual(r.returncode,2)

    def test_28_full_isolated_fake_cargo_run(self):
        with tempfile.TemporaryDirectory() as tmp:
            root=Path(tmp)
            projects=[]
            for label in ('baseline','candidate'):
                proj=root/label; proj.mkdir()
                (proj/'Cargo.toml').write_text('[package]\nname="a"\nversion="0.1.0"\nedition="2021"\n')
                (proj/'Cargo.lock').write_text('version = 3\n')
                (proj/'src').mkdir(); (proj/'src/main.rs').write_text('fn main() {}')
                projects.append(proj)
            fake=root/'cargo-fake'
            fake.write_text('''#!/usr/bin/env python3
import json,os,pathlib,sys
if '--version' in sys.argv:
 print('cargo 1.100.0-fake'); sys.exit(0)
target=pathlib.Path(os.environ['CARGO_TARGET_DIR'])
target.mkdir(exist_ok=True,parents=True)
marker=target/'marker'
fresh=marker.exists()
marker.write_bytes(b'build artifacts')
print(json.dumps({'reason':'compiler-artifact','package_id':'fake','target':{'name':'fake','kind':['bin']},'fresh':fresh}))
print(json.dumps({'reason':'build-finished','success':True}))
''')
            fake.chmod(0o755)
            if os.name == 'nt':
                # Windows CreateProcess does not execute POSIX Python shebangs.
                py_fake = root / 'cargo_fake.py'
                fake.rename(py_fake)
                fake = root / 'cargo-fake.cmd'
                fake.write_text('@echo off\r\n"' + sys.executable + '" "' + str(py_fake) + '" %*\r\n')
            output=root/'result'
            args=[sys.executable,str(SCRIPT),'bench','--baseline',str(projects[0]),
                  '--candidate',str(projects[1]),'--output',str(output),
                  '--cargo',str(fake),'--repeats','2','--min-repeats','2',
                  '--candidate-id','GO-CACHE-EXPLAIN']
            result=subprocess.run(args,capture_output=True,text=True,timeout=30)
            self.assertEqual(result.returncode,0,result.stderr)
            self.assertTrue((output/'evidence.json').exists())
            self.assertTrue((output/'summary.json').exists())
            self.assertTrue((output/'report.md').exists())
            data=json.loads((output/'evidence.json').read_text())
            self.assertEqual(len(data['samples']),4)
            for s in data['samples']:
                self.assertEqual(s['cold']['events']['compiled'],1)
                self.assertEqual(s['warm']['events']['fresh'],1)
            self.assertFalse((projects[0]/'target').exists())
            self.assertFalse((projects[1]/'target').exists())
            again=subprocess.run(args,capture_output=True,text=True)
            self.assertEqual(again.returncode,2)
            self.assertIn('already exists',again.stderr)

    def test_29_identical_sources_are_control(self):
        base=[sample('baseline',10,1,100,100) for _ in range(3)]
        cand=[sample('candidate',5,1,100,100) for _ in range(3)]
        data=evidence(base,cand)
        data['sources']={'baseline':{'sha256':'abc'},'candidate':{'sha256':'abc'}}
        self.assertEqual(bench.compare_runs(data)['verdict'],'IDENTICAL_SOURCES_CONTROL')

    def test_30_lockfile_confound(self):
        base=[sample('baseline',10,1,100,100) for _ in range(3)]
        cand=[sample('candidate',5,1,100,100) for _ in range(3)]
        data=evidence(base,cand)
        data['lockfile_identical']=False
        self.assertEqual(bench.compare_runs(data)['verdict'],'CONFOUNDED_LOCKFILE')

    def test_31_hashed_package_id_does_not_expose_paths(self):
        raw=json.dumps({'reason':'compiler-artifact','package_id':'path+file:///private/secret',
                        'target':{'name':'app'},'fresh':False})
        result=bench.parse_cargo_lines(raw)
        self.assertNotIn('/private/secret',json.dumps(result))
        self.assertEqual(len(result['artifacts'][0]['package_id_hash']),16)

    def test_32_executable_version_fallback(self):
        self.assertEqual(bench.compiler_version('not-a-real-executable-crust-14'),'unavailable')

if __name__ == '__main__':
    unittest.main()
