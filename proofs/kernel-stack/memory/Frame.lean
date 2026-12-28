/-
  Standalone memory lemmas for the planned Wasm Copy profile (#3067).
  No decoder or receipt imports these definitions. Rejecting a slot here is
  a failed proof obligation, not necessarily a Core Wasm trap.
-/
namespace FrameMemory

/-- Only addresses below the current byte length are observable. The total
    function gives us arbitrary initial contents, including stale frame bytes. -/
abbrev Bytes := Nat → Fin 256

structure Frame where
  first : Nat
  stop : Nat

structure Slot where
  frame : Frame
  base : BitVec 32
  offset : BitVec 32

/-- Memory32 adds the unsigned immediate to the address without wrapping.
    Any preceding i32 arithmetic has already produced the value of base. -/
def Slot.addr (s : Slot) : Nat := s.base.toNat + s.offset.toNat

/-- A proof side condition for a complete i64 access in a designated frame.
    Alignment does not determine whether the reference is in bounds. -/
abbrev Fits (pages : Nat) (s : Slot) : Prop :=
  pages ≤ 65536 ∧ s.frame.first ≤ s.addr ∧ s.addr + 8 ≤ s.frame.stop ∧
  s.frame.stop ≤ pages * 65536

theorem byte_bounds {pages : Nat} {s : Slot} (ok : Fits pages s)
    {i : Nat} (small : i < 8) :
    s.frame.first ≤ s.addr + i ∧ s.addr + i < s.frame.stop ∧
    s.addr + i < pages * 65536 ∧ s.addr + i < 4294967296 := by
  obtain ⟨_, _, _, _⟩ := ok
  omega

private def put (m : Bytes) (p x : Nat) : Bytes :=
  fun i => if i = p then ⟨x % 256, Nat.mod_lt _ (by decide)⟩ else m i

/-- Store the least significant byte first, moving to the next address. -/
private def writeLE : Nat → Bytes → Nat → Nat → Bytes
  | 0, m, _, _ => m
  | n + 1, m, p, x => writeLE n (put m p x) (p + 1) (x / 256)

private def readLE : Nat → Bytes → Nat → Nat
  | 0, _, _ => 0
  | n + 1, m, p => (m p).val + 256 * readLE n m (p + 1)

private theorem untouched (n : Nat) (m : Bytes) (p x i : Nat)
    (away : i < p ∨ p + n ≤ i) : writeLE n m p x i = m i := by
  induction n generalizing m p x with
  | zero => rfl
  | succ n ih =>
    rw [writeLE, ih _ _ _ (by omega)]
    simp [put, show i ≠ p by omega]

private theorem round_trip (n : Nat) (m : Bytes) (p x : Nat) (small : x < 256 ^ n) :
    readLE n (writeLE n m p x) p = x := by
  induction n generalizing m p x with
  | zero =>
    simp only [Nat.pow_zero] at small
    simp only [readLE]
    omega
  | succ n ih =>
    have high : x / 256 < 256 ^ n := by
      rw [Nat.div_lt_iff_lt_mul (by decide : 0 < 256)]
      rwa [Nat.pow_succ] at small
    rw [writeLE, readLE, untouched n _ (p + 1) _ p (by omega), ih _ _ _ high]
    simp only [put, ↓reduceIte]
    exact Nat.mod_add_div x 256

private theorem read_away (k n : Nat) (m : Bytes) (p x q : Nat)
    (apart : q + k ≤ p ∨ p + n ≤ q) :
    readLE k (writeLE n m p x) q = readLE k m q := by
  induction k generalizing q with
  | zero => rfl
  | succ k ih =>
    rw [readLE, readLE, untouched n m p x q (by omega), ih (q + 1) (by omega)]

def load (pages : Nat) (s : Slot) (m : Bytes) : Option (BitVec 64) :=
  if Fits pages s then some (BitVec.ofNat 64 (readLE 8 m s.addr)) else none

/-- Check the whole interval before changing even its first byte. -/
def store (pages : Nat) (s : Slot) (v : BitVec 64) (m : Bytes) : Bool × Bytes :=
  if Fits pages s then (true, writeLE 8 m s.addr v.toNat) else (false, m)

variable {pages : Nat} {a b : Slot}

theorem refused (bad : ¬Fits pages a) (v : BitVec 64) (m : Bytes) :
    store pages a v m = (false, m) ∧ load pages a m = none := by
  simp [store, load, bad]

theorem load_store (ok : Fits pages a) (v : BitVec 64) (m : Bytes) :
    (store pages a v m).1 = true ∧ load pages a (store pages a v m).2 = some v := by
  have small : v.toNat < 256 ^ 8 := v.isLt
  constructor
  · rw [store, ite_eq_left ok]
  simp only [store, load, ite_eq_left ok]
  change some (BitVec.ofNat 64 (readLE 8 (writeLE 8 m a.addr v.toNat) a.addr)) = some v
  rw [round_trip 8 m a.addr v.toNat small, BitVec.ofNat_toNat, BitVec.setWidth_eq]

theorem byte_isolation (ok : Fits pages a) (v : BitVec 64) (m : Bytes) (i : Nat)
    (away : i < a.frame.first ∨ a.frame.stop ≤ i) : (store pages a v m).2 i = m i := by
  rw [store, ite_eq_left ok]
  obtain ⟨_, _, _, _⟩ := ok
  exact untouched 8 m a.addr v.toNat i (by omega)

abbrev Apart (a b : Slot) : Prop := a.addr + 8 ≤ b.addr ∨ b.addr + 8 ≤ a.addr

theorem load_other (ok : Fits pages a) (apart : Apart a b) (v : BitVec 64) (m : Bytes) :
    load pages b (store pages a v m).2 = load pages b m := by
  simp only [load, store, ite_eq_left ok, read_away 8 8 m a.addr v.toNat b.addr apart.symm]

theorem two_fields (ha : Fits pages a) (hb : Fits pages b) (apart : Apart a b)
    (x y : BitVec 64) (m : Bytes) :
    let m' := (store pages b y (store pages a x m).2).2
    load pages a m' = some x ∧ load pages b m' = some y := by
  dsimp only
  rw [load_other hb (b := a) apart.symm]
  exact ⟨(load_store ha x m).2, (load_store hb y _).2⟩

#print axioms byte_bounds
#print axioms refused
#print axioms load_store
#print axioms byte_isolation
#print axioms load_other
#print axioms two_fields

private def left : Slot := ⟨⟨64, 80⟩, 64, 0⟩
private def right : Slot := ⟨⟨64, 80⟩, 64, 8⟩
private def zero : Bytes := fun _ => 0

example (x y : BitVec 64) (m : Bytes) :
    let m' := (store 1 right y (store 1 left x m).2).2
    load 1 left m' = some x ∧ load 1 right m' = some y :=
  two_fields (pages := 1) (a := left) (b := right) (by decide) (by decide) (by decide) x y m

-- Pin the byte order independently of the read/write round trip.
example : ((store 1 left 0x0102030405060708 zero).2 64).val = 8 := by decide
example : ((store 1 left 0x0102030405060708 zero).2 71).val = 1 := by decide

-- Shifting the second field left by a byte stays in bounds but corrupts the first.
private def overlap : Slot := ⟨⟨64, 80⟩, 64, 7⟩
example : Fits 1 overlap ∧ ¬Apart left overlap := by decide
example : load 1 left (store 1 overlap 1 zero).2 = some 0x0100000000000000 := by decide

-- Cross the frame by one byte, cross the page by one byte, and try to wrap to 0.
example : ¬Fits 1 ⟨⟨64, 80⟩, 64, 9⟩ := by decide
example : ¬Fits 1 ⟨⟨0, 65536⟩, 65529, 0⟩ := by decide
example : ¬Fits 65536 ⟨⟨0, 4294967296⟩, 0xffffffff, 1⟩ := by decide
example : Fits 65536 ⟨⟨0, 4294967296⟩, 0xfffffff8, 0⟩ := by decide

end FrameMemory
