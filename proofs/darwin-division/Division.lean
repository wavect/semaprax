import Std

namespace Division

inductive Outcome where
  | ok (value : Int)
  | arithmetic (code : Nat)
  | depth

-- The two comparisons on the overflow path are separate A64 branches.
def run (a b : BitVec 64) (depth : Nat) : Outcome :=
  if depth ≥ 256 then .depth else
  if b = 0 then .arithmetic 4 else
  if a = BitVec.intMin 64 then
    if b = -1 then .arithmetic 5 else .ok (a.sdiv b).toInt
  else .ok (a.sdiv b).toInt

theorem ordered (a b : BitVec 64) (depth : Nat) :
    run a b depth =
      if depth ≥ 256 then .depth else
      if b = 0 then .arithmetic 4 else
      if a = BitVec.intMin 64 ∧ b = -1 then .arithmetic 5 else
      .ok (a.toInt.tdiv b.toInt) := by
  unfold run
  split
  · rfl
  split
  · rfl
  split
  next hm =>
    split
    next hn => rw [ite_eq_left ⟨hm, hn⟩]
    next hn =>
      rw [ite_eq_right (fun h => hn h.2), BitVec.toInt_sdiv_of_ne_or_ne a b (.inr hn)]
  next hm =>
    rw [ite_eq_right (fun h => hm h.1), BitVec.toInt_sdiv_of_ne_or_ne a b (.inl hm)]

-- Equivalent to taking the unsigned magnitude quotient and restoring its sign.
theorem truncate (a b : Int) :
    a.tdiv b = if (a < 0) ↔ (b < 0) then
      Int.ofNat (a.natAbs / b.natAbs) else -(Int.ofNat (a.natAbs / b.natAbs)) := by
  cases a <;> cases b <;> simp [Int.tdiv] <;> omega

#print axioms ordered
#print axioms truncate
end Division
