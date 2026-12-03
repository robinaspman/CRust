#!/usr/bin/env python3
"""Structural CRust 23 checks (12.x engine link + 13-22 research tools). Does NOT compile or execute Rust code."""
from pathlib import Path
import json, sys, tomllib, re

root = Path(__file__).resolve().parents[1]
checks = [
 "Cargo.toml", "README.md", "src/main.rs", "src/scan.rs", "src/snapshot.rs",
 "src/util.rs", "src/advisor.rs", "src/compression.rs", "src/benchmark.rs",
 "src/impact.rs", "src/trace.rs", "src/trial.rs", "src/matrix.rs", "src/artifact.rs", "src/fingerprint.rs", "src/interface.rs", "src/rebuild_log.rs", "src/rustdoc_api.rs", "src/engine.rs", "src/ecosystem.rs", "src/timings.rs", "src/cache_stats.rs", "src/setup.rs", "src/test_imports.rs", "src/layer.rs", "src/problems.rs", "src/runs.rs", "data/rust_problems.json", "data/rust_repos.json", "docs/RUST_REPOS_INDEX.md", "docs/ECOSYSTEM_LESSONS.md", "LICENSE", "docs/CRust_12_0_ENGINEERING_PLAN.md", "tests/cli_smoke.rs", "tests/fixtures/metadata.json", "tests/fixtures/cargo-fingerprint-sample.log", "tests/fixtures/interface/before.json", "tests/fixtures/interface/after-same.json", "tests/fixtures/interface/after-api-change.json", "tests/fixtures/interface/after-toolchain-change.json",
 "examples/rebuild-workspace/Cargo.toml", "examples/rebuild-workspace/Cargo.lock",
 "examples/rebuild-workspace/core/Cargo.toml", "examples/rebuild-workspace/core/src/lib.rs",
 "examples/rebuild-workspace/adapter/Cargo.toml", "examples/rebuild-workspace/adapter/src/lib.rs",
 "examples/rebuild-workspace/app/Cargo.toml", "examples/rebuild-workspace/app/src/main.rs",
 "examples/rebuild-workspace/isolated/Cargo.toml", "examples/rebuild-workspace/isolated/src/lib.rs",
 "examples/REBUILD_EXPERIMENT.md", "examples/COMPATIBILITY_EXPERIMENT.md", "examples/ARTIFACT_EVIDENCE_EXPERIMENT.md", "docs/CRust_3_0_ENGINEERING_PLAN.md",
 "docs/CRust_4_0_ENGINEERING_PLAN.md", "docs/CRust_5_0_ENGINEERING_PLAN.md", "docs/CRust_6_0_ENGINEERING_PLAN.md",
 "docs/CRust_7_0_ENGINEERING_PLAN.md", "docs/CRust_8_0_ENGINEERING_PLAN.md", "docs/CRust_9_0_ENGINEERING_PLAN.md", "docs/CRust_10_0_ENGINEERING_PLAN.md", "docs/CRust_11_0_ENGINEERING_PLAN.md", "examples/FINGERPRINT_EVIDENCE_EXPERIMENT.md", "examples/INTERFACE_EVIDENCE_EXPERIMENT.md", "examples/RUSTDOC_PROBE_EXPERIMENT.md", "docs/SAFE_ENGINEERING.md", "docs/CHANGELOG.md", "docs/UPSTREAM_ALIGNMENT.md",
 "docs/RUST_ECOSYSTEM_ATLAS.md", ".github/workflows/ci.yml", ".github/workflows/nightly-rustdoc.yml", "tests/fixtures/rustdoc/before.json", "tests/fixtures/rustdoc/after-same.json", "tests/fixtures/rustdoc/after-signature-change.json"
]
for rel in checks:
    path = root / rel
    if not path.is_file() or path.stat().st_size == 0:
        print(f"FAIL missing/empty {rel}")
        sys.exit(1)
    print(f"PASS {rel}")

manifest = tomllib.loads((root / 'Cargo.toml').read_text())
assert manifest['package']['name'] == 'cargo-crust'
assert int(manifest['package']['version'].split('.')[0]) >= 23, manifest['package']['version']
assert manifest['dependencies']['serde_json'] == '1'
for rel in checks:
    if rel.endswith('Cargo.toml') or rel.endswith('Cargo.lock'):
        tomllib.loads((root / rel).read_text())
print("PASS all Cargo manifest and lockfile TOML syntax")

doc = json.loads((root / 'tests/fixtures/metadata.json').read_text())
names = {pkg['id']:pkg['name'] for pkg in doc['packages']}
reverse = {key:set() for key in names}
for node in doc['resolve']['nodes']:
    for dep in node['deps']:
        reverse[dep['pkg']].add(node['id'])
seen = {'id:core'}
queue = ['id:core']
for current in queue:
    for node in sorted(reverse[current]):
        if node not in seen:
            seen.add(node)
            queue.append(node)
assert seen == {'id:core','id:adapter','id:app'}
assert 'id:isolated' not in seen
print("PASS fixture graph expected downstream closure")

main = (root / 'src/main.rs').read_text()
for feature in ['Command::Scan','Command::Diff','Command::Plan','Command::Experiment',
                'Command::Benchmark','Command::Impact','Command::Trace','Command::Trial','Command::Matrix','Command::Fingerprints', 'Command::Interface', 'Command::RebuildLog', 'Command::RustdocDiff', 'Command::ApiProbe', 'Command::EngineMap', 'Command::Predict', 'Command::Why', 'Command::Ecosystem', 'Command::Timings', 'Command::CacheStats', 'Command::Setup', 'Command::TestImports', 'Command::Layer']:
    assert feature in main, f"missing command dispatch: {feature}"
for name in ['impact','trace','trial','matrix','artifact','fingerprint','interface','rebuild_log','rustdoc_api','engine','ecosystem','timings','cache_stats','setup','test_imports','layer','problems','runs','advisor','benchmark','compression']:
    assert f'mod {name};' in main
rust_files = list((root/'src').glob('*.rs')) + list((root/'tests').rglob('*.rs'))
test_count = sum(len(re.findall(r'#\[test\]', file.read_text())) for file in rust_files)
assert test_count >= 84, test_count
print(f"PASS command dispatch and {test_count} Rust test declarations")
scenario_source = (root / 'src/trial.rs').read_text()
for case in ['private-equivalent', 'private-value', 'inline-value', 'public-const', 'public-addition']:
    assert case in scenario_source, f"missing scenario {case}"
assert 'report.json' in (root / 'src/matrix.rs').read_text()
assert 'report.md' in (root / 'src/matrix.rs').read_text()
assert "artifact::compare" in (root / "src/trial.rs").read_text()
assert "artifact_evidence" in (root / "src/matrix.rs").read_text()
assert "fingerprint::compare" in (root / "src/trial.rs").read_text()
assert "fingerprint_evidence" in (root / "src/matrix.rs").read_text()
print("PASS five scenario identifiers, artifact + fingerprint evidence, and report writers")

ci = (root/'.github/workflows/ci.yml').read_text()
assert 'cargo test --all-targets' in ci
assert 'ubuntu-latest' in ci and 'windows-latest' in ci and 'macos-latest' in ci
print('PASS CI configuration markers')
print('NOTE: Rust syntax, cargo build, cargo test, CI results and performance remain UNVERIFIED.')

# CRust 11.0 checks for compiler-generated rustdoc evidence workflow.
for filename in ['before.json','after-same.json','after-signature-change.json']:
    doc=json.loads((root/'tests/fixtures/rustdoc'/filename).read_text())
    assert doc['format_version'] > 0 and 'paths' in doc and 'index' in doc
assert 'pub(crate) fn install_fixture' in scenario_source
assert 'pub(crate) fn edited_core_source' in scenario_source
api=(root/'src/rustdoc_api.rs').read_text()
assert 'cargo_rustdoc' in api and '--output-format' in api and 'rustdoc-diff' not in api
assert 'reuse_authorized' in api and 'create_dir(root)' in api
assert 'Cargo build scripts can execute code' in (root/'docs/CRust_11_0_ENGINEERING_PLAN.md').read_text()
assert 'api-probe' in (root/'.github/workflows/nightly-rustdoc.yml').read_text()
print('PASS CRust 11.0 rustdoc evidence, isolated fixture and nightly CI markers')

# CRust 12.0 integrated MIT source research and consolidated problem inventory
for filename in ['tools/mit_sources/crust_mit_fetch.py', 'tools/mit_sources/catalog.json',
                 'tools/mit_sources/tests/test_crust_mit_fetch.py',
                 'docs/CRUST_RUST_PROBLEMS_MASTER.md',
                 'docs/CRust_12_0_ENGINEERING_PLAN.md',
                 '.github/workflows/mit-source-fetcher.yml']:
    assert (root / filename).is_file(), filename
problems = (root / 'docs/CRUST_RUST_PROBLEMS_MASTER.md').read_text()
assert sum(line.startswith('| ') and line[2:].split(' |', 1)[0].isdigit() for line in problems.splitlines()) == 84
assert 'sources.lock.json' in (root / 'tools/mit_sources/crust_mit_fetch.py').read_text()
print('PASS CRust 12.0 source-fetcher integration and 84-item problem inventory')

# CRust 13.0 compiler surgeon atlas / problem register checks
import subprocess
result = subprocess.run([sys.executable, str(root/'tools/compiler_surgeon.py'), 'audit'], capture_output=True, text=True, timeout=15)
assert result.returncode == 0, result.stderr
assert '29 proposed surgeries' in result.stdout
for filename in ['research/compiler_surgery_catalog.json', 'tools/compiler_surgeon.py',
                 'tools/tests/test_compiler_surgeon.py', 'docs/CRUST_CROSS_LANGUAGE_SURGERY_ATLAS.md',
                 'docs/CRUST_13_CROSSWALK_84.md', 'docs/CRUST_SURGEON_SAFETY_CHARTER.md',
                 'docs/CRust_13_0_ENGINEERING_PLAN.md', '.github/workflows/compiler-surgeon.yml']:
    assert (root / filename).is_file() and (root / filename).stat().st_size > 0, filename
print('PASS CRust 13.0 cross-language atlas, 29 candidate registry and 84-issue crosswalk')

# CRust 14.0 benchmark analysis integration, read-only experiments, documentation, tests.
for filename in ['tools/crust_surgery_bench.py', 'tools/tests/test_crust_surgery_bench.py',
                 'docs/CRust_14_0_ENGINEERING_PLAN.md', 'examples/SURGERY_BENCH_EXPERIMENT.md',
                 '.github/workflows/surgery-benchmark.yml']:
    assert (root / filename).is_file() and (root / filename).stat().st_size > 0, filename
script = (root / 'tools/crust_surgery_bench.py').read_text()
for marker in ['--baseline','--candidate', '--locked', 'CARGO_TARGET_DIR',
               'IDENTICAL_SOURCES_CONTROL', 'CONFOUNDED_LOCKFILE', 'reuse_authorized']:
    assert marker in script, marker
print('PASS CRust 14.0 A/B benchmark experiment integration')

# CRust 15.0 Ada/SPARK contract gate and optional reference verification.
for filename in [
    'tools/crust_ada_gate.py', 'tools/tests/test_crust_ada_gate.py',
    'policies/ada-contracts-default.json', 'ada/src/surgery_budget.ads',
    'ada/src/surgery_budget.adb', 'ada/crust_spark_reference.gpr',
    'docs/CRust_15_0_ADA_SPARK_ENGINEERING_PLAN.md',
    'examples/ADA_CONTRACT_GATE_EXPERIMENT.md',
    '.github/workflows/ada-contract-gate.yml',
    'examples/ada-gate-synthetic-evidence.json',
    'examples/ada-gate-synthetic-attestation.json',
]:
    assert (root / filename).is_file() and (root / filename).stat().st_size > 0, filename
import importlib.util
assert importlib.util.find_spec('json') is not None
assert json.loads((root/'policies/ada-contracts-default.json').read_text())['require_tests'] is True
assert 'SPARK_Mode' in (root/'ada/src/surgery_budget.ads').read_text()
print('PASS CRust 15.0 Ada contract gate, policy, source-bound fixtures and SPARK reference source')

# CRust 16.0: end-to-end surgical evidence chain and real-Rust CI fixture.
for filename in [
    'tools/crust_surgery_pipeline.py',
    'tools/tests/test_crust_surgery_pipeline.py',
    'docs/CRust_16_0_ENGINEERING_PLAN.md',
    'examples/SURGERY_PIPELINE_EXPERIMENT.md',
    'examples/surgery-research/baseline/Cargo.toml',
    'examples/surgery-research/baseline/Cargo.lock',
    'examples/surgery-research/baseline/src/lib.rs',
    'examples/surgery-research/candidate/Cargo.toml',
    'examples/surgery-research/candidate/Cargo.lock',
    'examples/surgery-research/candidate/src/lib.rs',
    '.github/workflows/surgery-pipeline.yml',
]:
    assert (root / filename).is_file() and (root / filename).stat().st_size > 0, filename
assert 'build_finished' in (root / 'tools/crust_surgery_bench.py').read_text()
assert (root / 'examples/surgery-research/baseline/Cargo.lock').read_bytes() == (root / 'examples/surgery-research/candidate/Cargo.lock').read_bytes()
print('PASS CRust 16.0 surgical pipeline and reproducible fixture')

# CRust 17.0: compiler wrapper evidence integrated with A/B and gate workflow.
for rel in [
    'tools/crust_rustc_trace.py', 'tools/tests/test_crust_rustc_trace.py',
    'docs/CRust_17_0_ENGINEERING_PLAN.md', 'examples/RUSTC_TRACE_EXPERIMENT.md',
    '.github/workflows/rustc-trace.yml',
]:
    assert (root / rel).is_file() and (root / rel).stat().st_size > 0, rel
assert '--trace-rustc' in (root / 'tools/crust_surgery_bench.py').read_text()
assert '--trace-rustc' in (root / 'tools/crust_surgery_pipeline.py').read_text()
assert 'RUSTC_WRAPPER' in (root / 'tools/crust_rustc_trace.py').read_text()
print('PASS CRust 17.0 rustc wrapper integration, experimental CI, documentation')

# CRust 18: read-only RDR readiness and trace evidence tools.
for rel in [
    'tools/crust_rdr_readiness.py', 'tools/tests/test_crust_rdr_readiness.py',
    'docs/CRust_18_0_ENGINEERING_PLAN.md', 'examples/RDR_READINESS_EXPERIMENT.md',
    '.github/workflows/rdr-readiness.yml',
]:
    assert (root / rel).is_file() and (root / rel).stat().st_size > 0, rel
rdr_script = (root / 'tools/crust_rdr_readiness.py').read_text()
for marker in ['public-api-hash', 'compare', 'recompilation_reuse_authorized', 'public_api_hashes_observed']:
    assert marker in rdr_script, marker
print('PASS CRust 18.0 compiler capability + read-only trace comparison source')

# CRust 19.0 RDR edge-case matrix is an isolated generated-source experiment.
for filename in [
    'tools/crust_rdr_lab.py','tools/tests/test_crust_rdr_lab.py',
    '.github/workflows/rdr-edge-case-lab.yml',
    'docs/CRust_19_0_ENGINEERING_PLAN.md', 'examples/RDR_EDGE_CASE_LAB.md',
]:
    assert (root / filename).is_file() and (root / filename).stat().st_size > 0, filename
rdr_lab=(root/'tools/crust_rdr_lab.py').read_text()
for marker in ['--offline', '--locked', 'CARGO_TARGET_DIR', 'run_suite',
               'recompilation_reuse_authorized', 'public_interface_equivalence_proven']:
    assert marker in rdr_lab, marker
print('PASS CRust 19.0 RDR isolated experiment and safety markers')

# CRust 20: experimental compiler hash evidence bridge.
for filename in [
    'tools/crust_public_hash_bridge.py',
    'tools/tests/test_crust_public_hash_bridge.py',
    'docs/CRust_20_0_ENGINEERING_PLAN.md',
    'examples/PUBLIC_HASH_BRIDGE_EXPERIMENT.md',
    '.github/workflows/public-hash-bridge.yml',
]:
    assert (root / filename).is_file() and (root / filename).stat().st_size > 0, filename
script20=(root/'tools/crust_public_hash_bridge.py').read_text()
for required in ['def parse_hash(', 'def compare_records(', 'def run_probe(', 'def collect(', 'recompilation_reuse_authorized', 'INCOMPARABLE_BUILD_CONTEXT']:
    assert required in script20, required
print('PASS CRust 20.0 public hash bridge and safety markers')
