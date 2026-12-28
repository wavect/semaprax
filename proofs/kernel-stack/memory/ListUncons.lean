import ListCell

/-!
  Component model of emit_list_uncons in src/wasm/aggregate/list_ops.rs.
  Assume exclusive memory and an already evaluated ListAt root. The frame
  belongs to this operation and is disjoint from all published cells.
  Refusal of the frame is a failed proof obligation. No decoder, engine,
  wrapper, outside pointer or receipt claim.
-/
namespace FrameMemory.ListUncons

open ListCell

variable {h : Heap} {b p : Nat} {xs : List Word}

-- At width eight these recurrences reduce to Frame's private byte operations.
def read : Nat → Bytes → Nat → Nat
  | 0, _, _ => 0
  | n + 1, m, p => (m p).val + 256 * read n m (p + 1)

private def put (m : Bytes) (p x : Nat) : Bytes :=
  fun i => if i = p then ⟨x % 256, Nat.mod_lt _ (by decide)⟩ else m i

private def write : Nat → Bytes → Nat → Nat → Bytes
  | 0, m, _, _ => m
  | n + 1, m, p, x => write n (put m p x) (p + 1) (x / 256)

private theorem untouched (n : Nat) (m : Bytes) (p x i : Nat)
    (away : i < p ∨ p + n ≤ i) : write n m p x i = m i := by
  induction n generalizing m p x with
  | zero => rfl
  | succ n ih =>
    rw [write, ih _ _ _ (by omega)]
    simp [put, show i ≠ p by omega]

private theorem round_trip (n : Nat) (m : Bytes) (p x : Nat) (small : x < 256 ^ n) :
    read n (write n m p x) p = x := by
  induction n generalizing m p x with
  | zero =>
    simp only [Nat.pow_zero] at small
    simp only [read]
    omega
  | succ n ih =>
    have high : x / 256 < 256 ^ n := by
      rw [Nat.div_lt_iff_lt_mul (by decide : 0 < 256)]
      rwa [Nat.pow_succ] at small
    rw [write, read, untouched n _ (p + 1) _ p (by omega), ih _ _ _ high]
    simp only [put, ↓reduceIte]
    exact Nat.mod_add_div x 256

private theorem away (k n p q : Nat) (apart : q + k ≤ p ∨ p + n ≤ q)
    (m : Bytes) (x : Nat) : read k (write n m p x) q = read k m q := by
  induction k generalizing q with
  | zero => rfl
  | succ k ih =>
    rw [read, read, untouched n m p x q (by omega), ih (q + 1) (by omega)]

private theorem halves (m : Bytes) (p : Nat) :
    read 8 m p = read 4 m p + 4294967296 * read 4 m (p + 4) := by
  simp only [read, Nat.add_assoc, Nat.reduceAdd]
  omega

private theorem bounded (m : Bytes) (p : Nat) : read 4 m p < 4294967296 := by
  simp only [read]
  omega

private theorem word_bound (m : Bytes) (p : Nat) : read 8 m p < 18446744073709551616 := by
  rw [halves]
  have low := bounded m p
  have high := bounded m (p + 4)
  omega

/-- A frame may lie below the arena or above all published cells. -/
abbrev Writable (h : Heap) (b : Nat) : Prop :=
  b + 24 ≤ h.pages * 65536 ∧ (b + 24 ≤ h.start ∨ h.next ≤ b)

private def clearFrame (m : Bytes) (b : Nat) : Bytes :=
  write 8 (write 8 (write 8 m b 0) (b + 8) 0) (b + 16) 0

private def tagged (m : Bytes) (b : Nat) : Bytes :=
  write 4 (clearFrame m b) b 1

private def withHead (m : Bytes) (b p : Nat) : Bytes :=
  let t := tagged m b
  write 8 t (b + 8) (read 8 t p)

private def resultBytes (m : Bytes) (b p : Nat) : Bytes :=
  if p = 0 then clearFrame m b
  else
    let a := withHead m b p
    write 4 a (b + 16) (read 4 a (p + 12))

def uncons (h : Heap) (b p : Nat) : Option Heap :=
  if Writable h b ∧ (p = 0 ∨ p + 16 ≤ h.pages * 65536) then
    some { h with bytes := resultBytes h.bytes b p }
  else none

/-- Observe the exact two narrow payloads, the head and both padding lanes. -/
def lanes (m : Bytes) (b : Nat) : Nat × Nat × Nat × Nat × Nat :=
  (read 4 m b, read 4 m (b + 4), read 8 m (b + 8), read 4 m (b + 16), read 4 m (b + 20))

private theorem cleared (m : Bytes) (b : Nat) :
    lanes (clearFrame m b) b = (0, 0, 0, 0, 0) := by
  have first : read 8 (clearFrame m b) b = 0 := by
    unfold clearFrame
    rw [away 8 8 (b + 16) b (by omega), away 8 8 (b + 8) b (by omega),
      round_trip 8 _ _ 0 (by decide)]
  have middle : read 8 (clearFrame m b) (b + 8) = 0 := by
    unfold clearFrame
    rw [away 8 8 (b + 16) (b + 8) (by omega), round_trip 8 _ _ 0 (by decide)]
  have last : read 8 (clearFrame m b) (b + 16) = 0 := by
    unfold clearFrame
    rw [round_trip 8 _ _ 0 (by decide)]
  rw [halves] at first last
  change read 4 (clearFrame m b) (b + 16) +
    4294967296 * read 4 (clearFrame m b) (b + 20) = 0 at last
  unfold lanes
  simp only [Prod.mk.injEq]
  omega

private theorem populated (m : Bytes) (b x q : Nat)
    (head : x < 18446744073709551616) (ptr : q < 4294967296) :
    lanes (write 4 (write 8 (tagged m b) (b + 8) x) (b + 16) q) b =
      (1, 0, x, q, 0) := by
  have zeros := cleared m b
  simp only [lanes, Prod.mk.injEq] at zeros
  unfold lanes tagged
  rw [away 4 4 (b + 16) b (by omega), away 4 8 (b + 8) b (by omega),
    round_trip 4 _ _ 1 (by decide), away 4 4 (b + 16) (b + 4) (by omega),
    away 4 8 (b + 8) (b + 4) (by omega), away 4 4 b (b + 4) (by omega),
    away 8 4 (b + 16) (b + 8) (by omega), round_trip 8 _ _ x head,
    round_trip 4 _ _ q ptr, away 4 4 (b + 16) (b + 20) (by omega),
    away 4 8 (b + 8) (b + 20) (by omega), away 4 4 b (b + 20) (by omega),
    zeros.2.1, zeros.2.2.2.2]

private def Outside (b : Nat) (m out : Bytes) : Prop :=
  ∀ i, i < b ∨ b + 24 ≤ i → out i = m i

private theorem clear_outside (m : Bytes) (b : Nat) : Outside b m (clearFrame m b) := by
  intro i other
  unfold clearFrame
  rw [untouched 8 _ (b + 16) _ i (by omega), untouched 8 _ (b + 8) _ i (by omega),
    untouched 8 _ b _ i (by omega)]

private theorem tag_outside (m : Bytes) (b : Nat) : Outside b m (tagged m b) := by
  intro i other
  unfold tagged
  rw [untouched 4 _ b _ i (by omega), clear_outside m b i other]

private theorem head_outside (m : Bytes) (b p : Nat) : Outside b m (withHead m b p) := by
  intro i other
  simp only [withHead]
  rw [untouched 8 _ (b + 8) _ i (by omega), tag_outside m b i other]

private theorem outside (m : Bytes) (b p : Nat) : Outside b m (resultBytes m b p) := by
  by_cases nil : p = 0
  · rw [resultBytes, ite_eq_left nil]
    exact clear_outside m b
  intro i other
  simp only [resultBytes, ite_eq_right nil]
  rw [untouched 4 _ (b + 16) _ i (by omega), head_outside m b p i other]

private theorem unchanged {m out : Bytes} (same : Outside b m out) (n i : Nat)
    (other : i + n ≤ b ∨ b + 24 ≤ i) : read n out i = read n m i := by
  induction n generalizing i with
  | zero => rfl
  | succ n ih =>
    rw [read, read, same i (by omega), ih (i + 1) (by omega)]

-- The upper four bytes of metadata, rather than the length at offset 8,
-- are the pointer used by the emitted i32.load.
private theorem cell_bytes (ok : Valid h) (live : Live h p) :
    readCell h p = some (BitVec.ofNat 64 (read 8 h.bytes p),
      read 4 h.bytes (p + 8), read 4 h.bytes (p + 12)) := by
  unfold Valid at ok
  unfold Live at live
  have ptr : p < 4294967296 := by omega
  have addr : (BitVec.ofNat 32 p).toNat = p := Nat.mod_eq_of_lt ptr
  have first : (headSlot p).addr = p := addr
  have second : (metaSlot p).addr = p + 8 := congrArg (· + 8) addr
  have ha : Fits h.pages (headSlot p) := by
    rw [Fits, first]
    simp only [headSlot]
    omega
  have hb : Fits h.pages (metaSlot p) := by
    rw [Fits, second]
    simp only [metaSlot]
    omega
  have head : load h.pages (headSlot p) h.bytes =
      some (BitVec.ofNat 64 (read 8 h.bytes p)) := by
    rw [load, ite_eq_left ha, first] <;> rfl
  let w := BitVec.ofNat 64 (read 8 h.bytes (p + 8))
  have packedRead : load h.pages (metaSlot p) h.bytes = some w := by
    rw [load, ite_eq_left hb, second] <;> rfl
  have bits : w.toNat = read 8 h.bytes (p + 8) :=
    Nat.mod_eq_of_lt (word_bound h.bytes (p + 8))
  have split : w.toNat = read 4 h.bytes (p + 8) + 4294967296 * read 4 h.bytes (p + 12) :=
    bits.trans (halves h.bytes (p + 8))
  have small := bounded h.bytes (p + 8)
  have size : sizeOfCell w = read 4 h.bytes (p + 8) := by
    unfold sizeOfCell
    omega
  have tail : tailOfCell w = read 4 h.bytes (p + 12) := by
    unfold tailOfCell
    omega
  simp [readCell, head, packedRead, size, tail]

private theorem preserve (ok : Valid h) (frame : Writable h b) {m : Bytes}
    (same : Outside b h.bytes m) (old : ListAt h p xs) :
    ListAt { h with bytes := m } p xs := by
  induction xs generalizing p with
  | nil => exact old
  | cons y ys ih =>
    obtain ⟨live, small, t, earlier, got, tail⟩ := old
    refine ⟨live, small, t, earlier, ?_, ih tail⟩
    rw [cell_bytes ok live] at got
    rw [cell_bytes (h := { h with bytes := m }) ok live]
    unfold Writable at frame
    unfold Live at live
    simp only [unchanged same 8 p (by omega), unchanged same 4 (p + 8) (by omega),
      unchanged same 4 (p + 12) (by omega)]
    exact got

/-- The selected tail is the original link, even when several pointers
    denote equal sequences. Padding is zero on both paths. -/
def Decoded (h out : Heap) (b p : Nat) : List Word → Prop
  | [] => lanes out.bytes b = (0, 0, 0, 0, 0)
  | x :: ys => ∃ q, readCell h p = some (x, ys.length + 1, q) ∧
      lanes out.bytes b = (1, 0, x.toNat, q, 0) ∧ ListAt out q ys

private theorem nonempty (frame : Writable h b) (live : Live h p) :
    lanes (resultBytes h.bytes b p) b =
      (1, 0, read 8 h.bytes p, read 4 h.bytes (p + 12), 0) := by
  have ne := Nat.ne_of_gt live.1
  unfold Writable at frame
  unfold Live at live
  have afterHead := unchanged (head_outside h.bytes b p) 4 (p + 12) (by omega)
  have afterTag := unchanged (tag_outside h.bytes b) 8 p (by omega)
  simp only [resultBytes, ite_eq_right ne]
  rw [afterHead]
  simp only [withHead, afterTag]
  exact populated h.bytes b (read 8 h.bytes p) (read 4 h.bytes (p + 12))
    (word_bound h.bytes p) (bounded h.bytes (p + 12))

theorem access_bounds (ok : Valid h) (frame : Writable h b) (root : ListAt h p xs) :
    b + 24 ≤ h.pages * 65536 ∧ h.pages * 65536 ≤ 4294967296 ∧
      (p = 0 ∨ p + 16 ≤ h.pages * 65536) := by
  unfold Valid at ok
  refine ⟨frame.1, by omega, ?_⟩
  cases xs with
  | nil => exact Or.inl root
  | cons x ys =>
    obtain ⟨live, _⟩ := root
    unfold Live at live
    omega

theorem uncons_preserves_roots (ok : Valid h) (frame : Writable h b)
    (root : ListAt h p xs) :
    ∃ out, uncons h b p = some out ∧ Valid out ∧ out.pages = h.pages ∧
      out.start = h.start ∧ out.next = h.next ∧ Decoded h out b p xs ∧
      (∀ i, i < b ∨ b + 24 ≤ i → out.bytes i = h.bytes i) ∧
      ∀ r ys, ListAt h r ys → ListAt out r ys := by
  have safe := (access_bounds ok frame root).2.2
  rw [uncons, ite_eq_left (And.intro frame safe)]
  have same := outside h.bytes b p
  refine ⟨_, rfl, ok, rfl, rfl, rfl, ?_, same, fun _ _ old => preserve ok frame same old⟩
  cases xs with
  | nil =>
    change p = 0 at root
    subst p
    exact cleared h.bytes b
  | cons x ys =>
    obtain ⟨live, _, t, _, got, tail⟩ := root
    refine ⟨t, got, ?_, preserve ok frame same tail⟩
    rw [cell_bytes ok live] at got
    simp only [Option.some.injEq, Prod.mk.injEq] at got
    have head : read 8 h.bytes p = x.toNat := by
      rw [← got.1]
      exact (Nat.mod_eq_of_lt (word_bound h.bytes p)).symm
    change lanes (resultBytes h.bytes b p) b = (1, 0, x.toNat, t, 0)
    rw [nonempty frame live, head, got.2.2]

theorem refused (bad : ¬ Writable h b) : uncons h b p = none := by
  simp [uncons, bad]

#print axioms access_bounds
#print axioms uncons_preserves_roots
#print axioms refused

-- A stale frame, a two-cell list whose tail is 64 and length is 2,
-- and an overlapping frame that would erase part of that tail.
private def stale : Bytes := fun _ => 255
private def two : Heap :=
  let first := write 8 (write 8 stale 64 7) 72 1
  let second := write 8 (write 8 first 80 42) 88 (pack 2 64).toNat
  ⟨second, 1, 64, 96⟩

example : ListAt two 80 [42, 7] := by
  exact ⟨by decide, by decide, 64, by decide, by decide,
    by decide, by decide, 0, by decide, by decide, rfl⟩

example : read 4 two.bytes (80 + 8) = 2 ∧ read 4 two.bytes (80 + 12) = 64 := by decide
example : (uncons two 40 80).map (fun h => lanes h.bytes 40) = some (1, 0, 42, 64, 0) :=
  by decide
example : (uncons two 40 0).map (fun h => lanes h.bytes 40) = some (0, 0, 0, 0, 0) :=
  by decide
example : uncons two 41 80 = none := refused (by decide)
example : uncons two 65513 0 = none := refused (by decide)

end FrameMemory.ListUncons
