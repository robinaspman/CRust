"""Offline CRust 17 tests: simulated compiler / Cargo, no Rust installed."""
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
import crust_rustc_trace as trace
import crust_surgery_bench as bench


@unittest.skipIf(os.name == "nt", "POSIX-only executable fake rustc harness")
class WrapperTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        self.events = self.root / "traces"
        self.events.mkdir()
        self.fake_rustc = self.root / "fake-rustc"
        self.fake_rustc.write_text("#!/usr/bin/env python3\nimport sys\nprint('compiler-stdout')\n"
                                   "sys.exit(9 if '--fail' in sys.argv else 0)\n")
        self.fake_rustc.chmod(0o755)

    def run_wrapper(self, args=None, trace_dir=True):
        env = os.environ.copy()
        env.pop("CRUST_RUSTC_TRACE_DIR", None)
        if trace_dir:
            env["CRUST_RUSTC_TRACE_DIR"] = str(self.events)
        return subprocess.run([sys.executable, str(Path(trace.__file__)),
                               str(self.fake_rustc), *(args or ["--crate-name", "private_project", "--crate-type=lib"])],
                              capture_output=True, text=True, env=env)

    def test_records_success_and_redacts_name(self):
        call = self.run_wrapper()
        self.assertEqual(call.returncode, 0)
        self.assertEqual(call.stdout.strip(), "compiler-stdout")
        ev = trace.read_events(self.events)
        self.assertEqual(len(ev), 1)
        self.assertTrue(ev[0]["success"])
        self.assertEqual(ev[0]["crate_type"], "lib")
        self.assertNotIn("private_project", json.dumps(ev))
        self.assertNotIn(str(self.root), json.dumps(ev))

    def test_preserves_nonzero_compiler_failure(self):
        call = self.run_wrapper(["--crate-name=x", "--fail"])
        self.assertEqual(call.returncode, 9)
        e = trace.read_events(self.events)[0]
        self.assertEqual(e["exit_code"], 9)
        self.assertEqual(trace.summarize(self.events)["failed_invocations"], 1)

    def test_does_not_instrument_without_opt_in(self):
        self.assertEqual(self.run_wrapper(trace_dir=False).returncode, 0)
        self.assertEqual(trace.read_events(self.events), [])

    def test_probe_is_distinct_from_compilation(self):
        self.assertEqual(self.run_wrapper(["--version"]).returncode, 0)
        s = trace.summarize(self.events)
        self.assertEqual(s["compiler_probes"], 1)
        self.assertEqual(s["crate_compilations"], 0)

    def test_missing_rustc_fails_closed(self):
        with mock.patch.dict(os.environ, {"CRUST_RUSTC_TRACE_DIR": str(self.events)}):
            self.assertEqual(trace.wrapped_rustc([str(self.root / "missing")]), 127)
        self.assertEqual(trace.summarize(self.events)["failed_invocations"], 1)

    def test_invalid_trace_dir_rejects_build(self):
        with mock.patch.dict(os.environ, {"CRUST_RUSTC_TRACE_DIR": str(self.root / "missing")}):
            self.assertEqual(trace.wrapped_rustc([str(self.fake_rustc)]), 2)

    def test_unable_to_write_evidence_fails_closed(self):
        with mock.patch.dict(os.environ, {"CRUST_RUSTC_TRACE_DIR": str(self.events)}):
            with mock.patch.object(trace, "save_event", side_effect=OSError("failed")):
                self.assertEqual(trace.wrapped_rustc([str(self.fake_rustc)]), 3)

    def test_bad_trace_event_refused(self):
        (self.events / "bad.json").write_text('{"schema_version":1,"success":true}')
        with self.assertRaisesRegex(ValueError, "malformed"):
            trace.summarize(self.events)

    def test_partial_trace_refused(self):
        (self.events / "partial.tmp").write_text("{}")
        with self.assertRaisesRegex(ValueError, "partial"):
            trace.read_events(self.events)

    def test_existing_unexpected_file_refused(self):
        (self.events / "unexpected.txt").write_text("unexpected")
        with self.assertRaisesRegex(ValueError, "unknown file"):
            trace.read_events(self.events)

    def test_many_compilations_summarize(self):
        self.run_wrapper(["--crate-name", "a"])
        self.run_wrapper(["--crate-name", "a"])
        self.run_wrapper(["--crate-name", "b"])
        results = trace.summarize(self.events)
        self.assertEqual(results["crate_compilations"], 3)
        self.assertEqual(len(results["slowest_crates"]), 2)
        self.assertFalse(results["compiler_reuse_authorized"])

    def test_cli_summary(self):
        self.run_wrapper()
        proc = subprocess.run([sys.executable, str(Path(trace.__file__)),
                               "summarize", "--dir", str(self.events), "--json"],
                              capture_output=True, text=True)
        self.assertEqual(proc.returncode, 0, proc.stderr)
        self.assertEqual(json.loads(proc.stdout)["crate_compilations"], 1)


@unittest.skipIf(os.name == "nt", "POSIX-only fake Cargo test")
class FakeCargoIntegration(unittest.TestCase):
    def test_cargo_build_with_instrumented_compiler(self):
        with tempfile.TemporaryDirectory() as d:
            root = Path(d)
            staged = root / "project"
            staged.mkdir()
            (staged / "Cargo.toml").write_text('[package]\nname="test"\nversion="0.1.0"\n')
            target = root / "target"
            traces = root / "trace-evidence"
            fake_rustc = root / "fake-rustc"
            fake_rustc.write_text("#!/usr/bin/env python3\n")
            fake_rustc.chmod(0o755)
            cargo = root / "fake-cargo"
            cargo.write_text('''#!/usr/bin/env python3
import json, os, pathlib, subprocess, sys
if '--version' in sys.argv:
    print('cargo test'); sys.exit(0)
target = pathlib.Path(os.environ['CARGO_TARGET_DIR'])
target.mkdir(exist_ok=True, parents=True)
if not (target / 'marker').exists():
    subprocess.check_call([os.environ['RUSTC_WRAPPER'], os.environ['FAKE_RUSTC'],
        '--crate-name', 'demo_crate', '--crate-type', 'lib'])
    (target / 'marker').write_text('x')
    fresh = False
else:
    fresh = True
print(json.dumps({'reason':'compiler-artifact','package_id':'private',
 'target':{'name':'demo_crate','kind':['lib']},'fresh':fresh}))
print(json.dumps({'reason':'build-finished','success':True}))
''')
            cargo.chmod(0o755)
            with mock.patch.dict(os.environ, {"FAKE_RUSTC": str(fake_rustc)}, clear=False):
                cold = bench.one_build(str(cargo), staged, target, "build", True, 1, 10, traces)
            self.assertTrue(cold["cargo_success"])
            self.assertEqual(cold["events"]["compiled"], 1)
            self.assertEqual(cold["rustc_trace"]["crate_compilations"], 1)
            self.assertEqual(len(trace.read_events(traces)), 1)
            self.assertFalse(cold["rustc_trace"]["compiler_reuse_authorized"])

    def test_ab_benchmark_integrates_real_wrapper_events(self):
        with tempfile.TemporaryDirectory() as d:
            root = Path(d)
            sources = []
            for label, value in (("baseline", "1"), ("candidate", "2")):
                project = root / label
                (project / "src").mkdir(parents=True)
                (project / "Cargo.toml").write_text('[package]\nname="demo"\nversion="0.1.0"\n')
                (project / "Cargo.lock").write_text('version = 3\n')
                (project / "src/main.rs").write_text(f'fn main() {{ println!("{value}"); }}')
                sources.append(project)
            fake_rustc = root / "rustc-fake"
            fake_rustc.write_text("#!/usr/bin/env python3\n")
            fake_rustc.chmod(0o755)
            fake_cargo = root / "cargo-fake"
            fake_cargo.write_text('''#!/usr/bin/env python3
import json, os, pathlib, subprocess, sys
if '--version' in sys.argv:
    print('cargo 17-test'); sys.exit(0)
target = pathlib.Path(os.environ['CARGO_TARGET_DIR'])
target.mkdir(exist_ok=True, parents=True)
fresh = (target / 'marker').exists()
if not fresh:
    subprocess.check_call([os.environ['RUSTC_WRAPPER'], os.environ['FAKE_RUSTC'],
        '--crate-name', 'demo_crate'])
    (target / 'marker').write_text('built')
print(json.dumps({'reason':'compiler-artifact','package_id':'test',
    'target':{'name':'demo_crate','kind':['bin']},'fresh':fresh}))
print(json.dumps({'reason':'build-finished','success':True}))
''')
            fake_cargo.chmod(0o755)
            args = argparse.Namespace(
                baseline=sources[0], candidate=sources[1], output=root / "result",
                candidate_id=None, repeats=1, min_repeats=1, operation="build",
                cargo=str(fake_cargo), jobs=None, allow_network=False,
                allow_lockfile_difference=False, max_source_gib=1.0,
                min_speed_gain=5.0, max_regression=5.0, timeout=15,
                trace_rustc=True)
            with mock.patch.dict(os.environ, {"FAKE_RUSTC": str(fake_rustc)}, clear=False):
                result = bench.run_benchmark(args)
            evidence = json.loads((root / "result/evidence.json").read_text())
            self.assertTrue(evidence["rustc_wrapper_trace_enabled"])
            self.assertEqual(len(evidence["samples"]), 2)
            self.assertTrue(all(s["cold"]["rustc_trace"]["crate_compilations"] == 1
                                for s in evidence["samples"]))
            self.assertTrue(all(s["warm"]["rustc_trace"]["crate_compilations"] == 0
                                for s in evidence["samples"]))
            self.assertFalse(evidence["compiler_reuse_authorized"])
            self.assertIsInstance(result, dict)

    def test_existing_wrapper_not_overwritten(self):
        with tempfile.TemporaryDirectory() as d:
            root = Path(d)
            with mock.patch.dict(os.environ, {"RUSTC_WRAPPER": "existing-wrapper"}):
                with self.assertRaisesRegex(ValueError, "existing RUSTC_WRAPPER"):
                    bench.one_build("cargo", root, root / "target", "build", True, None, 1,
                                    root / "trace")
            self.assertFalse((root / "trace").exists())



class JobserverInheritance(unittest.TestCase):
    def test_wrapped_rustc_keeps_inheritable_descriptors(self):
        # Cargo hands rustc its jobserver as inherited fds; the wrapper must not close them (CRust 23.1)
        import crust_rustc_trace as tr
        with tempfile.TemporaryDirectory() as d:
            read_fd, write_fd = os.pipe()
            os.set_inheritable(write_fd, True)
            fake = Path(d) / "fake-rustc"
            fake.write_text(f"#!/bin/sh\nprintf ok >&{write_fd}\n")
            fake.chmod(0o755)
            try:
                status = tr.wrapped_rustc([str(fake), "--crate-name", "x"])
            finally:
                os.close(write_fd)
            got = os.read(read_fd, 16)
            os.close(read_fd)
            self.assertEqual(status, 0)
            self.assertEqual(got, b"ok")

if __name__ == "__main__":
    unittest.main()
