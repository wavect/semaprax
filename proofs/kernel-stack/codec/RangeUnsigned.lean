import RangeExpression

namespace RangeUnsigned

open RangeExpression

/-- The i64 arithmetic instructions used for a 64-bit unsigned operand.
    Lean's division and remainder are total. Their Wasm counterparts
    require a nonzero divisor, supplied by the source validity check. -/
def applyOp (op : Op) (x y : BitVec 64) : BitVec 64 :=
  match op with
  | .add => x + y
  | .sub => x - y
  | .mul => x * y
  | .div => x.udiv y
  | .rem => x.umod y

theorem divisor (op : Op) (x y : BitVec 64)
    (ok : valid (0, 2^64-1) op (x.toNat : Int) (y.toNat : Int) = true)
    (usesDivisor : op = .div ∨ op = .rem) : y.toNat ≠ 0 := by
  rcases usesDivisor with rfl | rfl <;>
    simp only [valid, decide_eq_true_eq] at ok <;> omega

private theorem fitsNat {n : Nat} (h : inside (0, 2^64-1) (n : Int)) :
    n < 2^64 := by
  unfold inside at h
  omega

theorem word (op : Op) (x y : BitVec 64)
    (ok : valid (0, 2^64-1) op (x.toNat : Int) (y.toNat : Int) = true)
    (fit : inside (0, 2^64-1) (value op (x.toNat : Int) (y.toNat : Int))) :
    ((applyOp op x y).toNat : Int) = value op (x.toNat : Int) (y.toNat : Int) := by
  -- Validity rules out Wasm traps via divisor. The equality of the total
  -- functions only needs the result to fit.
  clear ok
  cases op
  | add =>
    have h : x.toNat + y.toNat < 2^64 := fitsNat (n := x.toNat + y.toNat) fit
    exact congrArg (fun n : Nat => (n : Int)) (BitVec.toNat_add_of_lt h)
  | sub =>
    have h : y.toNat ≤ x.toNat := by
      have lo : 0 ≤ (x.toNat : Int) - (y.toNat : Int) := fit.1
      omega
    change ((x - y).toNat : Int) = (x.toNat : Int) - (y.toNat : Int)
    rw [BitVec.toNat_sub_of_le (BitVec.le_def.mpr h)]
    exact Int.ofNat_sub h
  | mul =>
    have h : x.toNat * y.toNat < 2^64 := fitsNat (n := x.toNat * y.toNat) fit
    exact congrArg (fun n : Nat => (n : Int)) (BitVec.toNat_mul_of_lt h)
  | div => exact Int.ofNat_tdiv x.toNat y.toNat
  | rem => exact Int.ofNat_tmod x.toNat y.toNat

#print axioms divisor
#print axioms word

end RangeUnsigned
