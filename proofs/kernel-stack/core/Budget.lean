namespace Bridge
open Kernel0 KernelStack CoreBytes

def height (ranks : List Nat) (i : Nat) := ranks[i]?.getD 0

def Budgeted (P : Program) (main : Nat) (ranks : List Nat) : Bool :=
  ranks.length == P.length && main < P.length && height ranks main < 256 &&
    (List.range P.length).all fun i =>
      match P[i]? with
      | none => false
      | some fd => (callTargets fd.body).all fun j =>
        j < P.length && height ranks j < height ranks i

theorem graphBudget {P main ranks} (h : Budgeted P main ranks = true) :
    CallGraphRanked P (height ranks) ∧ height ranks main < 256 := by
  simp only [Budgeted, Bool.and_eq_true, decide_eq_true_eq] at h
  refine ⟨?_, h.1.2⟩
  rintro i j ⟨fd, found, edge⟩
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
