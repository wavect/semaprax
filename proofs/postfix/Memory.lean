import Linux

namespace PostfixMemory
open PostfixX86 PostfixLinux

-- Memory is byte-addressed. Only the addressed eight bytes are overwritten.
abbrev Memory := Nat → Nat

def store (m : Memory) (p : Nat) (w : Word) : Memory := fun a =>
  if p ≤ a ∧ a < p + 8 then (le64 w.toNat).getD (a - p) 0 else m a

def bytes (m : Memory) (p : Nat) : List Nat :=
  [m p, m (p+1), m (p+2), m (p+3), m (p+4), m (p+5), m (p+6), m (p+7)]

def load (m : Memory) (p : Nat) : Nat := readLE (bytes m p)

theorem store_outside (m : Memory) (p a : Nat) (w : Word)
    (h : a < p ∨ p + 8 ≤ a) : store m p w a = m a := by
  simp only [store]
  split <;> omega

theorem bytes_store (m : Memory) (p : Nat) (w : Word) :
    bytes (store m p w) p = le64 w.toNat := by
  simp [bytes, store, le64]

theorem load_store (m : Memory) (p : Nat) (w : Word) :
    load (store m p w) p = w.toNat := by
  rw [load, bytes_store, read_word]

theorem bytes_above (m : Memory) (p q : Nat) (w : Word)
    (h : p + 8 ≤ q) : bytes (store m p w) q = bytes m q := by
  unfold bytes
  rw [store_outside m p q w (by omega),
      store_outside m p (q + 1) w (by omega),
      store_outside m p (q + 2) w (by omega),
      store_outside m p (q + 3) w (by omega),
      store_outside m p (q + 4) w (by omega),
      store_outside m p (q + 5) w (by omega),
      store_outside m p (q + 6) w (by omega),
      store_outside m p (q + 7) w (by omega)]

-- A list's head occupies the lowest live slot. The list is top-first.
def represents (m : Memory) (p : Nat) : List Word → Prop
  | [] => True
  | w :: rest => bytes m p = le64 w.toNat ∧ represents m (p + 8) rest

theorem preserve_above (m : Memory) (p q : Nat) (w : Word) (xs : List Word)
    (h : p + 8 ≤ q) (rep : represents m q xs) :
    represents (store m p w) q xs := by
  induction xs generalizing q with
  | nil => trivial
  | cons x xs ih =>
    simp only [represents] at rep ⊢
    constructor
    · rw [bytes_above m p q w h]
      exact rep.1
    · exact ih (q + 8) (by omega) rep.2

-- Natural-number addresses avoid wrap only while the region stays in 64 bits.
def region (p : Nat) (xs : List Word) : Prop :=
  p + 8 * xs.length ≤ 18446744073709551616

theorem push_refines (m : Memory) (p : Nat) (w : Word) (xs : List Word)
    (space : 8 ≤ p) (bounds : region p xs) (rep : represents m p xs) :
    represents (store m (p - 8) w) (p - 8) (w :: xs) ∧
    region (p - 8) (w :: xs) ∧
    (∀ a, a < p - 8 ∨ p ≤ a → store m (p - 8) w a = m a) := by
  have offset : p - 8 + 8 = p := by omega
  constructor
  · simp only [represents, bytes_store, true_and, offset]
    apply preserve_above m (p - 8) p w xs
    · omega
    · exact rep
  constructor
  · unfold region at *
    simp only [List.length_cons]
    omega
  · intro a h
    apply store_outside
    omega

theorem pop_refines (m : Memory) (p : Nat) (w : Word) (xs : List Word)
    (bounds : region p (w :: xs)) (rep : represents m p (w :: xs)) :
    load m p = w.toNat ∧ represents m (p + 8) xs ∧ region (p + 8) xs := by
  simp only [represents] at rep
  refine ⟨by rw [load, rep.1, read_word], rep.2, ?_⟩
  unfold region at *
  simp only [List.length_cons] at bounds
  omega

-- The x86 instruction semantics yields this word; its concrete pushed slot
-- decodes to the same value and leaves all earlier live slots intact.
theorem compiled_result_slot (e : Postfix.Expr) (m : Memory) (p : Nat)
    (tail : List Word) (a c : Word) (space : 8 ≤ p)
    (bounds : region p tail) (rep : represents m p tail) :
    exec (encode e) ⟨a,c,tail⟩ = some
      ⟨finalRax e a c, finalRcx e a c, BitVec.ofInt 64 (Postfix.value e) :: tail⟩ ∧
    represents (store m (p - 8) (BitVec.ofInt 64 (Postfix.value e))) (p - 8)
      (BitVec.ofInt 64 (Postfix.value e) :: tail) ∧
    load (store m (p - 8) (BitVec.ofInt 64 (Postfix.value e))) (p - 8) =
      (BitVec.ofInt 64 (Postfix.value e)).toNat := by
  refine ⟨encode_correct e tail a c, ?_, load_store _ _ _⟩
  exact (push_refines m p _ tail space bounds rep).1

example : load (store (fun _ => 0) 16 (BitVec.ofNat 64 42)) 16 = 42 := by decide
example : store (fun _ => 3) 16 (BitVec.ofNat 64 42) 24 = 3 := by decide

#print axioms store_outside
#print axioms load_store
#print axioms push_refines
#print axioms pop_refines
#print axioms compiled_result_slot
end PostfixMemory
