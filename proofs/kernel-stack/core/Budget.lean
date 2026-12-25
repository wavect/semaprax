namespace Bridge
open Kernel0 KernelStack CoreBytes

theorem assumeTargets (t : Ty) (qs : List Expr) (e : Expr) :
    callTargets (assume t qs e) = argsCallTargets qs ++ callTargets e := by
  have none : callTargets (halt t) = [] := by cases t <;> simp [halt, callTargets]
  induction qs with
  | nil => simp [assume, argsCallTargets]
  | cons q qs ih => simp [assume, callTargets, argsCallTargets, ih, none]

-- The clauses of a contract can call functions, so they are edges as well.
theorem kernelTargets (fd : Fun) :
    callTargets fd.kernel.body =
      argsCallTargets fd.requires ++ (callTargets fd.body ++ argsCallTargets fd.ensures) := by
  rw [Fun.kernel, assumeTargets]
  cases fd.ensures with
  | nil => simp [finishing, argsCallTargets]
  | cons q qs => simp [finishing, callTargets, assumeTargets]

def height (ranks : List Nat) (i : Nat) := ranks[i]?.getD 0

def Budgeted (P : Prog) (main : Nat) (ranks : List Nat) : Bool :=
  ranks.length == P.length && main < P.length && height ranks main < 256 &&
    (List.range P.length).all fun i =>
      match P[i]? with
      | none => false
      | some fd => (callTargets fd.kernel.body).all fun j =>
        j < P.length && height ranks j < height ranks i

theorem graphBudget {P main ranks} (h : Budgeted P main ranks = true) :
    CallGraphRanked (kernel P) (height ranks) ∧ height ranks main < 256 := by
  simp only [Budgeted, Bool.and_eq_true, decide_eq_true_eq] at h
  refine ⟨?_, h.1.2⟩
  rintro i j ⟨_, inKernel, edge⟩
  obtain ⟨fd, found, rfl⟩ := kernelFrom inKernel
  have within : i < P.length := by
    apply Classical.byContradiction
    intro outside
    rw [List.getElem?_eq_none (by omega)] at found
    contradiction
  have body := List.all_eq_true.mp h.2 i (List.mem_range.mpr within)
  rw [found] at body
  simp only [List.all_eq_true, Bool.and_eq_true, decide_eq_true_eq] at body
  have target := body j edge
  exact target.2
end Bridge
