import Std

namespace Multiply

-- The two instructions share their input registers and produce complementary
-- halves of one signed product. The SMT model checks the high-half comparison
-- against this sign extension criterion for an arbitrary 128-bit word.
def wide (a b : BitVec 64) := BitVec.ofInt 128 (a.toInt * b.toInt)

theorem exactProduct (a b : BitVec 64) :
    (wide a b).toInt = a.toInt * b.toInt := by
  have lower := BitVec.le_toInt_mul_toInt (x := a) (y := b)
  have upper := BitVec.toInt_mul_toInt_le (x := a) (y := b)
  apply BitVec.toInt_ofInt_eq_self (by decide)
  all_goals omega

theorem low (a b : BitVec 64) :
    (wide a b).setWidth 64 = a * b := by
  apply BitVec.toInt_inj.mp
  rw [← BitVec.signExtend_eq_setWidth_of_le _ (by decide),
      BitVec.toInt_signExtend_eq_toInt_bmod_of_le _ (by decide),
      exactProduct, BitVec.toInt_mul]

def fits (p : Int) := -(2^63) ≤ p ∧ p < 2^63

theorem accepted (a b : BitVec 64) :
    ((wide a b).setWidth 64).signExtend 128 = wide a b ↔ fits (a.toInt * b.toInt) := by
  rw [low, ← BitVec.toInt_inj, BitVec.toInt_signExtend_of_le (by decide), exactProduct]
  constructor
  · intro h
    rw [← h]
    exact ⟨BitVec.le_toInt _, BitVec.toInt_lt⟩
  · intro h
    rw [BitVec.toInt_mul, ← BitVec.toInt_ofInt]
    exact BitVec.toInt_ofInt_eq_self (by decide) h.1 h.2

inductive Outcome where
  | ok (value : Int)
  | overflow
  | depth

def run (a b : BitVec 64) (depth : Nat) : Outcome :=
  if depth ≥ 256 then .depth else
  if ((wide a b).setWidth 64).signExtend 128 = wide a b then
    .ok ((wide a b).setWidth 64).toInt
  else .overflow

theorem ordered (a b : BitVec 64) (depth : Nat) :
    run a b depth =
      if depth ≥ 256 then .depth else
      if -(2^63) ≤ a.toInt * b.toInt ∧ a.toInt * b.toInt < 2^63 then
        .ok (a.toInt * b.toInt)
      else .overflow := by
  unfold run
  split
  · rfl
  split
  next h =>
    have out := congrArg BitVec.toInt h
    rw [BitVec.toInt_signExtend_of_le (by decide), exactProduct] at out
    rw [out]
    split
    · rfl
    next r => exact False.elim (r ((accepted a b).mp h))
  next h =>
    split
    next r => exact False.elim (h ((accepted a b).mpr r))
    · rfl

#print axioms exactProduct
#print axioms low
#print axioms accepted
#print axioms ordered
end Multiply
