import Std

/-!
A mathematical one-frame model of the bounded countdown. Depth is the depth
before admission. The bound is checked before the base case, including at zero.
No claim about machine code or an external runtime is made by this model.
-/

namespace Countdown

inductive Outcome where
  | success
  | depthFailure
  deriving DecidableEq, Repr

def publication : Outcome → Option Nat
  | .success => some 0
  | .depthFailure => none

/-- The final depth is restored and only successful frames publish a result. -/
inductive Frame : Nat → Nat → Outcome → Nat → Option Nat → Prop where
  | base (d : Nat) (positive : 1 ≤ d) (admitted : d < 256) :
      Frame 0 d .success d (some 0)
  | exhausted (x : Nat) :
      Frame x 256 .depthFailure 256 none
  | step (x d : Nat) (positive : 1 ≤ d) (admitted : d < 256)
      (outcome : Outcome)
      (child : Frame x (d + 1) outcome (d + 1) (publication outcome)) :
      Frame (x + 1) d outcome d (publication outcome)

/-- Every derivation restores depth, publishes only on success, and obeys the bound. -/
theorem frame_sound {x d outcome final result}
    (run : Frame x d outcome final result) :
    final = d ∧ result = publication outcome ∧ 1 ≤ d ∧ d ≤ 256 ∧
      ((outcome = .success ∧ x + d < 256) ∨
       (outcome = .depthFailure ∧ 256 ≤ x + d)) := by
  induction run with
  | base d positive admitted =>
      simp [publication] <;> omega
  | exhausted x =>
      simp [publication] <;> omega
  | step x d positive admitted outcome child ih =>
      rcases ih with ⟨_, _, _, _, success | failure⟩
      · rcases success with ⟨eq, bound⟩
        exact ⟨rfl, rfl, positive, by omega, Or.inl ⟨eq, by omega⟩⟩
      · rcases failure with ⟨eq, bound⟩
        exact ⟨rfl, rfl, positive, by omega, Or.inr ⟨eq, by omega⟩⟩

/-- Every input in the admitted depth domain has a complete execution. -/
theorem frame_total (x d : Nat) (positive : 1 ≤ d) (bounded : d ≤ 256) :
    ∃ outcome, Frame x d outcome d (publication outcome) := by
  induction x generalizing d with
  | zero =>
      by_cases admitted : d < 256
      · exact ⟨.success, Frame.base d positive admitted⟩
      · have eq : d = 256 := by omega
        subst d
        exact ⟨.depthFailure, Frame.exhausted 0⟩
  | succ x ih =>
      by_cases admitted : d < 256
      · obtain ⟨outcome, child⟩ := ih (d + 1) (by omega) (by omega)
        exact ⟨outcome, Frame.step x d positive admitted outcome child⟩
      · have eq : d = 256 := by omega
        subst d
        exact ⟨.depthFailure, Frame.exhausted (x + 1)⟩

/-- A success exists exactly below the depth limit. -/
theorem success_iff (x d : Nat) (positive : 1 ≤ d) (bounded : d ≤ 256) :
    Frame x d .success d (some 0) ↔ x + d < 256 := by
  constructor
  · intro run
    have h := (frame_sound run).2.2.2.2
    rcases h with h | h
    · exact h.2
    · cases h.1
  · intro bound
    obtain ⟨outcome, run⟩ := frame_total x d positive bounded
    have h := (frame_sound run).2.2.2.2
    rcases h with h | h
    · rcases h with ⟨eq, _⟩
      subst outcome
      exact run
    · omega

/-- A depth failure exists exactly at or beyond the depth limit. -/
theorem depth_failure_iff (x d : Nat) (positive : 1 ≤ d) (bounded : d ≤ 256) :
    Frame x d .depthFailure d none ↔ 256 ≤ x + d := by
  constructor
  · intro run
    have h := (frame_sound run).2.2.2.2
    rcases h with h | h
    · cases h.1
    · exact h.2
  · intro bound
    obtain ⟨outcome, run⟩ := frame_total x d positive bounded
    have h := (frame_sound run).2.2.2.2
    rcases h with h | h
    · omega
    · rcases h with ⟨eq, _⟩
      subst outcome
      exact run

/-- At entry depth one, 254 succeeds and 255 exhausts the limit. -/
theorem entry_boundary :
    Frame 254 1 .success 1 (some 0) ∧ Frame 255 1 .depthFailure 1 none := by
  constructor
  · apply (success_iff 254 1 (by omega) (by omega)).2
    omega
  · apply (depth_failure_iff 255 1 (by omega) (by omega)).2
    omega

#print axioms frame_sound
#print axioms frame_total
#print axioms success_iff
#print axioms depth_failure_iff
#print axioms entry_boundary

end Countdown
