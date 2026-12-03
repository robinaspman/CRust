package body Surgery_Budget with SPARK_Mode => On is
   function Fits (Current, Additional, Maximum : Bytes) return Boolean is
   begin
      -- Subtraction after range check avoids overflow in Current + Additional.
      return Current <= Maximum and then Additional <= Maximum - Current;
   end Fits;

   procedure Reserve (Used : in out Bytes; Additional, Maximum : Bytes) is
   begin
      -- The precondition makes this sum mathematically fit within Maximum.
      Used := Used + Additional;
   end Reserve;
end Surgery_Budget;
