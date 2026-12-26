import RangeExpression

/- Signed i64 arithmetic after interval analysis permits the direct Wasm
   instruction. BitVec operations are total. The validity hypothesis retains
   the source exclusions for division and remainder even where Wasm returns
   a value, such as signed minimum rem -1. -/
namespace RangeSigned

open RangeExpression

def applyOp (op : Op) (x y : BitVec 64) : BitVec 64 :=
  match op with
  | .add => x + y
  | .sub => x - y
  | .mul => x * y
  | .div => x.sdiv y
  | .rem => x.srem y

private theorem unwrapped {z : Int} (fit : inside (-(2^63), 2^63-1) z) :
    z.bmod (2^64) = z := by
  rw [← BitVec.toInt_ofInt (n := 64)]
  apply BitVec.toInt_ofInt_eq_self (by decide) fit.1
  change z < 2^63
  have upper : z ≤ 2^63-1 := fit.2
  omega

theorem word (op : Op) (x y : BitVec 64)
    (ok : valid (-(2^63), 2^63-1) op x.toInt y.toInt = true)
    (fit : inside (-(2^63), 2^63-1) (value op x.toInt y.toInt)) :
    (applyOp op x y).toInt = value op x.toInt y.toInt := by
  cases op with
  | add => exact (BitVec.toInt_add x y).trans (unwrapped fit)
  | sub => exact (BitVec.toInt_sub x y).trans (unwrapped fit)
  | mul => exact (BitVec.toInt_mul x y).trans (unwrapped fit)
  | div =>
    simp only [valid, decide_eq_true_eq] at ok
    apply BitVec.toInt_sdiv_of_ne_or_ne
    by_cases h : x = BitVec.intMin 64
    · right
      intro minusOne
      subst x
      subst y
      exact ok.2 ⟨by decide, by decide⟩
    · exact .inl h
  | rem => exact BitVec.toInt_srem x y

#print axioms word
end RangeSigned
