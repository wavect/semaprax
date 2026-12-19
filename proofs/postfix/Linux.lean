import X86

namespace PostfixLinux
open PostfixX86

def le64 (n : Nat) : List Nat :=
  [n % 256, n / 256 % 256, n / 65536 % 256, n / 16777216 % 256,
   n / 4294967296 % 256, n / 1099511627776 % 256, n / 281474976710656 % 256,
   n / 72057594037927936 % 256]

-- ELF64 ET_EXEC. One PT_LOAD at 0x400000 with read and execute permission.
def header (size : Nat) : List Nat :=
  [127,69,76,70,2,1,1,0,0,0,0,0,0,0,0,0, 2,0,62,0,1,0,0,0] ++
  le64 4194424 ++ le64 64 ++ le64 0 ++
  [0,0,0,0,64,0,56,0,1,0,0,0,0,0,0,0, 1,0,0,0,5,0,0,0] ++
  le64 0 ++ le64 4194304 ++ le64 4194304 ++ le64 size ++ le64 size ++ le64 4096

theorem header_length (n : Nat) : (header n).length = 120 := by rfl

-- mov eax,1; mov edi,1; mov rsi,rsp; mov edx,8; syscall
-- mov eax,60; xor edi,edi; syscall
def suffix : List Nat :=
  [184,1,0,0,0, 191,1,0,0,0, 72,137,230, 186,8,0,0,0, 15,5,
   184,60,0,0,0, 49,255, 15,5]

def link (body : List Nat) : List Nat :=
  header (120 + body.length + suffix.length) ++ (body ++ suffix)

-- Only the instructions used by the terminal block. A true pointer flag
-- means that RSI is the unchanged RSP at the start of this block. Model
-- a successful synchronous write, no signals and a single-threaded exit.
structure IOState where
  ax : Nat := 0
  fd : Nat := 0
  ptr : Bool := false
  count : Nat := 0
  output : List Nat := []

def finish (word : Word) : List Nat → IOState → Option (List Nat × Nat)
  | 184 :: n :: 0 :: 0 :: 0 :: rest, s => finish word rest {s with ax := n}
  | 191 :: n :: 0 :: 0 :: 0 :: rest, s => finish word rest {s with fd := n}
  | 72 :: 137 :: 230 :: rest, s => finish word rest {s with ptr := true}
  | 186 :: n :: 0 :: 0 :: 0 :: rest, s => finish word rest {s with count := n}
  | 49 :: 255 :: rest, s => finish word rest {s with fd := 0}
  | 15 :: 5 :: rest, s =>
    if s.ax = 1 ∧ s.fd = 1 ∧ s.ptr ∧ s.count = 8 then
      finish word rest {s with ax := 8, output := s.output ++ le64 word.toNat}
    else if s.ax = 60 ∧ rest = [] then some (s.output, s.fd % 256)
    else none
  | _, _ => none

theorem writes_word (w : Word) :
    finish w suffix {} = some (le64 w.toNat, 0) := by rfl

-- Accept only canonical images. The end block has a fixed length, so the
-- loader can recover the arithmetic program without an external length.
def run (image : List Nat) (a c : Word) (tail : List Word) : Option (List Nat × Nat) :=
  let n := image.length - 120 - suffix.length
  let body := (image.drop 120).take n
  if n ≤ 217 ∧ image = link body then
    match exec body ⟨a,c,tail⟩ with
    | some ⟨_,_,w :: _⟩ => finish w suffix {}
    | _ => none
  else none

theorem size_bound (e : Postfix.Expr) :
    (encode e).length ≤ 7 * (Postfix.code e).length := by
  induction e <;> simp [encode, Postfix.code] <;> omega

theorem compiled (e : Postfix.Expr) (h : (Postfix.code e).length ≤ 31)
    (a c : Word) (tail : List Word) :
    run (link (encode e)) a c tail =
      some (le64 (BitVec.ofInt 64 (Postfix.value e)).toNat, 0) := by
  have hn : (link (encode e)).length - 120 - suffix.length = (encode e).length := by
    simp only [link, List.length_append, header_length]
    omega
  have hb : ((link (encode e)).drop 120).take (encode e).length = encode e := by
    unfold link
    rw [List.drop_left' (header_length _), List.take_left]
  have hsize : (encode e).length ≤ 217 := by have := size_bound e; omega
  simp only [run, hn, hb, hsize, and_self, ite_true, encode_correct, writes_word]

-- A receiver reconstructs a little-endian word. The machine writes exactly
-- eight bytes, so high bits cannot be silently discarded by the receiver.
def readLE : List Nat → Nat
  | [] => 0
  | x :: xs => x + 256 * readLE xs

theorem read_word (w : Word) : readLE (le64 w.toNat) = w.toNat := by
  have bound : w.toNat < 18446744073709551616 := w.isLt
  simp only [le64, readLE]
  omega

def receive (outcome : List Nat × Nat) : Option Int :=
  if outcome.2 = 0 ∧ outcome.1.length = 8 then
    some (BitVec.ofNat 64 (readLE outcome.1)).toInt
  else none

theorem signed_result (e : Postfix.Expr) (h : (Postfix.code e).length ≤ 31)
    (a c : Word) (tail : List Word) :
    (run (link (encode e)) a c tail).bind receive = some (Postfix.value e) := by
  have hl := Postfix.leaves_bound e
  have hm := Postfix.i64_magnitude e (by omega)
  rw [compiled e h]
  let w := BitVec.ofInt 64 (Postfix.value e)
  change some (BitVec.ofNat 64 (readLE (le64 w.toNat))).toInt = _
  rw [read_word, BitVec.ofNat_toNat, BitVec.setWidth_eq]
  unfold w
  have low : -9223372036854775808 ≤ Postfix.value e := by omega
  have high : Postfix.value e < 9223372036854775808 := by omega
  exact congrArg some (BitVec.toInt_ofInt_eq_self (by decide : 0 < 64) low high)

example : receive ([235,255,255,255,255,255,255,255], 0) = some (-21) := by decide
example : receive ([235], 0) = none := by decide
example : receive (le64 0, 1) = none := by decide

#print axioms read_word
#print axioms signed_result
#print axioms writes_word
#print axioms compiled
end PostfixLinux
