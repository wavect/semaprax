namespace Bridge
open Kernel0 KernelStack CoreBytes

-- This theorem requires no measured output or execution fuel. It also
-- applies when the program would reach the guard before its source result.
theorem program_sound {P : Program} {main : Nat} {raw : CoreBytes.Bytes} {r : Result}
    (bound : Bound P main raw)
    (entry : ∃ fd, P[main]? = some fd ∧ fd.params = [] ∧ fd.ret = .int)
    (ev : Eval P [] (.call main []) r) :
    ∃ o, (MatchesResult r o ∨ Limit o) ∧ ∃ k, ∀ n ≥ k, ∀ d, runFile raw n d = some o :=
  exported bound entry (fun linked => simulation linked ev)

def Certified (P : Program) (main fuel : Nat) (moduleName : String) (names : List Names)
    (source file : CoreBytes.Bytes) (out : Sum Nat Val) (report : Observation) : Prop :=
  Verified P main fuel moduleName names source file out report ∧
  Bound P main file ∧
  ∀ r, Eval P [] (.call main []) r → MatchesResult r report

theorem certify {P : Program} {main fuel : Nat} {moduleName : String} {names : List Names}
    {source file : CoreBytes.Bytes} {out : Sum Nat Val} {report : Observation}
    (checked : Verified P main fuel moduleName names source file out report)
    (bound : Bound P main file)
    (entry : ∃ fd, P[main]? = some fd ∧ fd.params = [] ∧ fd.ret = .int) :
    Certified P main fuel moduleName names source file out report := by
  refine ⟨checked, bound, ?_⟩
  intro r ev
  obtain ⟨o, answer, k, hk⟩ := program_sound bound entry ev
  have eq := hk (max k fuel) (Nat.le_max_left _ _) 0
  rw [checked.2.2 _ (Nat.le_max_right _ _) 0] at eq
  cases Option.some.inj eq
  rcases answer with good | limit
  · exact good
  · have conflict := checked.2.1
    rw [limit.1] at conflict
    cases out with
    | inl c => simp [normalize] at conflict
    | inr v => cases v <;> simp [normalize] at conflict

#print axioms Runs.chain
#print axioms Runs.sticky
#print axioms pushI
#print axioms pushB
#print axioms binary
#print axioms unary
#print axioms compareI
#print axioms compareB
#print axioms invert
#print axioms selectArm
#print axioms localRead
#print axioms localBind
#print axioms callFrame
#print axioms table
#print axioms simulation
#print axioms exported
#print axioms program_sound
#print axioms certify
end Bridge
