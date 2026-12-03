-- Proof-oriented reference for storage admission, NOT a Rust compiler patch.
package Surgery_Budget with SPARK_Mode => On is
   type Bytes is range 0 .. 2 ** 63 - 1;

   function Fits (Current, Additional, Maximum : Bytes) return Boolean
     with Post => Fits'Result =
       (Current <= Maximum and then Additional <= Maximum - Current);

   procedure Reserve (Used : in out Bytes; Additional, Maximum : Bytes)
     with Pre => Fits (Used, Additional, Maximum),
          Post => Used <= Maximum and Used = Used'Old + Additional;
end Surgery_Budget;
