import Std

/-! The positive-divisor remainder arm of `src/wasm/ranges.rs`.
    The premises describe the operand intervals supplied by the analysis.
    Signed remainder uses division truncated toward zero. -/

namespace RangeRemainder

private theorem nonnegative {x y : Int} (hx : 0 ≤ x) (hy : 0 < y) :
    0 ≤ x.tmod y ∧ x.tmod y ≤ x ∧ x.tmod y < y := by
  have lt := Int.tmod_lt_of_pos x hy
  refine ⟨Int.tmod_nonneg y hx, ?_, lt⟩
  by_cases small : x < y
  · simp only [Int.tmod_eq_of_lt hx small, Int.le_refl]
  · omega

theorem bounds {a b c d x y : Int} (ax : a ≤ x) (xb : x ≤ b)
    (cy : c ≤ y) (yd : y ≤ d) (pos : 0 < c) :
    max (min a 0) (1 - d) ≤ x.tmod y ∧ x.tmod y ≤ min (max b 0) (d - 1) := by
  have hy : 0 < y := Int.lt_of_lt_of_le pos cy
  rw [Int.max_le, Int.le_min]
  by_cases hx : 0 ≤ x
  · obtain ⟨lo, dividend, divisor⟩ := nonnegative hx hy
    have lower := Int.min_le_right a 0
    have upper := Int.le_max_left b 0
    omega
  · have reflected := nonnegative (x := -x) (by omega) hy
    rw [Int.neg_tmod] at reflected
    obtain ⟨hi, dividend, divisor⟩ := reflected
    have lower := Int.min_le_left a 0
    have upper := Int.le_max_right b 0
    omega

#print axioms bounds

end RangeRemainder
