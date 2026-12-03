# Five Controlled Changes — CRust 7.0

The fixture's dependency graph is:

```text
crust_demo_core -> crust_demo_adapter -> crust_demo_app
crust_demo_isolated (unrelated control)
```

Run `cargo run -- matrix --output /tmp/crust-matrix-001 --operation check` with an **unused** output directory.

| Scenario | Baseline | Edited | Interpretation |
|---|---|---|---|
| `private-equivalent` | `value() -> u64 { 40 + 2 }` | `{ 6 * 7 }` | Signature and result unchanged; no proof of cross-crate ABI reuse |
| `private-value` | `{ 40 + 2 }` | `{ 40 + 3 }` | Signature unchanged, behavior changed |
| `inline-value` | `#[inline] value() -> u64 { 40 + 2 }` | body returns `40 + 3` | Consumer machine code may have inlined old implementation |
| `public-const` | `OFFSET=2` used by adapter | `OFFSET=3` | Compile-time value visible to consumers |
| `public-addition` | Only `value` exported | Adds unused `pub fn extra()` | Public API surface changed without breaking old callers |

Each experiment creates a separate scratch workspace, `cache`, `report.json` and `report.md` files, and uses Cargo's documented compiler-artifact `fresh` flag. The reports demonstrate observed rebuilds, **not** changes made by CRust to Cargo's compilation decisions.
