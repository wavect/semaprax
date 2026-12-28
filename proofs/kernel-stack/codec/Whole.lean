namespace CoreBytes.Codec
open Kernel0 KernelStack Bridge

variable {inline : Bool}

def compileFile (fuel : Nat) (P : Prog) (main : Nat) (inline : Bool := false) :
    Option Bytes :=
  (Build.buildImage P main inline).bind (encode fuel)

theorem compileRead {P main fuel raw} (h : compileFile fuel P main inline = some raw) :
    admit P main = true ∧ decode raw = some (Build.image P main inline) := by
  by_cases ok : admit P main = true
  · simp [compileFile, Build.buildImage, ok] at h
    exact ⟨ok, encodeRead h⟩
  · simp [compileFile, Build.buildImage, ok] at h

-- The only premises are a successful writer invocation and a checked rank.
-- No decoder equality or observation is supplied by the caller.
theorem compiled {P main fuel raw ranks} (h : compileFile fuel P main inline = some raw)
    (budget : Budgeted P main ranks = true) :
    ∃ r o, Eval P [] (.call main []) r ∧ Reaches P (.call main []) r ∧
      MatchesResult r o ∧ ∃ k, ∀ n ≥ k, ∀ d, runFile raw n d = some o := by
  obtain ⟨ok, decoded⟩ := compileRead h
  exact Build.totalFile ok budget decoded

set_option maxRecDepth 8192 in
example : (compileFile 32 [⟨[], .int, .intLit (-65), [], []⟩] 0).isSome = true := by decide
example : (compileFile 1 [⟨[], .int, .intLit (-65), [], []⟩] 0).isNone = true := by decide
example : (encode 32 ⟨[],7⟩).isNone = true := by decide
example : (encode 32 { Build.image [⟨[], .int, .intLit 0, [], []⟩] 0 with entry := 7 }).isNone = true := by decide
example : (encode 32 (Build.image [⟨[], .int, .intLit 0, [], []⟩] 1)).isNone = true := by decide

#print axioms typeRead
#print axioms importRead
#print axioms indexRead
#print axioms exportRead
#print axioms typedRead
#print axioms envelopeRead
#print axioms encodeRead
#print axioms compileRead
#print axioms compiled
end CoreBytes.Codec
