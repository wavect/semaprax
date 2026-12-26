import ListCell

/-!
  One growth answer for an exclusive ListCell arena. The first cons
  classifies the request without changing the heap on failure. Only an
  exhausted frontier can use the answer. A grant can reach 65536
  pages. The last 16 bytes are still reserved by the cursor guard.
  No instruction, engine, or receipt claim.
-/
namespace FrameMemory.ListGrowth

open ListCell

variable {h : Heap} {p q : Nat} {xs : List Word}

/-- Bytes beyond the enlarged memory remain unobservable. -/
def extend (h : Heap) : Heap :=
  { h with pages := h.pages + 1, bytes := fun i =>
      if h.pages * 65536 ≤ i ∧ i < (h.pages + 1) * 65536 then 0 else h.bytes i }

theorem old_byte (h : Heap) {i : Nat} (old : i < h.pages * 65536) :
    (extend h).bytes i = h.bytes i := by
  simp [extend, Nat.not_le_of_lt old]

theorem fresh_byte (h : Heap) {i : Nat}
    (fresh : h.pages * 65536 ≤ i ∧ i < (h.pages + 1) * 65536) :
    (extend h).bytes i = 0 := by
  simp only [extend, ite_eq_left fresh]

theorem valid_extend (ok : Valid h) (bound : h.pages + 1 ≤ 65536) :
    Valid (extend h) := by
  unfold Valid at ok
  simp only [Valid, extend]
  omega

-- Frame.load's private reader unfolds to this expression at width eight.
private def octets : Nat → Bytes → Nat → Nat
  | 0, _, _ => 0
  | n + 1, m, i => (m i).val + 256 * octets n m (i + 1)

private theorem same_octets (n i : Nat) (old : i + n ≤ h.pages * 65536) :
    octets n (extend h).bytes i = octets n h.bytes i := by
  induction n generalizing i with
  | zero => rfl
  | succ n ih =>
    rw [octets, octets, old_byte h (i := i) (by omega), ih (i + 1) (by omega)]

private theorem same_load (bound : h.pages + 1 ≤ 65536) {s : Slot} {v : Word}
    (read : load h.pages s h.bytes = some v) :
    load (extend h).pages s (extend h).bytes = some v := by
  by_cases fits : Fits h.pages s
  · have fits' : Fits (extend h).pages s := by
      unfold Fits at fits
      simp only [Fits, extend]
      omega
    rw [load, ite_eq_left fits']
    rw [load, ite_eq_left fits] at read
    have old : s.addr + 8 ≤ h.pages * 65536 := Nat.le_trans fits.2.2.1 fits.2.2.2
    have bytes := same_octets (h := h) 8 s.addr old
    exact (congrArg (fun n => some (BitVec.ofNat 64 n)) bytes).trans read
  · simp [load, fits] at read

private theorem same_cell (bound : h.pages + 1 ≤ 65536) {v : Word × Nat × Nat}
    (read : readCell h p = some v) : readCell (extend h) p = some v := by
  cases a : load h.pages (headSlot p) h.bytes with
  | none => simp [readCell, a] at read
  | some x =>
    cases b : load h.pages (metaSlot p) h.bytes with
    | none => simp [readCell, a, b] at read
    | some w =>
      simpa only [readCell, a, b, same_load bound a, same_load bound b] using read

theorem preserve (bound : h.pages + 1 ≤ 65536) (old : ListAt h p xs) :
    ListAt (extend h) p xs := by
  induction xs generalizing p with
  | nil => exact old
  | cons y ys ih =>
    obtain ⟨live, small, t, earlier, read, tail⟩ := old
    exact ⟨live, small, t, earlier, same_cell bound read, ih tail⟩

def attempt (h : Heap) (x : Word) (q : Nat) (grant : Bool) : Outcome × Heap :=
  match cons h x q with
  | (.exhausted, _) =>
      if grant = true ∧ h.next = h.pages * 65536 ∧ h.pages + 1 ≤ 65536 then
        cons (extend h) x q
      else (.exhausted, h)
  | result => result

theorem limit_first (ok : Valid h) (tail : ListAt h q xs)
    (limit : 8192 ≤ xs.length) (x : Word) (grant : Bool) :
    attempt h x q grant = (.lengthLimit, h) := by
  simp [attempt, ListCell.limit_first ok tail limit]

private theorem full (frontier : h.next = h.pages * 65536) : ¬ Room h := by
  unfold Room
  omega

theorem denied (ok : Valid h) (tail : ListAt h q xs) (small : xs.length < 8192)
    (frontier : h.next = h.pages * 65536) (x : Word) :
    attempt h x q false = (.exhausted, h) := by
  simp [attempt, exhaustion ok tail small (full frontier)]

theorem existing (ok : Valid h) (room : Room h) (tail : ListAt h q xs)
    (small : xs.length < 8192) (x : Word) (grant : Bool) :
    ∃ h', attempt h x q grant = (.allocated h.next, h') ∧
      Valid h' ∧ h'.next = h.next + 16 ∧ h'.start = h.start ∧ h'.pages = h.pages ∧
      readCell h' h.next = some (x, xs.length + 1, q) ∧ ListAt h' h.next (x :: xs) ∧
      ∀ p ys, ListAt h p ys → ListAt h' p ys := by
  obtain ⟨h', step, rest⟩ := load_after_publish ok room tail small x
  refine ⟨h', ?_, rest⟩
  simp [attempt, step]

theorem granted (ok : Valid h) (tail : ListAt h q xs) (small : xs.length < 8192)
    (frontier : h.next = h.pages * 65536) (bound : h.pages + 1 ≤ 65536) (x : Word) :
    ∃ h', attempt h x q true = (.allocated h.next, h') ∧
      Valid h' ∧ h'.next = h.next + 16 ∧ h'.start = h.start ∧ h'.pages = h.pages + 1 ∧
      readCell h' h.next = some (x, xs.length + 1, q) ∧ ListAt h' h.next (x :: xs) ∧
      ∀ p ys, ListAt h p ys → ListAt h' p ys := by
  have room : Room (extend h) := by
    simp only [Room, extend]
    omega
  obtain ⟨h', step, valid, next, start, pages, read, root, keep⟩ :=
    load_after_publish (valid_extend ok bound) room (preserve bound tail) small x
  refine ⟨h', ?_, valid, next, start, pages, read, root, fun p ys old =>
    keep p ys (preserve bound old)⟩
  rw [attempt, exhaustion ok tail small (full frontier)]
  change (if true = true ∧ h.next = h.pages * 65536 ∧ h.pages + 1 ≤ 65536 then
    cons (extend h) x q else (.exhausted, h)) = _
  have allow : true = true ∧ h.next = h.pages * 65536 ∧ h.pages + 1 ≤ 65536 :=
    ⟨rfl, frontier, bound⟩
  rw [ite_eq_left allow]
  exact step

#print axioms old_byte
#print axioms fresh_byte
#print axioms valid_extend
#print axioms preserve
#print axioms limit_first
#print axioms denied
#print axioms existing
#print axioms granted

-- The old total byte function need not be zero outside its visible page.
private def edge : Heap := reset (fun _ => 255) 1 65536

example : (extend edge).bytes 65535 = 255 ∧ (extend edge).bytes 65536 = 0 := by decide
example : attempt edge 42 0 false = (.exhausted, edge) :=
  denied (xs := []) (by decide) rfl (by decide) rfl 42

example : ∃ h', attempt edge 42 0 true = (.allocated 65536, h') ∧
    h'.pages = 2 ∧ h'.next = 65552 ∧ ListAt h' 65536 [42] := by
  obtain ⟨h', step, _, next, _, pages, _, root, _⟩ :=
    granted (h := edge) (q := 0) (xs := []) (by decide) rfl (by decide) rfl (by decide) 42
  exact ⟨h', step, pages, next, root⟩

end FrameMemory.ListGrowth
