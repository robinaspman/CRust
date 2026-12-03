import json
import os
from pathlib import Path
import sys
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import crust_artifact_cache as cache  # noqa: E402
import crust_artifact_identity as ident  # noqa: E402


def _pkg(root, name, deps=()):
    folder = root / name
    (folder / "src").mkdir(parents=True)
    (folder / "Cargo.toml").write_text(f'[package]\nname="{name}"\nversion="0.1.0"\n')
    (folder / "src" / "lib.rs").write_text(f"pub fn {name}() {{}}\n")
    return {"id": f"path+file://{folder}#{name}@0.1.0", "name": name, "version": "0.1.0",
            "source": None, "manifest_path": str(folder / "Cargo.toml")}


class Workspace:
    def __init__(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.root = Path(self.tmp.name) / "ws"
        self.root.mkdir()
        (self.root / "Cargo.toml").write_text('[workspace]\nmembers=["a","b","c"]\n[profile.dev]\ndebug=0\n')
        (self.root / "Cargo.lock").write_text("version = 4\n")
        a, b, c = (_pkg(self.root, n) for n in "abc")
        reg = {"id": "registry+https://github.com/rust-lang/crates.io-index#serde@1.0.0", "name": "serde",
               "version": "1.0.0", "source": "registry+https://github.com/rust-lang/crates.io-index",
               "manifest_path": "/nowhere/serde/Cargo.toml"}
        edge = lambda pkg, kind=None: {"pkg": pkg["id"], "dep_kinds": [{"kind": kind}]}  # noqa: E731
        self.meta = {
            "packages": [a, b, c, reg], "workspace_members": [a["id"], b["id"], c["id"]],
            "workspace_root": str(self.root),
            "resolve": {"nodes": [
                {"id": a["id"], "deps": [edge(b), edge(reg), edge(c, "dev")]},
                {"id": b["id"], "deps": []}, {"id": c["id"], "deps": []}, {"id": reg["id"], "deps": []}]},
        }
        self.metadata = Path(self.tmp.name) / "meta.json"
        self.metadata.write_text(json.dumps(self.meta))
        self.rustc = Path(self.tmp.name) / "fake-rustc"
        self.rustc.write_text("#!/bin/sh\nprintf 'rustc 1.99.0 (abc 2026-11-30)\\nbinary: rustc\\n"
                              "commit-hash: abc\\nhost: x86_64-unknown-linux-gnu\\nrelease: 1.99.0\\n"
                              "LLVM version: 21.1\\n'\n")
        self.rustc.chmod(0o755)
        self.env = {"RUSTFLAGS": "-C target-cpu=native", "HOME": self.tmp.name, "CARGO_HOME": self.tmp.name}

    def derive(self, **kw):
        kw.setdefault("env", self.env)
        return ident.derive(self.root / "Cargo.toml", "a", metadata_file=self.metadata,
                            rustc=str(self.rustc), **kw)


class DeriveTests(unittest.TestCase):
    def setUp(self):
        self.ws = Workspace()
        self.addCleanup(self.ws.tmp.cleanup)

    def test_context_is_valid_and_from_rustc(self):
        res = self.ws.derive()
        ctx = res["context"]
        cache._validate_context(ctx)
        self.assertEqual(ctx["crate"], "a@0.1.0")
        self.assertIn("rustc 1.99.0", ctx["rustc_version"])
        self.assertIn("commit-hash=abc", ctx["rustc_version"])
        self.assertEqual(ctx["target"], "x86_64-unknown-linux-gnu")
        self.assertEqual(ctx["features"], "default")
        self.assertFalse(res["evidence"]["reuse_authorized"])
        self.assertEqual(list(res["evidence"]["dependencies"]["path_packages"]), ["b@0.1.0"])

    def test_stable_across_runs(self):
        self.assertEqual(self.ws.derive()["context_hash"], self.ws.derive()["context_hash"])

    def test_source_edit_changes_only_source(self):
        before = self.ws.derive()
        (self.ws.root / "a" / "src" / "lib.rs").write_text("pub fn a() { let _ = 1; }\n")
        after = self.ws.derive()
        self.assertEqual(ident.compare(before, after)["differ"], ["source_sha256"])

    def test_path_dependency_edit_is_named(self):
        before = self.ws.derive()
        (self.ws.root / "b" / "src" / "lib.rs").write_text("pub fn b2() {}\n")
        cmp = ident.compare(before, self.ws.derive())
        self.assertEqual(cmp["differ"], ["dependencies_sha256"])
        self.assertEqual(cmp["path_packages_changed"], ["b@0.1.0"])
        self.assertFalse(cmp["lockfile_changed"])

    def test_dev_dependency_only_counts_for_tests(self):
        before = self.ws.derive()
        (self.ws.root / "c" / "src" / "lib.rs").write_text("pub fn c2() {}\n")
        self.assertTrue(ident.compare(before, self.ws.derive())["same_identity"])
        self.assertIn("c@0.1.0", self.ws.derive(tests=True)["evidence"]["dependencies"]["path_packages"])

    def test_flags_and_profiles_change_flag_hash(self):
        before = self.ws.derive()
        env = dict(self.ws.env, RUSTFLAGS="-C opt-level=1")
        self.assertEqual(ident.compare(before, self.ws.derive(env=env))["differ"], ["rustflags_sha256"])
        (self.ws.root / ".cargo").mkdir()
        (self.ws.root / ".cargo" / "config.toml").write_text("[build]\njobs=2\n")
        cmp = ident.compare(before, self.ws.derive())
        self.assertEqual(cmp["differ"], ["rustflags_sha256"])
        self.assertEqual(len(cmp["flag_inputs"]["configs"]), 1)

    def test_nested_package_excluded_from_parent(self):
        nested = _pkg(self.ws.root / "a", "inner")
        self.ws.meta["packages"].append(nested)
        self.ws.metadata.write_text(json.dumps(self.ws.meta))
        before = self.ws.derive()
        (self.ws.root / "a" / "inner" / "src" / "lib.rs").write_text("pub fn changed() {}\n")
        self.assertTrue(ident.compare(before, self.ws.derive())["same_identity"])

    def test_features_label(self):
        self.assertEqual(ident.features_label(["b,a", "a"], False, False), "default:a,b")
        self.assertEqual(ident.features_label([], True, False), "no-default")
        self.assertEqual(ident.features_label(["x"], False, True), "all-features")

    def test_missing_lockfile_and_package_fail_closed(self):
        with self.assertRaises(ident.IdentityError):
            ident.derive(self.ws.root / "Cargo.toml", "nope", metadata_file=self.ws.metadata,
                         rustc=str(self.ws.rustc), env=self.ws.env)
        (self.ws.root / "Cargo.lock").unlink()
        with self.assertRaises(ident.IdentityError):
            self.ws.derive()

    def test_cli_round_trip_into_store(self):
        out = Path(self.ws.tmp.name) / "ctx.json"
        evidence = Path(self.ws.tmp.name) / "ev.json"
        old = dict(os.environ)
        try:
            os.environ.update(self.ws.env)
            rc = ident.main(["derive", "--manifest-path", str(self.ws.root / "Cargo.toml"), "-p", "a",
                             "--metadata", str(self.ws.metadata), "--rustc", str(self.ws.rustc),
                             "--out", str(out), "--evidence-out", str(evidence)])
        finally:
            os.environ.clear()
            os.environ.update(old)
        self.assertEqual(rc, 0)
        ctx = cache.read_context(out)
        store = Path(self.ws.tmp.name) / "store"
        artifact = self.ws.root / "a" / "src" / "lib.rs"
        cache.put(store, artifact, ctx)
        got = Path(self.ws.tmp.name) / "got.rs"
        cache.get(store, ctx, got)
        self.assertEqual(got.read_bytes(), artifact.read_bytes())
        self.assertEqual(ident.main(["compare", str(evidence), str(evidence)]), 0)
        with self.assertRaises(FileExistsError):
            ident._write_exclusive(out, ctx)


class AttestTests(unittest.TestCase):
    def setUp(self):
        import crust_rustc_trace as trace
        self.trace = trace
        self.ws = Workspace()
        self.addCleanup(self.ws.tmp.cleanup)
        self.derived = self.ws.derive()

    def _event(self, folder, meta="1a2b3c4d5e6f7a8b", feats=("default",), target=None, name="a"):
        argv = ["--crate-name", name, "--crate-type", "lib", "-C", f"metadata={meta}", "-C", "opt-level=0"]
        argv += [x for f in feats for x in ("--cfg", f'feature="{f}"')]
        if target:
            argv += ["--target", target]
        ev = {"schema_version": 1, **self.trace.classify(argv), "elapsed_ms": 1.0, "exit_code": 0, "success": True}
        folder.mkdir(exist_ok=True)
        self.trace.save_event(folder, ev)
        return ev

    def test_classify_keeps_only_hashes_and_tokens(self):
        ev = self._event(Path(self.ws.tmp.name) / "t0", target="x86_64-unknown-linux-gnu")
        self.assertEqual(ev["cargo_metadata"], "1a2b3c4d5e6f7a8b")
        self.assertEqual(ev["opt_level"], "0")
        self.assertEqual(len(ev["features_sha256"]), 64)
        self.assertNotIn("default", json.dumps(ev))
        self.assertEqual(len(self.trace.read_events(Path(self.ws.tmp.name) / "t0")), 1)

    def test_bad_attestation_field_is_refused(self):
        folder = Path(self.ws.tmp.name) / "bad"
        folder.mkdir()
        (folder / "x.json").write_text(json.dumps({"schema_version": 1, "crate_id": None, "is_probe": True,
            "elapsed_ms": 1, "exit_code": 0, "success": True, "cargo_metadata": "../etc"}))
        with self.assertRaises(ValueError):
            self.trace.read_events(folder)

    def test_attest_pairs_and_detects_missed_input(self):
        t1, t2 = Path(self.ws.tmp.name) / "t1", Path(self.ws.tmp.name) / "t2"
        self._event(t1)
        self._event(t1, name="b", meta="ffff")  # another crate: ignored
        first = ident.attest(self.derived, t1)
        self.assertTrue(first["consistent"])
        self.assertEqual([u["cargo_metadata"] for u in first["units"]], ["1a2b3c4d5e6f7a8b"])
        self._event(t2, meta="9999999999999999")  # Cargo changed the unit, derived inputs did not
        second = ident.attest(self.derived, t2)
        cmp = ident.compare_attested(first, second)
        self.assertTrue(cmp["same_identity"])
        self.assertTrue(cmp["missed_input"])
        self.assertFalse(cmp["same_attested"])
        self.assertTrue(ident.compare_attested(first, ident.attest(self.derived, t1))["same_attested"])

    def test_attest_flags_target_mismatch_and_missing_crate(self):
        t3 = Path(self.ws.tmp.name) / "t3"
        self._event(t3, target="aarch64-unknown-linux-gnu")
        res = ident.attest(self.derived, t3)
        self.assertFalse(res["consistent"])
        self.assertIn("aarch64", res["problems"][0])
        t4 = Path(self.ws.tmp.name) / "t4"
        self._event(t4, name="zzz")
        with self.assertRaises(ident.IdentityError):
            ident.attest(self.derived, t4)


class SnapshotTests(unittest.TestCase):
    def setUp(self):
        self.ws = Workspace()
        self.addCleanup(self.ws.tmp.cleanup)

    def snap(self):
        return ident.snapshot(self.ws.root / "Cargo.toml", metadata_file=self.ws.metadata,
                              rustc=str(self.ws.rustc), env=self.ws.env)

    def test_snapshot_matches_single_derive(self):
        snap = self.snap()
        self.assertEqual(sorted(snap["crates"]), ["a@0.1.0", "b@0.1.0", "c@0.1.0"])
        self.assertEqual(snap["crates"]["a@0.1.0"]["hash"], self.ws.derive()["context_hash"])
        self.assertFalse(snap["reuse_authorized"])

    def test_hit_rate_splits_own_edits_from_cascades(self):
        before = self.snap()
        (self.ws.root / "b" / "src" / "lib.rs").write_text("pub fn b3() {}\n")
        res = ident.hit_rate(before, self.snap())
        self.assertEqual((res["crates"], res["hits"]), (3, 1))
        self.assertEqual(res["missed_own_source"], ["b@0.1.0"])
        self.assertEqual(res["missed_cascade_only"], ["a@0.1.0"])
        self.assertAlmostEqual(res["hit_rate"], 0.3333, places=3)

    def test_git_listing_gives_the_same_digest(self):
        import shutil
        import subprocess
        if shutil.which("git") is None:
            self.skipTest("git missing")
        root = self.ws.root
        subprocess.run(["git", "init", "-q", str(root)], check=True)
        (root / ".gitignore").write_text("*.log\n")
        (root / "a" / "noise.log").write_text("ignored")
        (root / "a" / "new.rs").write_text("// untracked but not ignored\n")
        listing = ident.GitListing(root)
        nested = ident._package_dirs(self.ws.meta)
        with_listing = ident.tree_digest(root / "a", nested, listing)
        alone = ident.tree_digest(root / "a", nested)
        self.assertEqual(with_listing, alone)
        self.assertEqual(with_listing["listing"], "git")
        self.assertEqual(with_listing["files"], 3)  # Cargo.toml, src/lib.rs, new.rs; noise.log ignored
        self.assertEqual(listing.under(Path("/elsewhere")), None)


class BuildScopeTests(unittest.TestCase):
    def setUp(self):
        self.ws = Workspace()
        self.addCleanup(self.ws.tmp.cleanup)
        for pkg in self.ws.meta["packages"][:3]:
            folder = Path(pkg["manifest_path"]).parent
            (folder / "tests").mkdir()
            (folder / "tests" / "it.rs").write_text("#[test] fn t() {}\n")
            pkg["targets"] = [{"kind": ["lib"], "src_path": str(folder / "src" / "lib.rs")},
                              {"kind": ["test"], "src_path": str(folder / "tests" / "it.rs")}]
        self.ws.metadata.write_text(json.dumps(self.ws.meta))

    def test_dependency_test_edit_is_no_miss(self):
        before = self.ws.derive()
        (self.ws.root / "b" / "tests" / "it.rs").write_text("#[test] fn t2() {}\n")
        self.assertTrue(ident.compare(before, self.ws.derive())["same_identity"])
        self.assertEqual(before["evidence"]["source"]["left_out"], ["tests"])

    def test_own_tests_count_only_for_a_test_build(self):
        lib_before, test_before = self.ws.derive(), self.ws.derive(tests=True)
        (self.ws.root / "a" / "tests" / "it.rs").write_text("#[test] fn t3() {}\n")
        self.assertTrue(ident.compare(lib_before, self.ws.derive())["same_identity"])
        self.assertEqual(ident.compare(test_before, self.ws.derive(tests=True))["differ"], ["source_sha256"])

    def test_folder_with_a_build_target_stays_in(self):
        pkg = self.ws.meta["packages"][0]
        folder = Path(pkg["manifest_path"]).parent
        pkg["targets"].append({"kind": ["bin"], "src_path": str(folder / "tests" / "tool.rs")})
        self.assertEqual(ident.non_build_dirs(pkg), [])
        self.assertEqual(ident.non_build_dirs(self.ws.meta["packages"][1]), ["tests"])

    def test_snapshots_of_different_methods_are_not_compared(self):
        snap = ident.snapshot(self.ws.root / "Cargo.toml", metadata_file=self.ws.metadata,
                              rustc=str(self.ws.rustc), env=self.ws.env)
        old = dict(snap, derived_by="crust_artifact_identity 23.2")
        res = ident.hit_rate(old, snap)
        self.assertFalse(res["comparable"])
        self.assertIsNone(res["hit_rate"])
        self.assertTrue(ident.hit_rate(snap, snap)["comparable"])


if __name__ == "__main__":
    unittest.main()
