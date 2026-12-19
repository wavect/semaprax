import X86

namespace PostfixStack
open PostfixX86

-- The peak above the entry stack, accounting for the retained left operand.
def need : Postfix.Expr → Nat
  | .digit _ => 1
  | .neg a => need a
  | .add a b | .sub a b | .mul a b => max (need a) (1 + need b)

def execBounded : Nat → List Nat → State → Option State
  | _, [], s => some s
  | cap, 0x6a :: n :: rest, s =>
      if n < 128 ∧ s.stack.length < cap then
        execBounded cap rest {s with stack := BitVec.ofNat 64 n :: s.stack}
      else none
  | cap, 0x58 :: rest, ⟨_, c, a :: tail⟩ => execBounded cap rest ⟨a,c,tail⟩
  | cap, 0x59 :: rest, ⟨a, _, b :: tail⟩ => execBounded cap rest ⟨a,b,tail⟩
  | cap, 0x50 :: rest, s =>
      if s.stack.length < cap then execBounded cap rest {s with stack := s.rax :: s.stack} else none
  | cap, 0x48 :: 0xf7 :: 0xd8 :: rest, s => execBounded cap rest {s with rax := -s.rax}
  | cap, 0x48 :: 0x01 :: 0xc8 :: rest, s => execBounded cap rest {s with rax := s.rax + s.rcx}
  | cap, 0x48 :: 0x29 :: 0xc8 :: rest, s => execBounded cap rest {s with rax := s.rax - s.rcx}
  | cap, 0x48 :: 0x0f :: 0xaf :: 0xc1 :: rest, s => execBounded cap rest {s with rax := s.rax * s.rcx}
  | _, _, _ => none

theorem bounded_agrees (cap : Nat) (bytes : List Nat) (s t : State)
    (h : execBounded cap bytes s = some t) : exec bytes s = some t := by
  fun_induction execBounded cap bytes s <;> simp_all [execBounded, exec]

theorem need_positive (e : Postfix.Expr) : 1 ≤ need e := by
  induction e <;> simp_all [need] <;> omega

theorem need_leaves (e : Postfix.Expr) : need e ≤ Postfix.leaves e := by
  induction e with
  | digit n => simp [need, Postfix.leaves]
  | neg a ih => simpa [need, Postfix.leaves] using ih
  | add a b ia ib | sub a b ia ib | mul a b ia ib =>
    have hp := Postfix.positive_leaves a
    simp only [need, Postfix.leaves, Nat.max_le]
    omega

theorem need_sixteen (e : Postfix.Expr) (h : (Postfix.code e).length ≤ 31) :
    need e ≤ 16 := by
  have hl := Postfix.leaves_bound e
  have hn := need_leaves e
  omega

theorem bounded_continuation (e : Postfix.Expr) (tail : List Word) (a c : Word)
    (suffix : List Nat) (cap : Nat) (h : tail.length + need e ≤ cap) :
    execBounded cap (encode e ++ suffix) ⟨a,c,tail⟩ =
      execBounded cap suffix ⟨finalRax e a c, finalRcx e a c,
        BitVec.ofInt 64 (Postfix.value e) :: tail⟩ := by
  induction e generalizing tail a c suffix with
  | digit n =>
    have hn : n.val < 128 := by have := n.isLt; omega
    simp [need] at h
    simp [encode, execBounded, finalRax, finalRcx, Postfix.value, hn,
      show tail.length < cap by omega, BitVec.ofInt_natCast]
  | neg e ih =>
    simp only [need] at h
    have hp := need_positive e
    simp [encode, List.append_assoc, ih _ _ _ _ h, execBounded, finalRax, finalRcx,
      Postfix.value, BitVec.ofInt_neg, show tail.length < cap by omega]
  | add x y ix iy =>
    simp only [need, Nat.max_le] at h
    have hx : tail.length + need x ≤ cap := by omega
    have hy : (BitVec.ofInt 64 (Postfix.value x) :: tail).length + need y ≤ cap := by simp; omega
    simp [encode, List.append_assoc, ix _ _ _ _ hx, iy _ _ _ _ hy, execBounded,
      finalRax, finalRcx, Postfix.value, BitVec.ofInt_add, show tail.length < cap by have := need_positive x; omega]
  | sub x y ix iy =>
    simp only [need, Nat.max_le] at h
    have hx : tail.length + need x ≤ cap := by omega
    have hy : (BitVec.ofInt 64 (Postfix.value x) :: tail).length + need y ≤ cap := by simp; omega
    simp [encode, List.append_assoc, ix _ _ _ _ hx, iy _ _ _ _ hy, execBounded,
      finalRax, finalRcx, Postfix.value, Int.sub_eq_add_neg, BitVec.ofInt_add,
      BitVec.ofInt_neg, BitVec.sub_eq_add_neg, show tail.length < cap by have := need_positive x; omega]
  | mul x y ix iy =>
    simp only [need, Nat.max_le] at h
    have hx : tail.length + need x ≤ cap := by omega
    have hy : (BitVec.ofInt 64 (Postfix.value x) :: tail).length + need y ≤ cap := by simp; omega
    simp [encode, List.append_assoc, ix _ _ _ _ hx, iy _ _ _ _ hy, execBounded,
      finalRax, finalRcx, Postfix.value, BitVec.ofInt_mul, show tail.length < cap by have := need_positive x; omega]

theorem encode_bounded (e : Postfix.Expr) (tail : List Word) (a c : Word)
    (cap : Nat) (h : tail.length + need e ≤ cap) :
    execBounded cap (encode e) ⟨a,c,tail⟩ = some
      ⟨finalRax e a c, finalRcx e a c, BitVec.ofInt 64 (Postfix.value e) :: tail⟩ := by
  simpa [execBounded] using bounded_continuation e tail a c [] cap h

#print axioms bounded_agrees
#print axioms need_leaves
#print axioms need_sixteen
#print axioms encode_bounded
end PostfixStack
