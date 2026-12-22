import Std

namespace Remainder

-- SDIV X8, X1, X2 followed by MSUB X8, X8, X2, X1, with 64-bit intermediates.
def result (a b : BitVec 64) : BitVec 64 := a - a.sdiv b * b

theorem msub (a b : BitVec 64) (safe : a ≠ BitVec.intMin 64 ∨ b ≠ -1) :
    (result a b).toInt = a.toInt.tmod b.toInt := by
  have h := BitVec.toInt_sdiv_of_ne_or_ne a b safe
  have r : a.srem b = result a b := by
    calc
      a.srem b = BitVec.ofInt 64 (a.srem b).toInt := BitVec.ofInt_toInt.symm
      _ = result a b := by
        rw [BitVec.toInt_srem, Int.tmod_def, ← h, Int.mul_comm, Int.sub_eq_add_neg,
            BitVec.ofInt_add, BitVec.ofInt_neg, BitVec.ofInt_mul, BitVec.ofInt_toInt,
            BitVec.ofInt_toInt, BitVec.ofInt_toInt, result, BitVec.sub_eq_add_neg]
  rw [← r, BitVec.toInt_srem]

inductive Outcome where
  | ok (value : Int)
  | arithmetic (code : Nat)
  | depth

def run (a b : BitVec 64) (depth : Nat) : Outcome :=
  if depth ≥ 256 then .depth else
  if b = 0 then .arithmetic 6 else
  if a = BitVec.intMin 64 then
    if b = -1 then .arithmetic 7 else .ok (result a b).toInt
  else .ok (result a b).toInt

theorem ordered (a b : BitVec 64) (depth : Nat) :
    run a b depth =
      if depth ≥ 256 then .depth else
      if b = 0 then .arithmetic 6 else
      if a = BitVec.intMin 64 ∧ b = -1 then .arithmetic 7 else
      .ok (a.toInt.tmod b.toInt) := by
  unfold run
  split
  · rfl
  split
  · rfl
  split
  next hm =>
    split
    next hn => rw [ite_eq_left ⟨hm, hn⟩]
    next hn => rw [ite_eq_right (fun h => hn h.2), msub a b (.inr hn)]
  next hm => rw [ite_eq_right (fun h => hm h.1), msub a b (.inl hm)]

theorem signedMagnitude (a b : Int) :
    a.tmod b = if a < 0 then -Int.ofNat (a.natAbs % b.natAbs)
               else Int.ofNat (a.natAbs % b.natAbs) := by
  cases a <;> cases b <;> simp [Int.tmod] <;> omega

theorem truncate (a b : Int) :
    a.tdiv b = if (a < 0) ↔ (b < 0) then
      Int.ofNat (a.natAbs / b.natAbs) else -(Int.ofNat (a.natAbs / b.natAbs)) := by
  cases a <;> cases b <;> simp [Int.tdiv] <;> omega

#print axioms ordered
#print axioms signedMagnitude
#print axioms truncate
end Remainder
