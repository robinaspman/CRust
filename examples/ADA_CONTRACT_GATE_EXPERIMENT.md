# CRust 15 — Ada-inspired compiler-surgery experiment

**Scenario:** compare an unmodified Rust crate with a performance candidate;
require evidence that the candidate is faster **without** a storage regression
or failing tests. Rust code remains unchanged until upstream review.

1. Prepare two **trusted** Rust source directories with the same `Cargo.lock`.
2. Run `python3 tools/crust_surgery_bench.py bench --baseline /path/A --candidate /path/B --output /tmp/crust15-bench-001 --repeats 3`.
3. Run `python3 tools/crust_ada_gate.py test-attest --baseline /path/A --candidate /path/B --output /tmp/crust15-tests-001 --trusted-source`.
4. Run `python3 tools/crust_ada_gate.py check --evidence /tmp/crust15-bench-001/evidence.json --attestation /tmp/crust15-tests-001/attestation.json --output /tmp/crust15-gate-001`.
5. Inspect `report.md` and `report.json`. Only `READY_FOR_REVIEW` means the **specified evidence contracts** passed. That is not proof of semantic equivalence, compiler correctness or safe reuse.

See `examples/ada-gate-synthetic-evidence.json` and
`examples/ada-gate-synthetic-attestation.json` for **unit-test-only** examples.
They are made-up data, not Rust benchmark results.

Exit codes: `0` candidate is ready for human review, `1` rejected (one or more
contracts violated), `2` incomplete/invalid evidence.

To relax a constraint for an experiment, copy and edit
`policies/ada-contracts-default.json` rather than editing the source code.
Especially do not treat a policy setting of `require_tests=false` as proof.
