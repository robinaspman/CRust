"""CRust 20 offline contract tests; do not require Rust/cargo or external network."""
import importlib.util
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest import mock

MODULE = Path(__file__).resolve().parents[1] / 'crust_public_hash_bridge.py'
spec = importlib.util.spec_from_file_location('crust_public_hash_bridge', MODULE)
crust = importlib.util.module_from_spec(spec)
spec.loader.exec_module(crust)

CTX = {"crate": "core", "target": "x86_64-unknown-linux-gnu", "profile": "dev",
       "features": "default", "compiler_flags_id": "abc123"}
HASH1, HASH2 = 'a' * 32, 'b' * 32


def record(value=HASH1, *, compiler='rustc version one', context=None, artifact='c'*64, exit_code=0):
    return crust.build_record(artifact_digest=artifact, compiler_version=compiler,
                              inspection_output=f'public_hash: {value}\n',
                              inspection_rc=exit_code, context=context or CTX)


class ParseHashTests(unittest.TestCase):
    def test_colon(self): self.assertEqual(crust.parse_hash('public_hash: 0x' + HASH1)[0], HASH1)
    def test_equals(self): self.assertEqual(crust.parse_hash('Public API Hash = ' + HASH1)[0], HASH1)
    def test_dash(self): self.assertEqual(crust.parse_hash('public-api-hash: ' + HASH1)[0], HASH1)
    def test_lower_case(self): self.assertEqual(crust.parse_hash('public hash: ' + 'A'*32)[0], HASH1)
    def test_short_rejected(self): self.assertIsNone(crust.parse_hash('public_hash: abc')[0])
    def test_unrelated_hash_rejected(self): self.assertIsNone(crust.parse_hash('crate_hash: ' + HASH1)[0])
    def test_unlabeled_hex_rejected(self): self.assertIsNone(crust.parse_hash(HASH1)[0])
    def test_conflicting_hashes(self):
        self.assertEqual(crust.parse_hash('public_hash: '+HASH1+'\npublic hash: '+HASH2)[1], 'ambiguous_multiple_public_hashes')
    def test_equivalent_repeated_hash(self): self.assertEqual(crust.parse_hash('public_hash: '+HASH1+'\npublic_hash: '+HASH1)[0], HASH1)


class EvidenceTests(unittest.TestCase):
    def test_roundtrip(self): crust.verify_record(record())
    def test_verified_record_mutation_detected(self):
        data = record(); data['artifact_sha256'] = 'f'*64
        with self.assertRaises(ValueError): crust.verify_record(data)
    def test_reuse_claim_rejected(self):
        data = record(); data['recompilation_reuse_authorized'] = True
        with self.assertRaises(ValueError): crust.verify_record(data)
    def test_missing_context_rejected(self):
        with self.assertRaises(ValueError): record(context={'crate':'core'})
    def test_bad_context_rejected(self):
        with self.assertRaises(ValueError): record(context={**CTX,'features':'x\nsecret'})
    def test_failed_compiler_carries_no_hash(self):
        data=record(exit_code=1)
        self.assertIsNone(data['public_hash']); self.assertEqual(data['parse_status'],'compiler_inspection_failed')
    def test_no_hash_is_not_equivalent(self):
        data=crust.build_record(artifact_digest='c'*64,compiler_version='rustc version one',
                  inspection_output='compiler error',inspection_rc=0,context=CTX)
        self.assertEqual(crust.compare_records(data,data)['finding'],'NO_COMPARABLE_COMPILER_HASH')
    def test_same_hash_is_not_reuse_permission(self):
        result=crust.compare_records(record(HASH1),record(HASH1,artifact='d'*64))
        self.assertEqual(result['finding'],'MATCHING_EXPERIMENTAL_COMPILER_HASH')
        self.assertFalse(result['recompilation_reuse_authorized'])
    def test_changed_hash(self):
        self.assertEqual(crust.compare_records(record(HASH1),record(HASH2))['finding'],
                         'CHANGED_EXPERIMENTAL_COMPILER_HASH')
    def test_compiler_mismatch(self):
        self.assertEqual(crust.compare_records(record(),record(compiler='other'))['finding'],
                         'INCOMPARABLE_BUILD_CONTEXT')
    def test_target_mismatch(self):
        self.assertEqual(crust.compare_records(record(), record(context={**CTX,'target':'wasm32'}))['finding'],
                         'INCOMPARABLE_BUILD_CONTEXT')
    def test_feature_mismatch(self):
        self.assertEqual(crust.compare_records(record(), record(context={**CTX,'features':'extra'}))['finding'],
                         'INCOMPARABLE_BUILD_CONTEXT')
    def test_markdown_reuse_warning(self): self.assertIn('No compilation reuse', crust.markdown(crust.compare_records(record(),record())))
    def test_write_and_read_record(self):
        with tempfile.TemporaryDirectory() as temp:
            path=Path(temp)/'record.json'; crust.save_new(path,record()); self.assertEqual(crust.read_record(path)['schema_version'],20)
    def test_refuse_overwrite(self):
        with tempfile.TemporaryDirectory() as temp:
            path=Path(temp)/'record.json'; crust.save_new(path,record())
            with self.assertRaises(FileExistsError): crust.save_new(path,record())
    def test_refuse_symlink_record(self):
        with tempfile.TemporaryDirectory() as temp:
            path=Path(temp)/'record.json'; crust.save_new(path,record()); alias=Path(temp)/'alias.json'
            try: alias.symlink_to(path)
            except OSError: self.skipTest('symlinks unavailable on this system')
            with self.assertRaises(ValueError): crust.read_record(alias)
    def test_refuse_invalid_hash_length(self):
        data=record(); data['public_hash']='ab'
        data['record_sha256']=crust.digest(crust.canonical({k:v for k,v in data.items() if k != 'record_sha256'}))
        with self.assertRaises(ValueError): crust.verify_record(data)


class CollectionTests(unittest.TestCase):
    def test_artifact_file_hash(self):
        with tempfile.TemporaryDirectory() as temp:
            artifact=Path(temp)/'libx.rmeta'; artifact.write_bytes(b'hello rust')
            _, val=crust.safe_artifact(artifact); self.assertEqual(val,crust.digest(b'hello rust'))
    def test_refuse_non_rust_artifact(self):
        with tempfile.TemporaryDirectory() as temp:
            p=Path(temp)/'x.exe'; p.write_bytes(b'exe')
            with self.assertRaises(ValueError): crust.safe_artifact(p)
    def test_refuse_symlink_artifact(self):
        with tempfile.TemporaryDirectory() as temp:
            p=Path(temp)/'real.rmeta'; p.write_bytes(b'hi')
            link=Path(temp)/'fake.rmeta'
            try: link.symlink_to(p)
            except OSError: self.skipTest('symlinks unavailable on this system')
            with self.assertRaises(ValueError): crust.safe_artifact(link)
    def test_collect_fake_compiler_output(self):
        with tempfile.TemporaryDirectory() as temp:
            p=Path(temp)/'libx.rmeta';p.write_bytes(b'bytes')
            def fake(command, timeout):
                if '--version' in command:
                    return subprocess.CompletedProcess(command,0,b'rustc experimental 1.0\n',b'')
                self.assertEqual(command[1:3],['-Z','ls=public_hash'])
                return subprocess.CompletedProcess(command,0,b'public_hash: '+HASH1.encode()+b'\n',b'')
            with mock.patch.object(crust, 'run_compiler', side_effect=fake):
                result=crust.collect(p,compiler='fake',timeout=5,context=CTX)
            crust.verify_record(result)
            self.assertEqual(result['public_hash'],HASH1)
    def test_unavailable_experimental_command_fails_closed(self):
        with tempfile.TemporaryDirectory() as temp:
            p=Path(temp)/'libx.rmeta';p.write_bytes(b'bytes')
            responses=[subprocess.CompletedProcess([],0,b'rustc stable\n',b''),
                       subprocess.CompletedProcess([],1,b'',b'unknown -Zls option')]
            with mock.patch.object(crust, 'run_compiler',side_effect=responses):
                result=crust.collect(p,compiler='fake',timeout=5,context=CTX)
            self.assertIsNone(result['public_hash']);self.assertFalse(result['recompilation_reuse_authorized'])
    def test_probe_not_authenticated(self):
        responses=[subprocess.CompletedProcess([],0,b'rustc nightly\n',b''),
                  subprocess.CompletedProcess([],0,b'-Z public-api-hash\n-Z ls\n',b'')]
        with mock.patch.object(crust,'run_compiler',side_effect=responses):
            result=crust.run_probe('fake',5)
        self.assertTrue(result['experimental_flag_advertised']);self.assertFalse(result['recompilation_reuse_authorized'])
    def test_probe_missing_compiler(self):
        with mock.patch.object(crust,'run_compiler',side_effect=FileNotFoundError):
            self.assertFalse(crust.run_probe('missing',5)['compiler_usable'])
    def test_command_line_verify(self):
        with tempfile.TemporaryDirectory() as temp:
            file=Path(temp)/'before.json';crust.save_new(file,record())
            self.assertEqual(crust.cli(['verify','--record',str(file)]),0)
    def test_command_line_compare(self):
        with tempfile.TemporaryDirectory() as temp:
            before=Path(temp)/'b.json';after=Path(temp)/'a.json'
            crust.save_new(before,record());crust.save_new(after,record(HASH2))
            out=Path(temp)/'report'
            self.assertEqual(crust.cli(['compare','--before',str(before),'--after',str(after),'--output',str(out)]),0)
            self.assertEqual(json.loads((out/'comparison.json').read_text())['finding'],'CHANGED_EXPERIMENTAL_COMPILER_HASH')
            self.assertIn('compilation reuse', (out/'comparison.md').read_text())
    def test_cli_no_overwrite_dir(self):
        with tempfile.TemporaryDirectory() as temp:
            before=Path(temp)/'b.json';after=Path(temp)/'a.json'; crust.save_new(before,record());crust.save_new(after,record())
            self.assertEqual(crust.cli(['compare','--before',str(before),'--after',str(after),'--output',temp]),2)


if __name__ == '__main__': unittest.main()
