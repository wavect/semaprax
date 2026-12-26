/- Append after Machine, Difference and Exports, outside the shipped profile. -/
namespace F64Difference.Projected
set_option maxRecDepth 8192
set_option maxHeartbeats 3000000

def original : Declaration :=
  ⟨"test.floatdiff", "app.diff", "diff", "x", "y", false, "main", 0, false⟩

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

end F64Difference.Projected
