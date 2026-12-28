import Std

/- The positive-divisor branch of BinaryOp::Div in src/wasm/ranges.rs.
   Assume the operand intervals already enclose the evaluated operands.
   Int.tdiv rounds toward zero, including when a numerator is negative. -/
namespace RangeDivision

-- A quotient of a nonnegative numerator still fits when multiplied by
-- the smaller divisor. Thus decreasing the divisor cannot lower it.
private theorem nonnegative {n c d : Int} (hn : 0 ≤ n) (pos : 0 < c) (cd : c ≤ d) :
    n.tdiv d ≤ n.tdiv c := by
  apply Int.le_tdiv_of_mul_le pos
  rw [Int.mul_comm (n.tdiv d)]
  have hq : 0 ≤ n.tdiv d := Int.tdiv_nonneg hn (by omega)
  exact Int.le_trans (Int.mul_le_mul_of_nonneg_right cd hq) (Int.mul_tdiv_self_le hn)

private theorem negative {n c d : Int} (hn : n < 0) (pos : 0 < c) (cd : c ≤ d) :
    n.tdiv c ≤ n.tdiv d := by
  have h := nonnegative (n := -n) (by omega) pos cd
  rw [Int.neg_tdiv, Int.neg_tdiv] at h
  exact Int.le_of_neg_le_neg h

-- First bound the numerator with y fixed. Each endpoint then chooses
-- its own extremal divisor, so an interval may straddle zero.
theorem bounds {a b c d x y : Int} (ax : a ≤ x) (xb : x ≤ b) (cy : c ≤ y)
    (yd : y ≤ d) (pos : 0 < c) :
    (if a < 0 then a.tdiv c else a.tdiv d) ≤ x.tdiv y ∧
    x.tdiv y ≤ (if b < 0 then b.tdiv d else b.tdiv c) := by
  have py : 0 < y := Int.lt_of_lt_of_le pos cy
  constructor
  · refine Int.le_trans ?_ (Int.tdiv_le_tdiv py ax)
    split
    · exact negative ‹a < 0› pos cy
    · exact nonnegative (by omega) py yd
  · refine Int.le_trans (Int.tdiv_le_tdiv py xb) ?_
    split
    · exact negative ‹b < 0› py yd
    · exact nonnegative (by omega) pos cy

#print axioms bounds
end RangeDivision
