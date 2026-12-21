namespace CoreBytes

-- A witness must pass the independent decoder and actually finish.
def runFile (raw : Bytes) (fuel : Nat) (d : BitVec 32) : Option Observation :=
  match decode raw with
  | none => none
  | some m => if resets m then runExport m fuel d else none

theorem file_reset (raw : Bytes) (fuel : Nat) (d : BitVec 32) :
    runFile raw fuel d = runFile raw fuel 0 := by
  unfold runFile
  cases decode raw with
  | none => rfl
  | some m =>
    by_cases h : resets m = true
    · simp [h, independent m fuel h d]
    · simp [h]

#print axioms file_reset
end CoreBytes
