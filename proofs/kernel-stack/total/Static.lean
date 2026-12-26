namespace CoreBytes.StackProof
open Kernel0 Bridge

theorem weight_append (xs ys : List Op) : weight (xs ++ ys) = weight xs + weight ys := by
  induction xs with
  | nil => simp [weight]
  | cons op xs ih =>
    cases op <;> simp only [List.cons_append, weight, ih, Nat.add_assoc]

theorem length_le_weight (ops : List Op) : ops.length ≤ weight ops := by
  induction ops with
  | nil => exact Nat.zero_le _
  | cons op ops ih =>
    cases op <;> simp only [List.length_cons, weight] <;> omega

private theorem popPrefix (params base : List Nat) :
    popTypes params (params ++ base) = some base := by
  induction params with
  | nil => rfl
  | cons t ts ih => simp [popTypes, ih]

-- Fuel drops only once per instruction in the outer list. A branch checks
-- both arms on fresh stacks, each using a copy of the remaining fuel.
-- The continuation is arbitrary, so it may itself fail type checking.
theorem Typed.prefixCheck {phase targets arity slots ops s t}
    (ok : Typed phase targets arity slots ops s t) (fuel : Nat) (enough : weight ops ≤ fuel)
    (tail : List Op) :
    stackTypes phase targets arity slots fuel (ops ++ tail) s =
      stackTypes phase targets arity slots (fuel - ops.length) tail t := by
  induction ok generalizing fuel tail with
  | empty => rfl
  | @join l r _ _ _ _ _ left right =>
    rw [weight_append] at enough
    have le := length_le_weight l
    rw [List.append_assoc, left fuel (by omega), right _ (by omega), List.length_append, Nat.sub_sub]
  | num =>
    cases fuel
    · simp [weight] at enough
    rfl
  | flag b =>
    cases fuel
    · simp [weight] at enough
    cases b <;> rfl
  | get ne found =>
    cases fuel
    · simp [weight] at enough
    simp [stackTypes, ne, found, guard]
  | put gt found =>
    cases fuel
    · simp [weight] at enough
    simp [stackTypes, gt, found, guard, popTypes]
  | invoke found =>
    cases fuel
    · simp [weight] at enough
    simp [stackTypes, found, popPrefix]
  | flip =>
    cases fuel
    · simp [weight] at enough
    rfl
  | cmp ty op _ =>
    cases fuel
    · simp [weight] at enough
    cases ty <;> cases op <;> rfl
  | tee gt found =>
    cases fuel
    · simp [weight] at enough
    simp [stackTypes, gt, found, guard, popTypes]
  | @code _ i _ _ known =>
    cases fuel
    · simp [weight] at enough
    have : i ≠ 69 := by
      rintro rfl
      cases known
    simp [stackTypes, known, popPrefix]
  | cond _ _ left right =>
    simp only [weight] at enough
    cases fuel with
    | zero => omega
    | succ k =>
      have yes := left k (by omega) []
      have no := right k (by omega) []
      rw [List.append_nil, stackTypes] at yes no
      simp [stackTypes, yes, no, guard, popTypes]
  | refuse =>
    cases fuel
    · simp [weight] at enough
    simp [stackTypes, refuses, guard, popTypes]

theorem Typed.check {phase targets arity slots ops s t}
    (ok : Typed phase targets arity slots ops s t) (fuel : Nat) (enough : weight ops ≤ fuel) :
    stackTypes phase targets arity slots fuel ops s = some t := by
  simpa [stackTypes] using ok.prefixCheck fuel enough []

end CoreBytes.StackProof
