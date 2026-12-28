import Frame

/-
  Standalone model of private borrowed UTF-8 literals (#3067).
  Assume the pool interval and its initialized bytes have been authenticated.
  These lemmas do not decode a data segment, establish UTF-8 boundaries for
  slices, or verify emitted Wasm. There is no host-token interpretation.
-/
namespace FrameMemory.TextPool

abbrev Carrier := BitVec 64
abbrev Octets := List (Fin 256)

/-- The absolute address occupies the high word. The low word counts bytes. -/
def pack (address size : BitVec 32) : Carrier :=
  BitVec.ofNat 64 (address.toNat * 4294967296 + size.toNat)

def offset (w : Carrier) : Nat := w.toNat / 4294967296
def count (w : Carrier) : Nat := w.toNat % 4294967296

theorem unpack_pack (address size : BitVec 32) :
    offset (pack address size) = address.toNat ∧ count (pack address size) = size.toNat := by
  have ha : address.toNat < 4294967296 := address.isLt
  have hs : size.toNat < 4294967296 := size.isLt
  have h : address.toNat * 4294967296 + size.toNat < 2 ^ 64 := by
    change address.toNat * 4294967296 + size.toNat < 18446744073709551616
    omega
  unfold offset count pack
  simp only [BitVec.toNat_ofNat, Nat.mod_eq_of_lt h]
  omega

structure Pool where
  base : Nat
  size : Nat

/-- Check the complete unsigned interval without wrapping. An empty view
    still needs an address between the start and the end of the pool. -/
abbrev Valid (pages : Nat) (pool : Pool) (w : Carrier) : Prop :=
  pages ≤ 65536 ∧ pool.size ≤ 65536 ∧ pool.base + pool.size ≤ pages * 65536 ∧
  pool.base ≤ offset w ∧ offset w + count w ≤ pool.base + pool.size

variable {pages : Nat} {pool : Pool} {w x y : Carrier}

theorem byte_bounds (ok : Valid pages pool w) {i : Nat} (hi : i < count w) :
    pool.base ≤ offset w + i ∧ offset w + i < pool.base + pool.size ∧
    offset w + i < pages * 65536 ∧ offset w + i < 4294967296 := by
  obtain ⟨_, _, _, _, _⟩ := ok
  omega

private def copyBytes (m : Bytes) : Nat → Nat → Octets
  | _, 0 => []
  | p, n + 1 => m p :: copyBytes m (p + 1) n

private theorem copied_length (m : Bytes) (p n : Nat) :
    (copyBytes m p n).length = n := by
  induction n generalizing p with
  | zero => rfl
  | succ n ih => simp only [copyBytes, List.length_cons, ih]

private theorem copied_eq (m m' : Bytes) (p q n : Nat)
    (same : ∀ i, i < n → m (p + i) = m' (q + i)) :
    copyBytes m p n = copyBytes m' q n := by
  induction n generalizing p q with
  | zero => rfl
  | succ n ih =>
    rw [copyBytes, copyBytes, show m p = m' q from same 0 (by omega)]
    have tail : ∀ i, i < n → m (p + 1 + i) = m' (q + 1 + i) := by
      intro i hi
      rw [show p + 1 + i = p + (i + 1) by omega, show q + 1 + i = q + (i + 1) by omega]
      exact same (i + 1) (by omega)
    rw [ih _ _ tail]

def read (pages : Nat) (pool : Pool) (m : Bytes) (w : Carrier) : Option Octets :=
  if Valid pages pool w then some (copyBytes m (offset w) (count w)) else none

theorem read_iff (m : Bytes) (bs : Octets) :
    read pages pool m w = some bs ↔
      Valid pages pool w ∧ copyBytes m (offset w) (count w) = bs := by
  by_cases ok : Valid pages pool w <;> simp [read, ok]

theorem read_length {m : Bytes} {bs : Octets} (seen : read pages pool m w = some bs) :
    bs.length = count w := by
  rw [← ((read_iff m bs).mp seen).2]
  exact copied_length _ _ _

/-- A prefix comparison and equal byte counts, after validating both views. -/
def equal (pages : Nat) (pool : Pool) (m : Bytes) (x y : Carrier) : Option Bool :=
  match read pages pool m x, read pages pool m y with
  | some a, some b => some (decide (a.take b.length = b ∧ a.length = b.length))
  | _, _ => none

theorem refused (m : Bytes) (bad : ¬Valid pages pool w) (other : Carrier) :
    read pages pool m w = none ∧ equal pages pool m w other = none ∧
    equal pages pool m other w = none := by
  have no : read pages pool m w = none := by simp [read, bad]
  cases h : read pages pool m other <;> simp [equal, no, h]

theorem equal_reads {m : Bytes} {a b : Octets}
    (hx : read pages pool m x = some a) (hy : read pages pool m y = some b) :
    equal pages pool m x y = some (decide (a = b)) := by
  rw [equal, hx, hy]
  by_cases h : a.length = b.length
  · simp [← h, List.take_length]
  · have ne : a ≠ b := fun e => h (congrArg List.length e)
    simp [h, ne]

theorem equal_at_different_addresses (m : Bytes) (hx : Valid pages pool x)
    (hy : Valid pages pool y) (size : count x = count y)
    (same : ∀ i, i < count x → m (offset x + i) = m (offset y + i)) :
    equal pages pool m x y = some true := by
  have eq := copied_eq m m (offset x) (offset y) (count x) same
  have left : read pages pool m x = some (copyBytes m (offset x) (count x)) := by
    simp [read, hx]
  have right : read pages pool m y = some (copyBytes m (offset x) (count x)) := by
    rw [eq, size]
    simp [read, hy]
  rw [equal_reads left right]
  simp

/-- A successful frame store cannot affect a pool entirely on either side. -/
theorem read_after_store {s : Slot} (ok : Fits pages s)
    (apart : pool.base + pool.size ≤ s.frame.first ∨ s.frame.stop ≤ pool.base)
    (v : BitVec 64) (m : Bytes) (view : Carrier) :
    read pages pool (store pages s v m).2 view = read pages pool m view := by
  by_cases valid : Valid pages pool view
  · simp only [read, ite_eq_left valid]
    apply congrArg some
    apply copied_eq
    intro i hi
    obtain ⟨lo, hiPool, _, _⟩ := byte_bounds valid hi
    exact byte_isolation ok v m _ (by omega)
  · simp [read, valid]

#print axioms unpack_pack
#print axioms byte_bounds
#print axioms read_iff
#print axioms read_length
#print axioms refused
#print axioms equal_reads
#print axioms equal_at_different_addresses
#print axioms read_after_store

-- Default literal base. Two copies of A, NUL, é (four UTF-8 bytes apiece).
private def sample : Pool := ⟨196608, 8⟩
private def page : Bytes := fun i =>
  match i % 4 with
  | 0 => 65
  | 1 => 0
  | 2 => 195
  | _ => 169

example : pack 196608 4 = 0x0003000000000004 := by decide
example : read 4 sample page (pack 196608 0) = some [] := by decide
example : read 4 sample page (pack 196616 0) = some [] := by decide
example : read 4 sample page (pack 196608 4) = some [65, 0, 195, 169] := by decide
example : equal 4 sample page (pack 196608 4) (pack 196612 4) = some true := by decide
example : equal 4 sample page (pack 196608 4) (pack 196608 1) = some false := by decide
example : equal 4 sample page (pack 196608 1) (pack 196609 1) = some false := by decide

-- A bad view fails even with unequal lengths, in either operand position.
example : equal 4 sample page (pack 196607 0) (pack 196608 4) = none := by decide
example : equal 4 sample page (pack 196608 0) (pack 196612 5) = none := by decide
example : read 4 sample page (pack 196617 0) = none := by decide
example : read 4 sample page (pack 196608 0xffffffff) = none := by decide
example : read 3 sample page (pack 196608 1) = none := by decide
example : read 4 ⟨196607, 65537⟩ page (pack 196608 1) = none := by decide
example : read 65536 ⟨4294967295, 1⟩ page (pack 0xffffffff 2) = none := by decide

end FrameMemory.TextPool
