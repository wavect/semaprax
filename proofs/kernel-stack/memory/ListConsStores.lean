import ListCell

/-!
  Fixed-capacity refinement of the closed list_cons memory operations in
  src/wasm/aggregate/list_ops.rs. The head and tail have been evaluated,
  the cursor is exclusive, and growth is unavailable. The input tail must
  be related by ListAt. The fixed heap has fewer than 65536 pages.
  No claim about decoding, arbitrary outside pointers, growth success,
  a wrapper, an engine or a receipt.
-/
namespace FrameMemory.ListCell.ListConsStores

-- Use byte operations at their concrete widths. At width eight these
-- reduce to the same functions as the private recursion in Frame.
private def read : Nat → Bytes → Nat → Nat
  | 0, _, _ => 0
  | k + 1, m, p => (m p).val + 256 * read k m (p + 1)

private def putByte (m : Bytes) (p x : Nat) : Bytes :=
  fun i => if i = p then ⟨x % 256, Nat.mod_lt _ (by decide)⟩ else m i

private def write : Nat → Bytes → Nat → Nat → Bytes
  | 0, m, _, _ => m
  | k + 1, m, p, x => write k (putByte m p x) (p + 1) (x / 256)

private theorem low_read (m : Bytes) (p : Nat) :
    sizeOfCell (BitVec.ofNat 64 (read 8 m p)) = read 4 m p := by
  change (read 8 m p % 18446744073709551616) % 4294967296 = read 4 m p
  have split : read 8 m p = read 4 m p + 4294967296 * read 4 m (p + 4) := by
    simp only [read, Nat.add_assoc, Nat.reduceAdd]
    omega
  have low : read 4 m p < 4294967296 := by
    simp only [read]
    omega
  rw [split]
  omega

private theorem low_write (k : Nat) (m : Bytes) (p n q : Nat) :
    write k m p (n + 256 ^ k * q) = write k m p n := by
  induction k generalizing m p n with
  | zero => rfl
  | succ k ih =>
    rw [Nat.pow_succ, Nat.mul_comm (256 ^ k) 256, Nat.mul_assoc]
    have low : putByte m p (n + 256 * (256 ^ k * q)) = putByte m p n := by
      have byte : (n + 256 * (256 ^ k * q)) % 256 = n % 256 := by omega
      funext i
      by_cases atByte : i = p
      · apply Fin.ext
        simp only [putByte, ite_eq_left atByte, byte]
      · simp only [putByte, ite_eq_right atByte]
    have high : (n + 256 * (256 ^ k * q)) / 256 = n / 256 + 256 ^ k * q := by omega
    rw [write, write, low, high, ih]

variable {h : Heap} {q : Nat} {xs : List Word}

private theorem slot_addr {p : Nat} (bound : p < 4294967296) :
    (headSlot p).addr = p ∧ (metaSlot p).addr = p + 8 := by
  have low : (BitVec.ofNat 32 p).toNat = p := Nat.mod_eq_of_lt bound
  change (BitVec.ofNat 32 p).toNat + 0 = p ∧ (BitVec.ofNat 32 p).toNat + 8 = p + 8
  exact ⟨low, congrArg (· + 8) low⟩

/-- Two independent i32.store operations agree on every byte with one
    packed i64.store. No zero-initialization assumption on the new cell. -/
private theorem split_meta_store (ok : Valid h) (room : Room h) (m : Bytes)
    {n : Nat} (small : n ≤ 8192) (ptr : q < 4294967296) :
    (store h.pages (metaSlot h.next) (pack n q) m).2 =
      write 4 (write 4 m (h.next + 8) n) (h.next + 12) q := by
  unfold Valid at ok
  unfold Room at room
  have addr := (slot_addr (p := h.next) (by omega)).2
  have fits : Fits h.pages (metaSlot h.next) := by
    rw [Fits, addr]
    simp only [metaSlot]
    omega
  have fit : n + 4294967296 * q < 18446744073709551616 := by omega
  have bits : (pack n q).toNat = n + 4294967296 * q := Nat.mod_eq_of_lt fit
  rw [store, ite_eq_left fits, addr, bits]
  let a := n + 4294967296 * q
  change write 4 (write 4 m (h.next + 8) a) (h.next + 12)
    (a / 256 / 256 / 256 / 256) = _
  have bottom : write 4 m (h.next + 8) a = write 4 m (h.next + 8) n :=
    low_write 4 m (h.next + 8) n q
  have top : a / 256 / 256 / 256 / 256 = q := by
    unfold a
    omega
  rw [bottom, top]

-- i32.load offset=8 precedes select, including when q is zero.
private def selected (m : Bytes) (pages q : Nat) : Option Nat :=
  if q + 12 ≤ pages * 65536 then
    let bits := read 4 m (q + 8)
    some (if q = 0 then 0 else bits)
  else none

private theorem selected_of_load {m : Bytes} {pages : Nat} {w : Word}
    (ptr : q < 4294967296) (got : load pages (metaSlot q) m = some w) :
    selected m pages q = some (if q = 0 then 0 else sizeOfCell w) := by
  have addr := (slot_addr ptr).2
  by_cases fits : Fits pages (metaSlot q)
  · have bound : q + 12 ≤ pages * 65536 := by
      have stop := fits.2.2.2
      change q + 16 ≤ pages * 65536 at stop
      omega
    rw [load, ite_eq_left fits, addr] at got
    change some (BitVec.ofNat 64 (read 8 m (q + 8))) = some w at got
    have eq := Option.some.inj got
    rw [selected, ite_eq_left bound, ← eq, low_read]
  · rw [load, ite_eq_right fits] at got
    cases got

private theorem tail_info (ok : Valid h) (tail : ListAt h q xs) :
    (q = 0 ∨ Live h q) ∧ q + 16 ≤ h.next ∧ ¬ (q ≠ 0 ∧ xs.length = 0) ∧
    ∃ w, load h.pages (metaSlot q) h.bytes = some w ∧
      (if q = 0 then 0 else sizeOfCell w) = xs.length := by
  cases xs with
  | nil =>
    change q = 0 at tail
    subst q
    obtain ⟨w, got⟩ := nil_safe ok
    unfold Valid at ok
    exact ⟨Or.inl rfl, by omega, fun bad => bad.1 rfl, w, got, rfl⟩
  | cons y ys =>
    obtain ⟨live, _, _, _, cell, _⟩ := tail
    have ne : q ≠ 0 := Nat.ne_of_gt live.1
    refine ⟨Or.inr live, live.2.2.2, by simp, ?_⟩
    unfold readCell at cell
    cases a : load h.pages (headSlot q) h.bytes with
    | none => simp [a] at cell
    | some z =>
      cases b : load h.pages (metaSlot q) h.bytes with
      | none => simp [a, b] at cell
      | some w =>
        simp [a, b] at cell
        exact ⟨w, rfl, by simp [ne, cell.2.1]⟩

/-- The guarded path writes the head, reloads the old length, stores the
    two low words separately and only then advances the heap global.
    The capacity test covers all three stores. A growth attempt cannot
    succeed in this model. Invalid reads are unreachable for related tails. -/
def runFixed (h : Heap) (x : Word) (q : Nat) : Outcome × Heap :=
  match selected h.bytes h.pages q with
  | none => (.invalid, h)
  | some n =>
    if 8192 ≤ n then (.lengthLimit, h)
    else if Room h then
      let head := store h.pages (headSlot h.next) x h.bytes
      if head.1 then
        match selected head.2 h.pages q with
        | none => (.invalid, h)
        | some again =>
          let m := write 4 head.2 (h.next + 8) (again + 1)
          let bytes := write 4 m (h.next + 12) q
          (.allocated h.next, { h with bytes := bytes, next := h.next + 16 })
      else (.invalid, h)
    else (.exhausted, h)

-- Expose the private packed publication by definitional equality only.
private def packed (h : Heap) (x : Word) (q n : Nat) : Outcome × Heap :=
  if 8192 ≤ n then (.lengthLimit, h)
  else if Room h then
    let m := (store h.pages (headSlot h.next) x h.bytes).2
    let bytes := (store h.pages (metaSlot h.next) (pack (n + 1) q) m).2
    (.allocated h.next, { h with bytes := bytes, next := h.next + 16 })
  else (.exhausted, h)

private theorem model (ok : Valid h) (allowed : q = 0 ∨ Live h q)
    {n : Nat} (nonzero : ¬ (q ≠ 0 ∧ n = 0)) (got : count h q = some n) (x : Word) :
    cons h x q = packed h x q n := by
  have valid : Valid h ∧ (q = 0 ∨ Live h q) := ⟨ok, allowed⟩
  rw [cons, ite_eq_left valid, got]
  change (if q ≠ 0 ∧ n = 0 then (Outcome.invalid, h) else packed h x q n) = _
  exact ite_eq_right nonzero

/-- Agreement includes all bytes of the heap, the result address and
    cursor on success, and the original heap on either refusal. -/
theorem runFixed_eq_cons (ok : Valid h) (tail : ListAt h q xs) (x : Word) :
    runFixed h x q = cons h x q := by
  obtain ⟨allowed, earlier, nonzero, w, got, size⟩ := tail_info ok tail
  have ptr : q < 4294967296 := by
    unfold Valid at ok
    omega
  have counted : count h q = some xs.length := by
    rw [count, got]
    exact congrArg some size
  have first := selected_of_load ptr got
  rw [size] at first
  rw [model ok allowed nonzero counted x]
  by_cases limit : 8192 ≤ xs.length
  · simp only [runFixed, first, packed, ite_eq_left limit]
  by_cases room : Room h
  · have fits : Fits h.pages (headSlot h.next) := by
      unfold Valid at ok
      unfold Room at room
      have addr := (slot_addr (p := h.next) (by omega)).1
      rw [Fits, addr]
      simp only [headSlot]
      omega
    have apart : Apart (headSlot h.next) (metaSlot q) := by
      unfold Room at room
      have addr := (slot_addr (p := h.next) (by omega)).1
      have other := (slot_addr ptr).2
      exact Or.inr (by omega)
    have wrote := (load_store fits x h.bytes).1
    have reread := (load_other fits apart x h.bytes).trans got
    have second := selected_of_load ptr reread
    rw [size] at second
    have lanes := split_meta_store ok room (store h.pages (headSlot h.next) x h.bytes).2
      (n := xs.length + 1) (by omega) ptr
    simp only [runFixed, first, packed, ite_eq_right limit, ite_eq_left room, wrote,
      ↓reduceIte, second, lanes]
  · simp only [runFixed, first, packed, ite_eq_right limit, ite_eq_right room]

theorem success (ok : Valid h) (tail : ListAt h q xs)
    (small : xs.length < 8192) (room : Room h) (x : Word) :
    ∃ out, runFixed h x q = (.allocated h.next, out) ∧ Valid out ∧
      out.next = h.next + 16 ∧ out.start = h.start ∧ out.pages = h.pages ∧
      readCell out h.next = some (x, xs.length + 1, q) ∧ ListAt out h.next (x :: xs) ∧
      ∀ p ys, ListAt h p ys → ListAt out p ys := by
  rw [runFixed_eq_cons ok tail]
  exact load_after_publish ok room tail small x

theorem length_limit (ok : Valid h) (tail : ListAt h q xs)
    (limit : 8192 ≤ xs.length) (x : Word) : runFixed h x q = (.lengthLimit, h) := by
  rw [runFixed_eq_cons ok tail, limit_first ok tail limit]

theorem no_capacity (ok : Valid h) (tail : ListAt h q xs)
    (small : xs.length < 8192) (full : ¬ Room h) (x : Word) :
    runFixed h x q = (.exhausted, h) := by
  rw [runFixed_eq_cons ok tail, exhaustion ok tail small full]

#print axioms runFixed_eq_cons
#print axioms success
#print axioms length_limit
#print axioms no_capacity

end FrameMemory.ListCell.ListConsStores
