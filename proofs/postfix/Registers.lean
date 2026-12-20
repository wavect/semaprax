import Std

namespace PostfixRegisters

abbrev Ordinal := Fin 31

def pack : List Ordinal → Nat
  | [] => 0
  | x :: xs => x.val + 32 * pack xs

theorem top (x : Ordinal) (xs : List Ordinal) :
    pack (x :: xs) % 32 = x.val := by
  have hx : x.val < 32 := by have := x.isLt; omega
  simp only [pack]
  omega

theorem tail (x : Ordinal) (xs : List Ordinal) :
    pack (x :: xs) / 32 = pack xs := by
  have hx : x.val < 32 := by have := x.isLt; omega
  simp only [pack]
  omega

theorem second (x y : Ordinal) (xs : List Ordinal) :
    pack (x :: y :: xs) / 32 % 32 = y.val := by
  rw [tail, top]

theorem push (n : Ordinal) (xs : List Ordinal) :
    pack xs * 32 + n.val = pack (n :: xs) := by
  simp [pack, Nat.mul_comm, Nat.add_comm]

theorem replace_unary (n x : Ordinal) (xs : List Ordinal) :
    pack (x :: xs) / 32 * 32 + n.val = pack (n :: xs) := by
  rw [tail, push]

theorem replace_binary (n x y : Ordinal) (xs : List Ordinal) :
    pack (x :: y :: xs) / 1024 * 32 + n.val = pack (n :: xs) := by
  have h : pack (x :: y :: xs) / 1024 = pack xs := by
    rw [show 1024 = 32 * 32 by decide, ← Nat.div_div_eq_div_mul, tail, tail]
  rw [h, push]

theorem pack_bound (xs : List Ordinal) : pack xs < 32 ^ xs.length := by
  induction xs with
  | nil => simp [pack]
  | cons x xs ih =>
    simp only [pack, List.length_cons, Nat.pow_succ]
    have hx : x.val < 31 := x.isLt
    omega

theorem eight_registers (xs : List Ordinal) (h : xs.length ≤ 8) :
    pack xs < 1099511627776 := by
  have hp : 32 ^ xs.length ≤ 32 ^ 8 := Nat.pow_le_pow_right (by decide) h
  have hn : 32 ^ 8 = 1099511627776 := by decide
  rw [hn] at hp
  exact Nat.lt_of_lt_of_le (pack_bound xs) hp

example : (7 : Int) - 2 ≠ 2 - 7 := by decide
#print axioms top
#print axioms second
#print axioms push
#print axioms replace_unary
#print axioms replace_binary
#print axioms eight_registers
end PostfixRegisters
