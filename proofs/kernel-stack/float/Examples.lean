/- Append after Machine, Difference and Exports, outside the shipped profile. -/
namespace F64Difference.Projected
set_option maxRecDepth 8192
set_option maxHeartbeats 3000000

def original : Declaration :=
  ⟨"test.floatdiff", "app.diff", "diff", "x", "y", false, "main", 0, false, .sub⟩

theorem first_export : accepts original (ascii sampleText) sample = true := by decide +kernel

example : accepts original (ascii sampleText) (sample.set 226 0xa0) = false := by decide +kernel
example : accepts original (ascii sampleText) ((sample.set 223 1).set 225 0) = false := by decide +kernel
example : accepts original (ascii sampleText) (sample.set 280 0x42) = false := by decide +kernel
example : accepts original (ascii sampleText) (sample.set 289 8) = false := by decide +kernel
example : accepts original (ascii sampleText) (sample.set 28 125) = false := by decide +kernel
example : accepts original (ascii sampleText) (sample.set 164 0) = false := by decide +kernel
example : accepts original (ascii sampleText) (sample.set 157 0) = false := by decide +kernel
example : accepts original (ascii sampleText) (sample.set 200 125) = false := by decide +kernel

#print axioms first_export
example : check original (ascii sampleText) sample (ascii "spx_scalar_6170702e64696667") =
    false := by decide +kernel
example : check original (ascii sampleText) sample (ascii "spx_scalar_6170702e64696666") =
    true := by decide +kernel

-- Synthetic table, not a compiler capture. The wrapper at 8 calls forward
-- to worker 9. Both have the same signature, so redirecting to 8 should
-- fail even though a signature-only check would accept it.
private def shifted : Declaration :=
  ⟨"geometry.projection", "geometry.shift", "shift", "origin", "point",
   true, "geometry.main", 42, true, .sub⟩
private def shiftedText := ascii
  "module geometry.projection;\n\n@id(\"geometry.main\")\nfn main() -> i64\n{\n    42\n}\n\n@id(\"geometry.shift\")\nfn shift(origin: f64, point: f64) -> f64\n{\n    point - origin\n}\n"
private def shiftedName := ascii "spx_scalar_67656f6d657472792e7368696674"

private def synthetic (call lhs rhs : Nat) : Bytes :=
  sample.take 147 ++ frameSection 3 [3,4,3,3] ++
    frameSection 6 [1,127,1,0x41,0,0x0b] ++
    frameSection 7 ([1] ++ vec shiftedName ++ [0,8]) ++
    frameSection 10 ([3] ++ vec (mainBody.set 25 42) ++ vec (door 0 call) ++
      vec (worker lhs rhs 0xa1))

theorem synthetic_export : Certified shifted shiftedText (synthetic 9 1 0) shiftedName :=
  certifies (by decide +kernel)

example : check shifted shiftedText (synthetic 8 1 0) shiftedName = false := by decide +kernel
example : check shifted shiftedText (synthetic 9 0 1) shiftedName = false := by decide +kernel
example : check shifted shiftedText (synthetic 9 1 0) (symbol original) = false := by decide +kernel

#print axioms synthetic_export

-- Synthetic one-instruction changes to the captured subtraction. Specify
-- the source spelling and opcode independently of render and compile.
private def expressionText (expression : String) : Bytes :=
  ascii ("module test.floatdiff;\n\n@id(\"app.diff\")\nfn diff(x: f64, y: f64) -> f64\n" ++
    "{\n    " ++ expression ++ "\n}\n\n@id(\"main\")\nfn main() -> i64\n{\n    0\n}\n")

private def binaryFile (opcode : Nat) (rev : Bool) : Bytes :=
  let bytes := sample.set 226 opcode
  if rev then (bytes.set 223 1).set 225 0 else bytes

private def binaryCheck (op : Op) (rev : Bool) (expression : String) (raw : Bytes) :=
  check { original with op := op, reversed := rev } (expressionText expression) raw (symbol original)

example : binaryCheck .add false "x + y" (binaryFile 0xa0 false) = true := by decide +kernel
example : binaryCheck .add true "y + x" (binaryFile 0xa0 true) = true := by decide +kernel
example : binaryCheck .mul false "x * y" (binaryFile 0xa2 false) = true := by decide +kernel
example : binaryCheck .mul true "y * x" (binaryFile 0xa2 true) = true := by decide +kernel
example : binaryCheck .div false "x / y" (binaryFile 0xa3 false) = true := by decide +kernel
example : binaryCheck .div true "y / x" (binaryFile 0xa3 true) = true := by decide +kernel

-- Wrong source token, different supported opcode, unsupported f64.min,
-- and reversed reads for a commutative operation must all be rejected.
example : binaryCheck .mul false "x / y" (binaryFile 0xa2 false) = false := by decide +kernel
example : binaryCheck .div true "y / x" (binaryFile 0xa2 true) = false := by decide +kernel
example : binaryCheck .add false "x + y" (binaryFile 0xa4 false) = false := by decide +kernel
example : binaryCheck .add false "x + y" (binaryFile 0xa0 true) = false := by decide +kernel

end F64Difference.Projected
