import Model

namespace PostfixX86

abbrev Word := BitVec 64
structure State where
  rax : Word
  rcx : Word
  stack : List Word

def encode : Postfix.Expr → List Nat
  | .digit n => [0x6a, n.val]
  | .neg a => encode a ++ [0x58,0x48,0xf7,0xd8,0x50]
  | .add a b => encode a ++ encode b ++ [0x59,0x58,0x48,0x01,0xc8,0x50]
  | .sub a b => encode a ++ encode b ++ [0x59,0x58,0x48,0x29,0xc8,0x50]
  | .mul a b => encode a ++ encode b ++ [0x59,0x58,0x48,0x0f,0xaf,0xc1,0x50]

def exec : List Nat → State → Option State
  | [], s => some s
  | 0x6a :: n :: rest, s => if n < 128 then exec rest {s with stack := BitVec.ofNat 64 n :: s.stack} else none
  | 0x58 :: rest, ⟨_, c, a :: tail⟩ => exec rest ⟨a,c,tail⟩
  | 0x59 :: rest, ⟨a, _, b :: tail⟩ => exec rest ⟨a,b,tail⟩
  | 0x50 :: rest, s => exec rest {s with stack := s.rax :: s.stack}
  | 0x48 :: 0xf7 :: 0xd8 :: rest, s => exec rest {s with rax := -s.rax}
  | 0x48 :: 0x01 :: 0xc8 :: rest, s => exec rest {s with rax := s.rax + s.rcx}
  | 0x48 :: 0x29 :: 0xc8 :: rest, s => exec rest {s with rax := s.rax - s.rcx}
  | 0x48 :: 0x0f :: 0xaf :: 0xc1 :: rest, s => exec rest {s with rax := s.rax * s.rcx}
  | _, _ => none

-- The compiler sequences each child left to right. The saved left value
-- survives the right child's arbitrary register changes on the machine stack.
def finalRax : Postfix.Expr → Word → Word → Word
  | .digit _, a, _ => a
  | .neg e, _, _ => BitVec.ofInt 64 (-(Postfix.value e))
  | .add a b, _, _ => BitVec.ofInt 64 (Postfix.value a + Postfix.value b)
  | .sub a b, _, _ => BitVec.ofInt 64 (Postfix.value a - Postfix.value b)
  | .mul a b, _, _ => BitVec.ofInt 64 (Postfix.value a * Postfix.value b)

def finalRcx : Postfix.Expr → Word → Word → Word
  | .digit _, _, c => c
  | .neg e, a, c => finalRcx e a c
  | .add _ b, _, _ | .sub _ b, _, _ | .mul _ b, _, _ => BitVec.ofInt 64 (Postfix.value b)

theorem encode_continuation (e : Postfix.Expr) (tail : List Word) (a c : Word) (suffix : List Nat) :
    exec (encode e ++ suffix) ⟨a,c,tail⟩ =
      exec suffix ⟨finalRax e a c, finalRcx e a c, BitVec.ofInt 64 (Postfix.value e) :: tail⟩ := by
  induction e generalizing tail a c suffix with
  | digit n =>
    have h : n.val < 128 := by have := n.isLt; omega
    simp [encode, exec, finalRax, finalRcx, Postfix.value, h, BitVec.ofInt_natCast]
  | neg e ih =>
    simp [encode, List.append_assoc, ih, exec, finalRax, finalRcx, Postfix.value, BitVec.ofInt_neg]
  | add x y ix iy =>
    simp [encode, List.append_assoc, ix, iy, exec, finalRax, finalRcx, Postfix.value, BitVec.ofInt_add]
  | sub x y ix iy =>
    simp [encode, List.append_assoc, ix, iy, exec, finalRax, finalRcx, Postfix.value,
      Int.sub_eq_add_neg, BitVec.ofInt_add, BitVec.ofInt_neg, BitVec.sub_eq_add_neg]
  | mul x y ix iy =>
    simp [encode, List.append_assoc, ix, iy, exec, finalRax, finalRcx, Postfix.value, BitVec.ofInt_mul]

theorem encode_correct (e : Postfix.Expr) (tail : List Word) (a c : Word) :
    exec (encode e) ⟨a,c,tail⟩ = some
      ⟨finalRax e a c, finalRcx e a c, BitVec.ofInt 64 (Postfix.value e) :: tail⟩ := by
  simpa [exec] using encode_continuation e tail a c []

example (a c : Word) : exec [0x58] ⟨a,c,[]⟩ = none := rfl
example (a c : Word) : exec [0xff] ⟨a,c,[]⟩ = none := rfl
example : (BitVec.ofInt 64 7 - BitVec.ofInt 64 2) ≠
    (BitVec.ofInt 64 2 - BitVec.ofInt 64 7) := by decide
#print axioms encode_continuation
#print axioms encode_correct
end PostfixX86
