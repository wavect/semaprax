import Frame

/-!
  Standalone closed List<i64> model for #3067. Assume exclusive access,
  evaluated head then tail, and a fresh invocation whose selected stack
  top is the aligned heap start. The live set is the contiguous prefix
  published since reset. Only pointers related by ListAt may be supplied
  as tails. The counter alone cannot authenticate an arbitrary heap.

  Fixed available capacity, up to 65536 pages. A capacity miss models
  the branch where no growth is available. The final 16 bytes of memory32
  are reserved independently. The two adjacent i32 stores are modeled by
  one private little-endian word before publication. No claim about the
  emitted instructions, engine, growth, cleanup, wrapper or receipt.
-/
namespace FrameMemory.ListCell

abbrev Word := BitVec 64

structure Heap where
  bytes : Bytes
  pages : Nat
  start : Nat
  next : Nat

def reset (m : Bytes) (pages top : Nat) : Heap := ⟨m, pages, top, top⟩

abbrev Valid (h : Heap) : Prop :=
  0 < h.pages ∧ h.pages ≤ 65536 ∧ 0 < h.start ∧ h.start % 16 = 0 ∧
  h.start ≤ h.next ∧ h.next % 16 = 0 ∧ h.next ≤ h.pages * 65536 ∧
  h.next ≤ 4294967280

/-- At the memory32 maximum, the last aligned cell cannot be published.
    Its successor address would wrap the cursor to zero. -/
def capacity (h : Heap) : Nat := min (h.pages * 65536) 4294967280

/-- The previous domain retains its exact physical capacity. -/
theorem smaller_heap (h : Heap) (small : h.pages < 65536) :
    capacity h = h.pages * 65536 ∧
    (Valid h ↔ 0 < h.pages ∧ 0 < h.start ∧ h.start % 16 = 0 ∧
      h.start ≤ h.next ∧ h.next % 16 = 0 ∧ h.next ≤ h.pages * 65536) := by
  unfold capacity Valid
  omega

abbrev Live (h : Heap) (p : Nat) : Prop :=
  0 < p ∧ h.start ≤ p ∧ p % 16 = 0 ∧ p + 16 ≤ h.next

abbrev Room (h : Heap) : Prop :=
  h.next < 4294967280 ∧ h.next + 16 ≤ h.pages * 65536

def headSlot (p : Nat) : Slot := ⟨⟨p, p + 16⟩, BitVec.ofNat 32 p, 0⟩
def metaSlot (p : Nat) : Slot := ⟨⟨p, p + 16⟩, BitVec.ofNat 32 p, 8⟩

-- Length at +8, tail at +12. Use arithmetic on the unsigned bits.
def pack (n q : Nat) : Word := BitVec.ofNat 64 (n + 4294967296 * q)
def sizeOfCell (w : Word) : Nat := w.toNat % 4294967296
def tailOfCell (w : Word) : Nat := w.toNat / 4294967296

theorem unpack {n q : Nat} (small : n ≤ 8192) (ptr : q < 4294967296) :
    sizeOfCell (pack n q) = n ∧ tailOfCell (pack n q) = q := by
  have fit : n + 4294967296 * q < 18446744073709551616 := by omega
  have bits : (pack n q).toNat = n + 4294967296 * q := Nat.mod_eq_of_lt fit
  unfold sizeOfCell tailOfCell
  rw [bits]
  omega

variable {h : Heap} {p q : Nat}

private theorem addresses (bound : p < 4294967296) :
    (headSlot p).addr = p ∧ (metaSlot p).addr = p + 8 := by
  have low : (BitVec.ofNat 32 p).toNat = p := Nat.mod_eq_of_lt bound
  change (BitVec.ofNat 32 p).toNat + 0 = p ∧ (BitVec.ofNat 32 p).toNat + 8 = p + 8
  exact ⟨low, congrArg (· + 8) low⟩

private theorem layout (ok : Valid h) (room : Room h) :
    Fits h.pages (headSlot h.next) ∧ Fits h.pages (metaSlot h.next) ∧
    Apart (headSlot h.next) (metaSlot h.next) := by
  unfold Valid at ok
  unfold Room at room
  obtain ⟨a, b⟩ := addresses (p := h.next) (by omega)
  simp only [Fits, Apart, a, b]
  simp only [headSlot, metaSlot]
  omega

/-- Only completed stores become visible when the bump cursor advances. -/
private def publish (h : Heap) (x : Word) (n q : Nat) : Heap :=
  let m := (store h.pages (headSlot h.next) x h.bytes).2
  let m' := (store h.pages (metaSlot h.next) (pack n q) m).2
  { h with bytes := m', next := h.next + 16 }

def readCell (h : Heap) (p : Nat) : Option (Word × Nat × Nat) := do
  let x ← load h.pages (headSlot p) h.bytes
  let w ← load h.pages (metaSlot p) h.bytes
  return (x, sizeOfCell w, tailOfCell w)

/-- The structural relation records a strict descent even for the link
    to Nil. Membership is required independently of the bytes. -/
def ListAt (h : Heap) : Nat → List Word → Prop
  | p, [] => p = 0
  | p, x :: xs => Live h p ∧ xs.length + 1 ≤ 8192 ∧
      ∃ q, q < p ∧ readCell h p = some (x, xs.length + 1, q) ∧ ListAt h q xs

theorem retired (m : Bytes) (pages top p : Nat) : ¬ Live (reset m pages top) p := by
  simp only [Live, reset]
  omega

-- For Nil the emitter discards an i32 load at +8. Even the wider
-- metadata read is in bounds. No assumption on the discarded bytes.
theorem nil_safe (ok : Valid h) : ∃ w, load h.pages (metaSlot 0) h.bytes = some w := by
  have fits : Fits h.pages (metaSlot 0) := by
    unfold Valid at ok
    change h.pages ≤ 65536 ∧ 0 ≤ 8 ∧ 8 + 8 ≤ 16 ∧ 16 ≤ h.pages * 65536
    omega
  rw [load, ite_eq_left fits]
  exact ⟨_, rfl⟩

private theorem published (ok : Valid h) (room : Room h) (x : Word)
    {n : Nat} (small : n ≤ 8192) (ptr : q < 4294967296) :
    readCell (publish h x n q) h.next = some (x, n, q) := by
  obtain ⟨a, b, ab⟩ := layout ok room
  obtain ⟨head, packedRead⟩ := two_fields a b ab x (pack n q) h.bytes
  obtain ⟨size, tail⟩ := unpack small ptr
  simp [readCell, publish, head, packedRead, size, tail]

private theorem unchanged (ok : Valid h) (room : Room h) (old : Live h p)
    (x : Word) (n q : Nat) :
    readCell (publish h x n q) p = readCell h p := by
  obtain ⟨a, b, _⟩ := layout ok room
  unfold Live at old
  unfold Room at room
  obtain ⟨c, d⟩ := addresses (p := h.next) (by omega)
  obtain ⟨e, f⟩ := addresses (p := p) (by omega)
  have ac : Apart (headSlot h.next) (headSlot p) := Or.inr (by omega)
  have ad : Apart (headSlot h.next) (metaSlot p) := Or.inr (by omega)
  have bc : Apart (metaSlot h.next) (headSlot p) := Or.inr (by omega)
  have bd : Apart (metaSlot h.next) (metaSlot p) := Or.inr (by omega)
  simp only [readCell, publish, load_other b bc, load_other b bd, load_other a ac, load_other a ad]

private theorem preserve (ok : Valid h) (room : Room h) (x : Word) (n q : Nat)
    {xs : List Word} (old : ListAt h p xs) : ListAt (publish h x n q) p xs := by
  induction xs generalizing p with
  | nil => exact old
  | cons y ys ih =>
    obtain ⟨live, small, t, earlier, read, tail⟩ := old
    refine ⟨?_, small, t, earlier, ?_, ih tail⟩
    · unfold Live at live
      simp only [Live, publish]
      omega
    · rw [unchanged ok room live, read]

inductive Outcome where
  | invalid
  | lengthLimit  -- internal status 19
  | exhausted    -- internal status 20
  | allocated (p : Nat)

-- Read only metadata to obtain a tail length. The successful read at
-- zero contributes no bits to the selected length.
def count (h : Heap) (q : Nat) : Option Nat := do
  let w ← load h.pages (metaSlot q) h.bytes
  return if q = 0 then 0 else sizeOfCell w

private def reserve (h : Heap) (x : Word) (q n : Nat) : Outcome × Heap :=
  if 8192 ≤ n then (.lengthLimit, h)
  else if Room h then (.allocated h.next, publish h x (n + 1) q)
  else (.exhausted, h)

def cons (h : Heap) (x : Word) (q : Nat) : Outcome × Heap :=
  if Valid h ∧ (q = 0 ∨ Live h q) then
    match count h q with
    | none => (.invalid, h)
    | some n => if q ≠ 0 ∧ n = 0 then (.invalid, h) else reserve h x q n
  else (.invalid, h)

theorem invalid (bad : ¬ Valid h ∨ (q ≠ 0 ∧ ¬ Live h q)) (x : Word) :
    cons h x q = (.invalid, h) := by
  have no : ¬ (Valid h ∧ (q = 0 ∨ Live h q)) := by
    intro yes
    rcases bad with bad | bad
    · exact bad yes.1
    · exact yes.2.elim bad.1 bad.2
  rw [cons, ite_eq_right no]

theorem zero_length (ok : Valid h) (live : Live h q) (x : Word)
    (zero : count h q = some 0) : cons h x q = (.invalid, h) := by
  have ne : q ≠ 0 := Nat.ne_of_gt live.1
  have allowed : Valid h ∧ (q = 0 ∨ Live h q) := ⟨ok, Or.inr live⟩
  rw [cons, ite_eq_left allowed, zero]
  simp [ne]

private theorem length_from_cell {x : Word} {n t : Nat}
    (read : readCell h q = some (x, n, t)) (ne : q ≠ 0) : count h q = some n := by
  unfold readCell at read
  cases a : load h.pages (headSlot q) h.bytes with
  | none => simp [a] at read
  | some y =>
    cases b : load h.pages (metaSlot q) h.bytes with
    | none => simp [a, b] at read
    | some w =>
      simp [a, b] at read
      simp [count, b, ne, read.2.1]

variable {xs : List Word}

private theorem request (ok : Valid h) (tail : ListAt h q xs) (x : Word) :
    cons h x q = reserve h x q xs.length := by
  cases xs with
  | nil =>
    change q = 0 at tail
    subst q
    obtain ⟨w, hw⟩ := nil_safe ok
    have allowed : Valid h ∧ ((0 : Nat) = 0 ∨ Live h 0) := ⟨ok, Or.inl rfl⟩
    rw [cons, ite_eq_left allowed]
    simp [count, hw]
  | cons y ys =>
    obtain ⟨live, _, _, _, read, _⟩ := tail
    have ne : q ≠ 0 := Nat.ne_of_gt live.1
    have allowed : Valid h ∧ (q = 0 ∨ Live h q) := ⟨ok, Or.inr live⟩
    rw [cons, ite_eq_left allowed, length_from_cell read ne]
    simp

/-- No capacity or allocation premise. Even at a full cursor this is
    length failure, with the original memory and cursor returned intact. -/
theorem limit_first (ok : Valid h) (tail : ListAt h q xs)
    (limit : 8192 ≤ xs.length) (x : Word) : cons h x q = (.lengthLimit, h) := by
  rw [request ok tail, reserve, ite_eq_left limit]

theorem exhaustion (ok : Valid h) (tail : ListAt h q xs)
    (small : xs.length < 8192) (full : ¬ Room h) (x : Word) :
    cons h x q = (.exhausted, h) := by
  rw [request ok tail, reserve, ite_eq_right (Nat.not_le_of_lt small), ite_eq_right full]

private theorem earlier (ok : Valid h) (tail : ListAt h q xs) : q < h.next := by
  unfold Valid at ok
  cases xs with
  | nil =>
    change q = 0 at tail
    omega
  | cons y ys =>
    obtain ⟨live, _⟩ := tail
    unfold Live at live
    omega

/-- The same step preserves every older root, even roots that share the
    selected tail. No linear ownership or uniqueness requirement on q. -/
theorem load_after_publish (ok : Valid h) (room : Room h) (tail : ListAt h q xs)
    (small : xs.length < 8192) (x : Word) :
    ∃ h', cons h x q = (.allocated h.next, h') ∧
      Valid h' ∧ h'.next = h.next + 16 ∧ h'.start = h.start ∧ h'.pages = h.pages ∧
      readCell h' h.next = some (x, xs.length + 1, q) ∧ ListAt h' h.next (x :: xs) ∧
      ∀ p ys, ListAt h p ys → ListAt h' p ys := by
  have before := earlier ok tail
  have bound : q < 4294967296 := by
    unfold Room at room
    omega
  have read := published ok room x (n := xs.length + 1) small bound
  rw [request ok tail, reserve, ite_eq_right (Nat.not_le_of_lt small), ite_eq_left room]
  refine ⟨_, rfl, ?_, rfl, rfl, rfl, read, ?_, fun _ _ old => preserve ok room _ _ _ old⟩
  · unfold Valid at ok
    unfold Room at room
    simp only [Valid, publish]
    omega
  · refine ⟨?_, small, q, before, read, preserve ok room _ _ _ tail⟩
    unfold Valid at ok
    simp only [Live, publish]
    omega

theorem shared_within_capacity (ok : Valid h) (room : Room h) (tail : ListAt h q xs)
    (small : xs.length < 8192) (both : h.next + 32 ≤ capacity h) (x y : Word) :
    ∃ a b, cons h x q = (.allocated h.next, a) ∧ cons a y q = (.allocated a.next, b) ∧
      a.next = h.next + 16 ∧ ListAt b h.next (x :: xs) ∧ ListAt b a.next (y :: xs) ∧
      ListAt b q xs := by
  obtain ⟨a, first, va, step, _, pages, _, left, keep⟩ :=
    load_after_publish ok room tail small x
  have more : Room a := by
    unfold capacity at both
    unfold Valid at ok
    unfold Room
    omega
  obtain ⟨b, second, _, _, _, _, _, right, keep'⟩ :=
    load_after_publish va more (keep q xs tail) small y
  exact ⟨a, b, first, second, step, keep' _ _ left, right, keep' _ _ (keep _ _ tail)⟩

-- Recover the two allocations with the original physical-space premise
-- on every smaller heap.
theorem shared_tail (ok : Valid h) (room : Room h) (tail : ListAt h q xs)
    (small : xs.length < 8192) (both : h.next + 32 ≤ h.pages * 65536)
    (below : h.pages < 65536) (x y : Word) :
    ∃ a b, cons h x q = (.allocated h.next, a) ∧ cons a y q = (.allocated a.next, b) ∧
      a.next = h.next + 16 ∧ ListAt b h.next (x :: xs) ∧ ListAt b a.next (y :: xs) ∧
      ListAt b q xs := by
  rw [← (smaller_heap h below).1] at both
  exact shared_within_capacity ok room tail small both x y

/-- Precisely one more cell fits. A second allocation with a short tail
    is refused before writing, even though its bytes would be addressable. -/
theorem final_cell (ok : Valid h) (maximum : h.pages = 65536)
    (last : h.next = 4294967264) (tail : ListAt h q xs) (short : xs.length < 8192)
    (x y : Word) :
    ∃ a, cons h x q = (.allocated h.next, a) ∧ Valid a ∧
      a.next = 4294967280 ∧ ListAt a h.next (x :: xs) ∧
      (∀ r ys, ListAt h r ys → ListAt a r ys) ∧ cons a y q = (.exhausted, a) := by
  have room : Room h := by rw [Room, maximum, last]; decide
  obtain ⟨a, first, va, step, _, _, _, left, keep⟩ :=
    load_after_publish ok room tail short x
  have stop : ¬ Room a := by unfold Room; omega
  exact ⟨a, first, va, by omega, left, keep, exhaustion va (keep _ _ tail) short stop y⟩

#print axioms smaller_heap
#print axioms shared_within_capacity
#print axioms final_cell
#print axioms unpack
#print axioms retired
#print axioms nil_safe
#print axioms invalid
#print axioms zero_length
#print axioms limit_first
#print axioms exhaustion
#print axioms load_after_publish
#print axioms shared_tail

-- The two cells straddle a page boundary. Their shared nonempty tail
-- starts one cell earlier. All three are in already available pages.
private def blank : Bytes := fun _ => 0
private def initial := reset blank 2 65504

example (x y z : Word) :
    ∃ a b c, cons initial z 0 = (.allocated 65504, a) ∧
      cons a x 65504 = (.allocated 65520, b) ∧ cons b y 65504 = (.allocated 65536, c) ∧
      ListAt c 65520 [x,z] ∧ ListAt c 65536 [y,z] ∧ ListAt c 65504 [z] := by
  obtain ⟨a, first, va, step, _, pages, _, tail, _⟩ :=
    load_after_publish (h := initial) (q := 0) (xs := []) (by decide) (by decide)
      rfl (by decide) z
  change a.next = 65520 at step
  change a.pages = 2 at pages
  have room : Room a := by
    unfold Room
    rw [step, pages]
    decide
  have both : a.next + 32 ≤ a.pages * 65536 := by
    rw [step, pages]
    decide
  obtain ⟨b, c, second, third, advance, left, right, kept⟩ :=
    shared_tail va room tail (show 1 < 8192 by decide) both (by omega) x y
  have cursor : b.next = 65536 := by omega
  rw [step] at second left
  rw [cursor] at third right
  exact ⟨a, b, c, first, second, third, left, right, kept⟩

-- Pin the little-endian lanes independently of unpack.
example : ((store 2 (metaSlot 65536) (pack 0x1234 0x1020) blank).2 65544).val = 0x34 :=
  by decide
example : ((store 2 (metaSlot 65536) (pack 0x1234 0x1020) blank).2 65548).val = 0x20 :=
  by decide
example : sizeOfCell (pack 8192 65536) = 8192 ∧ tailOfCell (pack 8192 65536) = 65536 :=
  by decide
example : sizeOfCell (pack 7 65536) ≠ 65536 := by decide

-- Refusal at the cursor, after reset, and for malformed arena sizes.
example : (cons initial 1 65504).1 = Outcome.invalid := by rfl
example : (cons (reset blank 1 65536) 1 0).1 = Outcome.exhausted := by rfl
example : (cons (reset blank 2 65535) 1 0).1 = Outcome.invalid := by rfl
-- The old 65536-page refusal came from the restricted model. The emitted
-- guard admits that page count and rejects out-of-range arenas.
example : (cons (reset blank 65536 65536) 1 0).1 = Outcome.allocated 65536 := by rfl
example : (cons (reset blank 65537 65536) 1 0).1 = Outcome.invalid := by rfl
example : (cons (reset blank 65536 4294967296) 1 0).1 = Outcome.invalid := by rfl
example : (cons (reset blank 65536 4294967264) 1 0).1 = Outcome.allocated 4294967264 := by rfl
example : cons (reset blank 65536 4294967280) 1 0 =
    (.exhausted, reset blank 65536 4294967280) := by rfl
example : reserve (reset blank 65536 4294967280) 1 0 8192 =
    (.lengthLimit, reset blank 65536 4294967280) := by rfl
example : ¬ Room (reset blank 65536 4294967280) := by decide

-- Isolate the pre-allocation decision without fabricating a related tail.
example : (reserve initial 1 65504 8191).1 = Outcome.allocated 65504 := by rfl
example : reserve (reset blank 1 65536) 1 65504 8192 =
    (.lengthLimit, reset blank 1 65536) := by rfl

end FrameMemory.ListCell
