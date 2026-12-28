namespace Bridge
open Kernel0 KernelStack CoreBytes

-- This theorem requires no measured output or execution fuel. It also
-- applies when the program would reach the guard before its source result.
theorem program_sound {P : Prog} {main : Nat} {raw : CoreBytes.Bytes} {r : Result}
    (bound : Bound P main raw)
    (entry : ∃ fd, P[main]? = some fd ∧ fd.params = [] ∧ fd.ret = .int)
    (ev : Eval P [] (.call main []) r) :
    ∃ o, (MatchesResult r o ∨ Limit o) ∧ ∃ k, ∀ n ≥ k, ∀ d, runFile raw n d = some o :=
  exported bound entry (fun linked => simulation linked ev)

def Certified (P : Prog) (main fuel : Nat) (moduleName : String) (names : List Names)
    (source file : CoreBytes.Bytes) (out : Sum Fault Val) (report : Observation) : Prop :=
  Verified P main fuel moduleName names source file out report ∧
  Bound P main file ∧
  ∀ r, Eval P [] (.call main []) r → MatchesResult r report

-- One completed run at depth zero decides the outcome of every source result.
theorem measured {P : Prog} {main fuel : Nat} {file : CoreBytes.Bytes} {out : Sum Fault Val}
    {report : Observation} (bound : Bound P main file)
    (entry : ∃ fd, P[main]? = some fd ∧ fd.params = [] ∧ fd.ret = .int)
    (seen : runFile file fuel 0 = some report) (same : normalize out = some report.status) :
    ∀ r, Eval P [] (.call main []) r → MatchesResult r report := by
  intro r ev
  obtain ⟨o, answer, k, hk⟩ := program_sound bound entry ev
  have eq := hk (max k fuel) (Nat.le_max_left _ _) 0
  rw [moreFuel _ _ (Nat.le_max_right _ _) report seen] at eq
  cases Option.some.inj eq
  rcases answer with good | limit
  · exact good
  · rw [limit.1] at same
    cases out with
    | inl c => cases c <;> simp [normalize, stopped] at same
    | inr v => cases v <;> simp [normalize] at same

theorem certify {P : Prog} {main fuel : Nat} {moduleName : String} {names : List Names}
    {source file : CoreBytes.Bytes} {out : Sum Fault Val} {report : Observation}
    (checked : Verified P main fuel moduleName names source file out report)
    (bound : Bound P main file)
    (entry : ∃ fd, P[main]? = some fd ∧ fd.params = [] ∧ fd.ret = .int) :
    Certified P main fuel moduleName names source file out report :=
  ⟨checked, bound, measured bound entry (checked.2.2 _ (Nat.le_refl _) 0) checked.2.1⟩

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
#print axioms measured
#print axioms certify
end Bridge
