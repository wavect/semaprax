import Std

namespace Guarded

inductive Outcome where
  | ok (value : Bool)
  | arithmetic (code : Nat)
  | depth

def run (a b : BitVec 64) (depth : Nat) : Outcome :=
  if depth ≥ 256 then .depth else
  if b = 0 then .ok false else
  if a = BitVec.intMin 64 ∧ b = -1 then .arithmetic 5 else
  .ok (a.toInt.tdiv b.toInt > 3)

theorem zero_short_circuits (a : BitVec 64) (depth : Nat) (h : depth < 256) :
    run a 0 depth = .ok false := by
  simp [run, Nat.not_le_of_gt h]

theorem overflow (depth : Nat) (h : depth < 256) :
    run (BitVec.intMin 64) (-1) depth = .arithmetic 5 := by
  simp [run, Nat.not_le_of_gt h]

theorem depth_first (a b : BitVec 64) (depth : Nat) (h : depth ≥ 256) :
    run a b depth = .depth := by
  simp [run, h]

#print axioms zero_short_circuits
#print axioms overflow
#print axioms depth_first
end Guarded
