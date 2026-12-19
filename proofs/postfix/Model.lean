import Std

namespace Postfix

inductive Expr where
  | digit (n : Fin 10)
  | add (a b : Expr)
  | sub (a b : Expr)
  | mul (a b : Expr)
  | neg (a : Expr)

inductive Instr where
  | push (n : Fin 10)
  | add | sub | mul | neg

def value : Expr → Int
  | .digit n => n.val
  | .add a b => value a + value b
  | .sub a b => value a - value b
  | .mul a b => value a * value b
  | .neg a => -value a

def leaves : Expr → Nat
  | .digit _ => 1
  | .add a b | .sub a b | .mul a b => leaves a + leaves b
  | .neg a => leaves a

def code : Expr → List Instr
  | .digit n => [.push n]
  | .add a b => code a ++ code b ++ [.add]
  | .sub a b => code a ++ code b ++ [.sub]
  | .mul a b => code a ++ code b ++ [.mul]
  | .neg a => code a ++ [.neg]

def step : Instr → List Int → Option (List Int)
  | .push n, s => some ((n.val : Int) :: s)
  | .add, b :: a :: s => some ((a + b) :: s)
  | .sub, b :: a :: s => some ((a - b) :: s)
  | .mul, b :: a :: s => some ((a * b) :: s)
  | .neg, a :: s => some (-a :: s)
  | _, _ => none

def run : List Instr → List Int → Option (List Int)
  | [], s => some s
  | i :: is, s => (step i s).bind (run is)

theorem run_append (p q : List Instr) (s : List Int) :
    run (p ++ q) s = (run p s).bind (run q) := by
  induction p generalizing s with
  | nil => rfl
  | cons i p ih =>
    simp only [List.cons_append, run]
    cases h : step i s with
    | none => rfl
    | some t => simp [ih]

theorem code_correct (e : Expr) (s : List Int) :
    run (code e) s = some (value e :: s) := by
  induction e generalizing s with
  | digit n => rfl
  | add a b ia ib => simp [code, run_append, ia, ib, run, step, value]
  | sub a b ia ib => simp [code, run_append, ia, ib, run, step, value]
  | mul a b ia ib => simp [code, run_append, ia, ib, run, step, value]
  | neg a ia => simp [code, run_append, ia, run, step, value]

theorem positive_leaves (e : Expr) : 1 ≤ leaves e := by
  induction e <;> simp_all [leaves] <;> omega

theorem power_at_least_two (e : Expr) : 2 ≤ 9 ^ leaves e := by
  have h := Nat.pow_le_pow_right (by decide : 0 < 9) (positive_leaves e)
  simp only [Nat.pow_one] at h
  omega

theorem magnitude (e : Expr) : (value e).natAbs ≤ 9 ^ leaves e := by
  induction e with
  | digit n =>
    simp only [value, leaves, Nat.pow_one, Int.natAbs_natCast]
    omega
  | neg a ih => simpa [value, leaves] using ih
  | add a b ia ib =>
    simp only [value, leaves, Nat.pow_add]
    exact Nat.le_trans (Int.natAbs_add_le _ _) (Nat.le_trans (Nat.add_le_add ia ib)
      (Nat.add_le_mul (power_at_least_two a) (power_at_least_two b)))
  | sub a b ia ib =>
    simp only [value, leaves, Nat.pow_add]
    exact Nat.le_trans (Int.natAbs_sub_le _ _) (Nat.le_trans (Nat.add_le_add ia ib)
      (Nat.add_le_mul (power_at_least_two a) (power_at_least_two b)))
  | mul a b ia ib =>
    simp only [value, leaves, Nat.pow_add, Int.natAbs_mul]
    exact Nat.mul_le_mul ia ib

theorem i64_magnitude (e : Expr) (h : leaves e ≤ 16) :
    (value e).natAbs < 9223372036854775808 := by
  have hp : 9 ^ leaves e ≤ 9 ^ 16 := Nat.pow_le_pow_right (by decide) h
  have hb : 9 ^ 16 < 9223372036854775808 := by decide
  exact Nat.lt_of_le_of_lt (Nat.le_trans (magnitude e) hp) hb

theorem leaves_bound (e : Expr) : 2 * leaves e ≤ (code e).length + 1 := by
  induction e <;> simp [leaves, code] <;> omega

def fits : Expr → Prop
  | .digit _ => True
  | .neg a => (value (.neg a)).natAbs < 9223372036854775808 ∧ fits a
  | .add a b => (value (.add a b)).natAbs < 9223372036854775808 ∧ fits a ∧ fits b
  | .sub a b => (value (.sub a b)).natAbs < 9223372036854775808 ∧ fits a ∧ fits b
  | .mul a b => (value (.mul a b)).natAbs < 9223372036854775808 ∧ fits a ∧ fits b

theorem all_intermediates_fit (e : Expr) (h : leaves e ≤ 16) : fits e := by
  induction e with
  | digit n => trivial
  | neg a ih => exact ⟨i64_magnitude _ h, ih h⟩
  | add a b ia ib | sub a b ia ib | mul a b ia ib =>
    have bound := i64_magnitude _ h
    simp only [leaves] at h
    exact ⟨bound, ia (by omega), ib (by omega)⟩

theorem bounded_translation (e : Expr) (s : List Int) (h : (code e).length ≤ 31) :
    run (code e) s = some (value e :: s) ∧ fits e := by
  have := leaves_bound e
  exact ⟨code_correct e s, all_intermediates_fit e (by omega)⟩

example : (7 : Int) - 2 ≠ 2 - 7 := by decide
#print axioms bounded_translation
#print axioms code_correct
#print axioms magnitude
#print axioms i64_magnitude
end Postfix
