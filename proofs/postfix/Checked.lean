import Linux

namespace PostfixChecked
open PostfixX86
open PostfixLinux (le64 header header_length size_bound receive)

-- After write(1, rsp, 8), compare RAX with 8 and set DIL on a mismatch.
-- EDI was set to 1, so the high 24 bits stay clear across SETNE.
def suffix : List Nat :=
  [184,1,0,0,0, 191,1,0,0,0, 72,137,230, 186,8,0,0,0, 15,5,
   72,131,248,8, 64,15,149,199, 184,60,0,0,0, 15,5]

def link (body : List Nat) : List Nat :=
  header (120 + body.length + suffix.length) ++ (body ++ suffix)

structure StateIO where
  ax : Nat := 0
  fd : Nat := 0
  ptr : Bool := false
  count : Nat := 0
  zero : Bool := false
  output : List Nat := []

-- The raw returned RAX is modeled as an unsigned natural. Linux returns
-- 0..8 delivered bytes or a negative errno encoded as a large unsigned word.
def delivered (w : Word) (ret : Nat) :=
  if ret ≤ 8 then (le64 w.toNat).take ret else []

-- One instruction consumes one unit of fuel. This terminal block contains
-- nine instructions and cannot branch. The final syscall must be exit.
def step (w : Word) (ret : Nat) : Nat → List Nat → StateIO → Option (List Nat × Nat)
  | 0, _, _ => none
  | fuel + 1, code, s =>
    match code with
    | 184 :: n :: 0 :: 0 :: 0 :: rest => step w ret fuel rest {s with ax := n}
    | 191 :: n :: 0 :: 0 :: 0 :: rest => step w ret fuel rest {s with fd := n}
    | 72 :: 137 :: 230 :: rest => step w ret fuel rest {s with ptr := true}
    | 186 :: n :: 0 :: 0 :: 0 :: rest => step w ret fuel rest {s with count := n}
    | 72 :: 131 :: 248 :: 8 :: rest => step w ret fuel rest {s with zero := s.ax == 8}
    | 64 :: 15 :: 149 :: 199 :: rest =>
      step w ret fuel rest {s with fd := s.fd / 256 * 256 + if s.zero then 0 else 1}
    | [15,5] => if s.ax = 60 then some (s.output, s.fd % 256) else none
    | 15 :: 5 :: rest =>
      if s.ax = 1 ∧ s.fd = 1 ∧ s.ptr ∧ s.count = 8 then
        step w ret fuel rest {s with ax := ret, output := s.output ++ delivered w ret}
      else none
    | _ => none

def finish (w : Word) (ret : Nat) := step w ret 9

theorem write_result (w : Word) (ret : Nat) :
    finish w ret suffix {} = some (delivered w ret, if ret = 8 then 0 else 1) := by
  simp only [finish, suffix, step, true_and, and_true, ite_true, List.nil_append,
    beq_iff_eq, Bool.true_eq, Nat.reduceDiv, Nat.zero_mul, Nat.zero_add]
  cases Nat.decEq ret 8 with
  | isTrue h => simp only [h, ite_true]; try rfl
  | isFalse h => simp only [ite_eq_right h]; try rfl

#print axioms finish
#print axioms delivered

def run (image : List Nat) (a c : Word) (tail : List Word) (ret : Nat) :
    Option (List Nat × Nat) :=
  let n := image.length - 120 - suffix.length
  let body := (image.drop 120).take n
  if n ≤ 217 ∧ image = link body then
    match exec body ⟨a,c,tail⟩ with
    | some ⟨_,_,w :: _⟩ => finish w ret suffix {}
    | _ => none
  else none

theorem observed (e : Postfix.Expr) (h : (Postfix.code e).length ≤ 31)
    (a c : Word) (tail : List Word) (ret : Nat) :
    run (link (encode e)) a c tail ret =
      some (delivered (BitVec.ofInt 64 (Postfix.value e)) ret, if ret = 8 then 0 else 1) := by
  have hn : (link (encode e)).length - 120 - suffix.length = (encode e).length := by
    simp only [link, List.length_append, header_length]
    omega
  have hb : ((link (encode e)).drop 120).take (encode e).length = encode e := by
    unfold link
    rw [List.drop_left' (header_length _), List.take_left]
  have hsize : (encode e).length ≤ 217 := by have := size_bound e; omega
  simp only [run, hn, hb, hsize, and_self, ite_true, encode_correct, write_result]

theorem compiled (e : Postfix.Expr) (h : (Postfix.code e).length ≤ 31)
    (a c : Word) (tail : List Word) :
    run (link (encode e)) a c tail 8 =
      some (le64 (BitVec.ofInt 64 (Postfix.value e)).toNat, 0) := by
  rw [observed e h]
  rfl

theorem exact_result (e : Postfix.Expr) (h : (Postfix.code e).length ≤ 31)
    (a c : Word) (tail : List Word) (ret : Nat) :
    (run (link (encode e)) a c tail ret).bind receive =
      if ret = 8 then some (Postfix.value e) else none := by
  by_cases hr : ret = 8
  · subst ret
    rw [compiled e h, ← PostfixLinux.compiled e h a c tail, PostfixLinux.signed_result e h]
    rfl
  · rw [observed e h, ite_eq_right hr, ite_eq_right hr]
    rfl

example : finish 42 3 suffix {} = some ([42,0,0],1) := by decide
example : finish 42 18446744073709551588 suffix {} = some ([],1) := by decide

#print axioms write_result
#print axioms observed
#print axioms compiled
#print axioms exact_result
end PostfixChecked
