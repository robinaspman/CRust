# Ada/SPARK reference model — storage admission

This intentionally tiny optional Ada package shows the **kind** of contract CRust
should maintain for a storage-budget operation. It does not replace Rust code,
does not execute Cargo, and cannot prove that a Rust build has the same behavior.

- `Fits` checks `Current <= Maximum` *before* calculating `Maximum - Current`.
- `Reserve` has a precondition asserting the admission is safe and a postcondition
  asserting `Used <= Maximum` with the exact updated quantity.
- The type's maximum and the subtraction-based test avoid potentially overflowing
  a naive `Current + Additional <= Maximum` comparison.

If you have the Ada toolchain available:

```sh
cd ada
gnatprove -P crust_spark_reference.gpr --level=1
```

A successful GNATprove run would establish properties of **this Ada implementation**
under the proof tool's assumptions. It would **not** certify the separate Python
contract gate, Cargo, rustc, CRust's Rust code, or a compiled artifact's equivalence.
The Ada source and proof command have not been executed in the authoring environment.

Authoritative references:

- https://learn.adacore.com/courses/intro-to-spark/chapters/02_Flow_Analysis.html
- https://learn.adacore.com/courses/Guidelines_for_Safe_and_Secure_Ada_SPARK/chapters/guidelines/robust_programming_practice/rpp09_use_precondition_and_postcondition_contracts.html
- https://alire.ada.dev/docs/toolchains
