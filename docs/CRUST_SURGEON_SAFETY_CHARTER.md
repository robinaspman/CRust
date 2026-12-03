# CRust — Compiler Surgeon Safety Charter

1. **Operate only on isolated fixtures unless the user explicitly selects a trusted project.** Read-only analysis is the default.
2. **Never skip a Cargo/rustc build solely from an API signature, public name list, rustdoc JSON, Cargo internal fingerprint or identical artifact bytes.** None are complete ABI/codegen compatibility proofs.
3. **Recompile safely** on any uncertainty about feature resolution, generic instantiations, inlining, trait selection, constants, proc macros, build scripts, toolchain version, target or linker.
4. **Use clean content-addressed cache keys** and immutable artifacts. Reject corruption, symlinks, mismatched provenance or untrusted remote writes.
5. **Treat compilation as a potentially code-executing operation** because dependencies may contain build.rs or proc macros. Research on unknown repositories runs in a sandbox without secrets.
6. **Do not silently remove, rewrite, compress or replace live `target` artifacts.** A disk budget may warn or refuse; cleanup requires safe ownership and explicit opt-in.
7. **Preserve binary behavior and debugging**, with differential tests, multiple release/debug configurations and cross-platform checks.
8. **Monitor total cost**: fewer bytes but much slower builds is not necessarily a win. Report CPU, RAM, wall time, storage and energy proxies separately.
9. **Respect third-party licenses.** Architectural inspiration is not a code-use permission. CRust has no root LICENSE yet.
10. **Upstream first:** align compiler changes with maintainers and published goals, disclose measured regressions, and avoid forks that diverge unnecessarily.
