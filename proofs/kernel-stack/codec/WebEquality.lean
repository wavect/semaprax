/- Standalone comparison model of src/wasm/aggregate/text_memory.txt
   (same_bytes, resolved starts_with) and string_runtime.rs (Eq/Ne).
   Assume the carrier lengths have been unwrapped as unsigned i32 values
   and address has resolved both live immutable spans. Loads are little
   endian and need no alignment. Address resolution, allocation, fallback
   to JavaScript and machine execution are outside this theorem. -/
namespace WebEquality

abbrev Memory := Nat → Fin 256

def slice (m : Memory) (a : Nat) : Nat → List (Fin 256)
  | 0 => []
  | n + 1 => m a :: slice m (a + 1) n

def little (m : Memory) (a : Nat) : Nat → Nat
  | 0 => 0
  | n + 1 => (m a).val + 256 * little m (a + 1) n

private theorem little_bound (m : Memory) (a n : Nat) : little m a n < 256 ^ n := by
  induction n generalizing a with
  | zero => simp [little]
  | succ n ih =>
    rw [little, Nat.pow_succ]
    have := ih (a + 1)
    have := (m a).isLt
    omega

private theorem little_eq (m : Memory) (a b n : Nat) :
    little m a n = little m b n ↔ slice m a n = slice m b n := by
  induction n generalizing a b with
  | zero => simp [little, slice]
  | succ n ih =>
    rw [little, little, slice, slice, List.cons.injEq, ← ih]
    have := (m a).isLt
    have := (m b).isLt
    omega

def load64 (m : Memory) (a : Nat) : BitVec 64 := BitVec.ofNat 64 (little m a 8)

theorem load64_eq (m : Memory) (a b : Nat) :
    load64 m a = load64 m b ↔ slice m a 8 = slice m b 8 := by
  rw [← little_eq]
  constructor
  · intro h
    have exactLoad (p : Nat) : (load64 m p).toNat = little m p 8 :=
      Nat.mod_eq_of_lt (little_bound m p 8)
    simpa only [exactLoad] using congrArg BitVec.toNat h
  · intro h
    unfold load64
    rw [h]

private theorem split_slice (m : Memory) (a b k n : Nat) :
    slice m a (k + n) = slice m b (k + n) ↔
      slice m a k = slice m b k ∧ slice m (a + k) n = slice m (b + k) n := by
  induction k generalizing a b with
  | zero => simp [slice]
  | succ k ih =>
    rw [Nat.succ_add, slice, slice, List.cons.injEq, ih, slice m a (k + 1),
      slice m b (k + 1), List.cons.injEq]
    rw [show a + 1 + k = a + (k + 1) by omega, show b + 1 + k = b + (k + 1) by omega]
    exact and_assoc.symm

def byteLoop (m : Memory) (a b : Nat) : Nat → Bool
  | 0 => true
  | n + 1 => if m a = m b then byteLoop m (a + 1) (b + 1) n else false

private theorem byte_correct (m : Memory) (a b n : Nat) :
    byteLoop m a b n = true ↔ slice m a n = slice m b n := by
  induction n generalizing a b with
  | zero => simp [byteLoop, slice]
  | succ n ih =>
    by_cases h : m a = m b <;> simp [byteLoop, slice, h, ih]

def chunkLoop (m : Memory) (a b n : Nat) : Bool :=
  if n < 8 then byteLoop m a b n
  else if load64 m a = load64 m b then chunkLoop m (a + 8) (b + 8) (n - 8)
  else false
termination_by n
decreasing_by omega

private theorem chunk_correct (m : Memory) (a b n : Nat) :
    chunkLoop m a b n = true ↔ slice m a n = slice m b n := by
  induction n using Nat.strongRecOn generalizing a b with
  | ind n ih =>
    rw [chunkLoop]
    by_cases short : n < 8
    · rw [if_pos short, byte_correct]
    rw [if_neg short]
    have parts := split_slice m a b 8 (n - 8)
    rw [show 8 + (n - 8) = n by omega] at parts
    rw [parts, ← load64_eq]
    by_cases h : load64 m a = load64 m b
    · rw [if_pos h, ih (n - 8) (by omega), and_iff_right h]
    · simp [h]

def sameBytes (m : Memory) (a b n : Nat) : Bool :=
  if a = b then true else chunkLoop m a b n

theorem same_correct (m : Memory) (a b n : Nat) :
    sameBytes m a b n = true ↔ slice m a n = slice m b n := by
  by_cases h : a = b <;> simp [sameBytes, h, chunk_correct]

/-- Every load lies inside the original span. At an exclusive end of 2^32
    the final increment may wrap, but no subsequent load uses that address. -/
def Live (limit a n : Nat) : Prop :=
  0 < a ∧ a + n ≤ limit ∧ limit ≤ 4294967296

theorem load_bounds {limit a n used width : Nat} (live : Live limit a n)
    (step : width = 8 ∨ width = 1) (room : used + width ≤ n) :
    a + used < 4294967296 ∧ a + used + width ≤ limit ∧
    (used + width < n → a + used + width < 4294967296) := by
  unfold Live at live
  omega

def startsWith (m : Memory) (a n b k : Nat) : Bool :=
  if k > n then false else sameBytes m a b k

theorem prefix_correct (m : Memory) (a n b k : Nat) :
    startsWith m a n b k = true ↔ k ≤ n ∧ slice m a k = slice m b k := by
  by_cases long : k > n
  · simp [startsWith, long, Nat.not_le.mpr long]
  · simp [startsWith, long, Nat.le_of_not_gt long, same_correct]

def compareText (m : Memory) (a n b k : Nat) (neq : Bool) : Bool :=
  let equal := if n ≠ k then false else startsWith m a n b k
  if neq then !equal else equal

private theorem slice_length (m : Memory) (a n : Nat) : (slice m a n).length = n := by
  induction n generalizing a with
  | zero => rfl
  | succ n ih => simp [slice, ih]

/-- Resolution of the two carriers may give overlapping or identical ranges.
    A prefix alone is insufficient when the caller's lengths differ. -/
theorem comparison_correct (m : Memory) (a n b k : Nat) (neq : Bool) :
    compareText m a n b k neq = true ↔
      if neq then slice m a n ≠ slice m b k else slice m a n = slice m b k := by
  have eq : (if n ≠ k then false else startsWith m a n b k) = true ↔
      slice m a n = slice m b k := by
    by_cases h : n = k
    · subst k
      simp [prefix_correct]
    have unequal : slice m a n ≠ slice m b k := by
      intro same
      exact h (by simpa only [slice_length] using congrArg List.length same)
    simp [h, unequal]
  cases neq
  · exact eq
  · change (!(if n ≠ k then false else startsWith m a n b k)) = true ↔
      ¬ (slice m a n = slice m b k)
    rw [← eq]
    cases (if n ≠ k then false else startsWith m a n b k) <;> decide

#print axioms load64_eq
#print axioms load_bounds
#print axioms same_correct
#print axioms prefix_correct
#print axioms comparison_correct
end WebEquality
