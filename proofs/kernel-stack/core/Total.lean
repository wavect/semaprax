namespace Bridge.Build
open Kernel0 KernelStack CoreBytes

-- No file, layout certificate, evaluation trace or measured outcome is a premise.
theorem total {P main ranks} {inline : Bool} (passed : admit P main = true)
    (budget : Budgeted P main ranks = true) :
    ∃ m r o, buildImage P main inline = some m ∧ Eval P [] (.call main []) r ∧
      Reaches P (.call main []) r ∧ MatchesResult r o ∧
      ∃ k, ∀ n ≥ k, ∀ d, runExport m n d = some o := by
  obtain ⟨ok, entry⟩ := admit_iff.mp passed
  obtain ⟨r, ev⟩ := finite_entry ok entry (graphBudget budget).1
  obtain ⟨o, answer, run⟩ :=
    rankedImage (linked ok) (wrapper P main inline) entry budget ev
  refine ⟨image P main inline, r, o, by simp [buildImage, passed], ev, ?_, answer, run⟩
  simpa [close, substEnvAt] using source_steps ev

theorem boundFile {P main raw} {inline : Bool} (passed : admit P main = true)
    (bytes : decode raw = some (image P main inline)) : Bound P main raw :=
  ⟨_, bytes, linked (admit_iff.mp passed).1, wrapper P main inline⟩

theorem totalFile {P main ranks raw} {inline : Bool} (passed : admit P main = true)
    (budget : Budgeted P main ranks = true)
    (bytes : decode raw = some (image P main inline)) :
    ∃ r o, Eval P [] (.call main []) r ∧ Reaches P (.call main []) r ∧
      MatchesResult r o ∧ ∃ k, ∀ n ≥ k, ∀ d, runFile raw n d = some o := by
  obtain ⟨m, r, o, built, ev, steps, answer, run⟩ := total (inline := inline) passed budget
  simp only [buildImage, passed, ↓reduceIte, Option.some.injEq] at built
  subst m
  exact ⟨r, o, ev, steps, answer, ofImage bytes (wrapper P main inline) run⟩

#print axioms typeOfExpr_iff
#print axioms typesOfArgs_iff
#print axioms admit_iff
#print axioms Termination.finite_function
#print axioms finite_entry
#print axioms selection
#print axioms located
#print axioms aligned
#print axioms linked
#print axioms wrapper
#print axioms accepted
#print axioms exportedImage
#print axioms rankedImage
#print axioms total
#print axioms boundFile
#print axioms totalFile
end Bridge.Build
