import Std

/-! Counter arithmetic in `src/wasm/ranges.rs` over mathematical integers.
    The hypotheses describe values at evaluation time. We assume the
    analysis identified the guard, step and unchanged copies correctly.
    We prove neither that identification nor termination of a loop. -/

namespace RangeCounter

/-- For any integer type with inclusive bounds, the true guard makes the
    step safe. The same counter value must reach the addition, but other
    assignments before the guard or after the step are unrestricted. -/
theorem step {lo hi c limit : Int} (fits : lo ≤ c) (guarded : c < limit)
    (bound : limit ≤ hi) : lo ≤ c + 1 ∧ c + 1 ≤ hi := by
  omega

/-- A finite prefix with no assignments to the counter except these steps.
    The indices are the current counter and the pre-step values, newest first.
    Each guard can see a different end. The initial counter can exceed it. -/
inductive Trace (lower initialUpper endUpper : Int) : Int → List Int → Prop where
  | start {c : Int} (lo : lower ≤ c) (hi : c ≤ initialUpper) :
      Trace lower initialUpper endUpper c []
  | advance {c limit : Int} {copies : List Int}
      (prior : Trace lower initialUpper endUpper c copies)
      (guarded : c < limit) (bound : limit ≤ endUpper) :
      Trace lower initialUpper endUpper (c + 1) (c :: copies)

/-- The counter stays in the interval computed from its initializer and
    the upper bound on the ends, including the zero-trip case. -/
theorem counter {lower initialUpper endUpper c : Int} {copies : List Int}
    (trace : Trace lower initialUpper endUpper c copies) :
    lower ≤ c ∧ c ≤ max initialUpper endUpper := by
  induction trace with
  | start lo hi =>
    exact ⟨lo, Int.le_trans hi (Int.le_max_left _ _)⟩
  | advance prior guarded bound ih =>
    exact step ih.1 guarded (Int.le_trans bound (Int.le_max_right _ _))

/-- A copy immediately after a true guard is in the tighter interval,
    even if execution does not subsequently reach the increment. -/
theorem copy {lower initialUpper endUpper c limit : Int} {copies : List Int}
    (trace : Trace lower initialUpper endUpper c copies)
    (guarded : c < limit) (bound : limit ≤ endUpper) :
    lower ≤ c ∧ c ≤ max (max initialUpper endUpper - 1) lower := by
  have limitBound := Int.le_trans bound (Int.le_max_right initialUpper endUpper)
  refine ⟨(counter trace).1, Int.le_trans ?_ (Int.le_max_left _ _)⟩
  omega

/-- All recorded copies satisfy the bound. A prefix with no steps has
    no such values, even when both counter endpoints coincide. -/
theorem copies_in_range {lower initialUpper endUpper c : Int} {copies : List Int}
    (trace : Trace lower initialUpper endUpper c copies) :
    ∀ x ∈ copies, lower ≤ x ∧ x ≤ max (max initialUpper endUpper - 1) lower := by
  induction trace with
  | start lo hi => simp
  | advance prior guarded bound ih =>
    exact List.forall_mem_cons.mpr ⟨copy prior guarded bound, ih⟩

#print axioms step
#print axioms counter
#print axioms copy
#print axioms copies_in_range

end RangeCounter
