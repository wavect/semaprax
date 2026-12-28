import Std

/- Model the four i128 saturating products used by Intervals::exact for
   BinaryOp::Mul in src/wasm/ranges.rs. Inputs are mathematical integers.
   The caller must establish the operand intervals independently. -/
namespace RangeProduct

def sat (v : Int) : Int :=
  max (-(2 ^ 127 : Int)) (min ((2 ^ 127 : Int) - 1) v)

def lo (a b c d : Int) : Int :=
  min (min (sat (a * c)) (sat (a * d))) (min (sat (b * c)) (sat (b * d)))

def hi (a b c d : Int) : Int :=
  max (max (sat (a * c)) (sat (a * d))) (max (sat (b * c)) (sat (b * d)))

private theorem sat_mono {u v : Int} (h : u ≤ v) : sat u ≤ sat v := by
  unfold sat
  omega

/-- Hold one endpoint fixed. A negative multiplier reverses the order
    before saturation, which can collapse endpoints but never swaps them. -/
private theorem edge (z : Int) {c d y : Int} (cy : c ≤ y) (yd : y ≤ d) :
    min (sat (z * c)) (sat (z * d)) ≤ sat (z * y) ∧
    sat (z * y) ≤ max (sat (z * c)) (sat (z * d)) := by
  rcases Int.le_total 0 z with pos | neg
  · exact ⟨Int.le_trans (Int.min_le_left _ _) (sat_mono (Int.mul_le_mul_of_nonneg_left cy pos)),
      Int.le_trans (sat_mono (Int.mul_le_mul_of_nonneg_left yd pos)) (Int.le_max_right _ _)⟩
  · exact ⟨Int.le_trans (Int.min_le_right _ _) (sat_mono (Int.mul_le_mul_of_nonpos_left neg yd)),
      Int.le_trans (sat_mono (Int.mul_le_mul_of_nonpos_left neg cy)) (Int.le_max_left _ _)⟩

theorem bounds {a b c d x y : Int} (ax : a ≤ x) (xb : x ≤ b) (cy : c ≤ y) (yd : y ≤ d) :
    lo a b c d ≤ sat (x * y) ∧ sat (x * y) ≤ hi a b c d := by
  obtain ⟨al, ah⟩ := edge a cy yd
  obtain ⟨bl, bh⟩ := edge b cy yd
  unfold lo hi
  rcases Int.le_total 0 y with pos | neg
  · exact ⟨Int.le_trans (Int.min_le_left _ _)
        (Int.le_trans al (sat_mono (Int.mul_le_mul_of_nonneg_right ax pos))),
      Int.le_trans (sat_mono (Int.mul_le_mul_of_nonneg_right xb pos))
        (Int.le_trans bh (Int.le_max_right _ _))⟩
  · exact ⟨Int.le_trans (Int.min_le_right _ _)
        (Int.le_trans bl (sat_mono (Int.mul_le_mul_of_nonpos_right xb neg))),
      Int.le_trans (sat_mono (Int.mul_le_mul_of_nonpos_right ax neg))
        (Int.le_trans ah (Int.le_max_left _ _))⟩

/-- An interval strictly inside both saturation endpoints excludes either
    clamped result, so the mathematical value itself is in the interval. -/
theorem interior {v l h : Int} (lfit : -2^127 < l) (hfit : h < 2^127 - 1)
    (low : l ≤ sat v) (high : sat v ≤ h) : l ≤ v ∧ v ≤ h := by
  unfold sat at low high
  omega

#print axioms bounds
#print axioms interior
end RangeProduct
