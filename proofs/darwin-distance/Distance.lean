import Std

namespace Distance

def lo : Int := -(2^63)
def hi : Int := 2^63 - 1

inductive Outcome where
  | ok (value : Int)
  | arithmetic (code : Nat)
  | depth
  deriving DecidableEq

def run (a b : Int) (depth : Nat) : Outcome :=
  if depth ≥ 256 then .depth else
    let d := a - b
    if d < lo ∨ d > hi then .arithmetic 2 else
      if d < 0 then
        if d = lo then .arithmetic 8 else .ok (-d)
      else .ok d

theorem ordered (a b : Int) (depth : Nat) :
    run a b depth =
      if depth ≥ 256 then .depth else
      if a - b < lo ∨ a - b > hi then .arithmetic 2 else
      if a - b = lo then .arithmetic 8 else .ok (max (a - b) (b - a)) := by
  unfold run lo hi
  dsimp only
  repeat' split
  all_goals first | rfl | omega | (congr 1; omega)

theorem exact (a b v : Int) (depth : Nat) :
    run a b depth = .ok v ↔
      depth < 256 ∧ max (a - b) (b - a) ≤ hi ∧ v = max (a - b) (b - a) := by
  rw [ordered]
  unfold lo hi
  repeat' split
  all_goals simp <;> omega

theorem wide (a b : Int) (ha : lo ≤ a ∧ a ≤ hi) (hb : lo ≤ b ∧ b ≤ hi) :
    -(2^64) < a - b ∧ a - b < 2^64 := by
  unfold lo hi at *
  omega

#print axioms ordered
#print axioms exact
#print axioms wide
end Distance
