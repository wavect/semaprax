/- Append after Kernel0.lean. Model the signed BigInt imports and the
   semaprax.arithmetic.v1 codes in src/wasm/browser_runtime.js. The model
   assumes exact integer arithmetic and the stated JS exception behavior. -/
namespace CheckedArith
open Kernel0 (i64Min i64Max)

private def checked (value : Int) (code : Nat) : Except Nat Int :=
  if value < i64Min ∨ value > i64Max then .error code else .ok value

-- BigInt division discards the fractional part. Compute both magnitudes
-- in Nat, then restore the quotient sign and the dividend sign respectively.
private def quotient (a b : Int) : Int :=
  let q := Int.ofNat (a.natAbs / b.natAbs)
  if (a < 0) ↔ (b < 0) then q else -q

private def remainder (a b : Int) : Int :=
  let r := Int.ofNat (a.natAbs % b.natAbs)
  if a < 0 then -r else r

def binary (op : Kernel0.ArithOp) (a b : Int) : Except Nat Int :=
  match op with
  | .add => checked (a + b) 1
  | .sub => checked (a - b) 2
  | .mul => checked (a * b) 3
  | .div =>
    if b = 0 then .error 4
    else if a = i64Min ∧ b = -1 then .error 5
    else .ok (quotient a b)
  | .mod =>
    if b = 0 then .error 6
    else if a = i64Min ∧ b = -1 then .error 7
    else .ok (remainder a b)

def unary (a : Int) : Except Nat Int := checked (-a) 8

private theorem quotient_eq (a b : Int) : quotient a b = a.tdiv b := by
  cases a <;> cases b <;> simp [quotient, Int.tdiv] <;> omega

private theorem remainder_eq (a b : Int) : remainder a b = a.tmod b := by
  cases a <;> cases b <;> simp [remainder, Int.tmod] <;> omega

-- The only magnitude that can produce an oversized quotient is 2^63.
-- A divisor of magnitude greater than one strictly reduces that magnitude.
private theorem quotient_range (a b : Int) (ha : i64Min ≤ a ∧ a ≤ i64Max)
    (nz : b ≠ 0) (safe : ¬(a = i64Min ∧ b = -1)) :
    i64Min ≤ a.tdiv b ∧ a.tdiv b ≤ i64Max := by
  unfold i64Min i64Max at *
  have bound := Int.natAbs_tdiv_le_natAbs a b
  by_cases min : a = -(2 ^ 63)
  · by_cases unit : b = 1
    · rw [unit, Int.tdiv_one]
      exact ha
    have strict : (a.tdiv b).natAbs < a.natAbs := by
      rw [Int.natAbs_tdiv]
      exact Nat.div_lt_self (n := a.natAbs) (k := b.natAbs) (by omega) (by omega)
    omega
  · omega

private theorem remainder_range (a b : Int) (hb : i64Min ≤ b ∧ b ≤ i64Max)
    (nz : b ≠ 0) : i64Min ≤ a.tmod b ∧ a.tmod b ≤ i64Max := by
  unfold i64Min i64Max at *
  have strict := Nat.mod_lt a.natAbs (show 0 < b.natAbs by omega)
  rw [← Int.natAbs_tmod] at strict
  omega

private theorem checked_agrees (v : Int) (code : Nat) :
    (checked v code).toOption = if i64Min ≤ v ∧ v ≤ i64Max then some v else none := by
  unfold checked
  split <;> split <;> first | rfl | omega

theorem binary_agrees (op : Kernel0.ArithOp) (a b : Int)
    (ha : i64Min ≤ a ∧ a ≤ i64Max) (hb : i64Min ≤ b ∧ b ≤ i64Max) :
    (binary op a b).toOption = Kernel0.evalArith op a b := by
  cases op with
  | add | sub | mul => exact checked_agrees _ _
  | div =>
    simp only [binary, Kernel0.evalArith, quotient_eq]
    by_cases zero : b = 0
    · simp [zero, Except.toOption]
    by_cases bad : a = i64Min ∧ b = -1
    · rcases bad with ⟨rfl, rfl⟩
      decide
    simp [zero, bad, quotient_range a b ha zero bad, Except.toOption]
  | mod =>
    simp only [binary, Kernel0.evalArith, remainder_eq, decide_eq_true_eq]
    split <;> first | rfl | split <;> rfl

theorem unary_agrees (a : Int) (ha : i64Min ≤ a ∧ a ≤ i64Max) :
    (unary a).toOption = Kernel0.evalNeg a := by
  unfold unary Kernel0.evalNeg
  rw [checked_agrees]
  unfold i64Min i64Max at *
  split <;> split <;> first | rfl | omega

theorem binary_range (op : Kernel0.ArithOp) (a b : Int)
    (ha : i64Min ≤ a ∧ a ≤ i64Max) (hb : i64Min ≤ b ∧ b ≤ i64Max)
    {v : Int} (ok : binary op a b = .ok v) : i64Min ≤ v ∧ v ≤ i64Max := by
  have h := binary_agrees op a b ha hb
  rw [ok] at h
  change some v = _ at h
  cases op with
  | add | sub | mul =>
    simp only [Kernel0.evalArith] at h
    split at h
    · cases h
      assumption
    · contradiction
  | div =>
    simp only [Kernel0.evalArith] at h
    split at h
    · contradiction
    split at h
    · cases h
      assumption
    · contradiction
  | mod =>
    simp only [Kernel0.evalArith] at h
    split at h
    · contradiction
    split at h
    · contradiction
    cases h
    exact remainder_range a b hb (by assumption)

theorem unary_range (a : Int) (ha : i64Min ≤ a ∧ a ≤ i64Max)
    {v : Int} (ok : unary a = .ok v) : i64Min ≤ v ∧ v ≤ i64Max := by
  have h := unary_agrees a ha
  rw [ok] at h
  change some v = _ at h
  unfold Kernel0.evalNeg at h
  split at h
  · contradiction
  cases h
  unfold i64Min i64Max at *
  omega

-- Keep every status observable even though Kernel-0's Option forgets its code.
example : binary .add i64Max 1 = .error 1 := rfl
example : binary .sub i64Min 1 = .error 2 := rfl
example : binary .mul i64Min (-1) = .error 3 := rfl
example : binary .div i64Min 0 = .error 4 := rfl
example : binary .div i64Min (-1) = .error 5 := rfl
example : binary .mod i64Min 0 = .error 6 := rfl
example : binary .mod i64Min (-1) = .error 7 := rfl
example : unary i64Min = .error 8 := rfl

#print axioms binary_agrees
#print axioms unary_agrees
#print axioms binary_range
#print axioms unary_range
end CheckedArith
