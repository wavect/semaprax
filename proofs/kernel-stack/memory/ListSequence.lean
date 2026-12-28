import ListCell

/-!
  Repeated construction in the fixed-capacity ListCell model (#3126).
  The input is a list of already evaluated words in logical head-to-tail
  order. The heap is exclusive, with no reset or growth between steps.
  Only the construction itself supplies pointers to cons. No emitted
  Wasm, engine behavior, or receipt acceptance is asserted here.
-/
namespace FrameMemory.ListCell.Sequence

/-- Build the tail first, then prepend the head. Nil consumes no cell.
    This projection keeps only successful builds. The frontier theorems
    below inspect the next cons directly to distinguish its failures. -/
def build (h : Heap) : List Word → Option (Nat × Heap)
  | [] => some (0, h)
  | x :: xs =>
    match build h xs with
    | none => none
    | some (q, mid) =>
      match cons mid x q with
      | (.allocated p, out) => some (p, out)
      | _ => none

/-- The returned pointer denotes the entire input in the returned heap.
    Every earlier list remains readable through its original pointer. -/
structure Built (h : Heap) (xs : List Word) (p : Nat) (out : Heap) : Prop where
  ran : build h xs = some (p, out)
  valid : Valid out
  cursor : out.next = h.next + 16 * xs.length
  start : out.start = h.start
  pages : out.pages = h.pages
  root : ListAt out p xs
  preserved : ∀ q ys, ListAt h q ys → ListAt out q ys

variable {h : Heap} {xs : List Word}

/-- Before the last page the old physical space and fullness conditions
    are exactly the effective ones, including at the 65535-page frontier. -/
theorem capacity_below_limit (below : h.pages < 65536) :
    capacity h = h.pages * 65536 := by
  unfold capacity
  exact Nat.min_eq_left (by omega)

theorem construct (ok : Valid h) (small : xs.length ≤ 8192)
    (space : h.next + 16 * xs.length ≤ capacity h) :
    ∃ p out, Built h xs p out := by
  induction xs with
  | nil =>
    exact ⟨0, h, ⟨rfl, ok, rfl, rfl, rfl, rfl, fun _ _ old => old⟩⟩
  | cons x xs ih =>
    rw [List.length_cons] at small space
    obtain ⟨q, mid, tail⟩ := ih (by omega) (by omega)
    have cursor := tail.cursor
    have pages := tail.pages
    have room : Room mid := by
      unfold Room
      rw [capacity, Nat.min_def] at space
      split at space <;> omega
    obtain ⟨out, step, valid, advance, start, pageEq, _, root, keep⟩ :=
      load_after_publish tail.valid room tail.root (by omega) x
    refine ⟨mid.next, out, ⟨?_, valid, ?_, start.trans tail.start, pageEq.trans pages,
      root, fun r ys old => keep r ys (tail.preserved r ys old)⟩⟩
    · simp only [build, tail.ran, step]
    · rw [List.length_cons]
      omega

theorem construct_below_limit (ok : Valid h) (below : h.pages < 65536)
    (small : xs.length ≤ 8192) (space : h.next + 16 * xs.length ≤ h.pages * 65536) :
    ∃ p out, Built h xs p out :=
  construct ok small (by rw [capacity_below_limit below]; exact space)

/-- Either frontier on a smaller heap still fills every physical byte. -/
theorem Built.full_below_limit {p out} (result : Built h xs p out)
    (below : h.pages < 65536) (full : out.next = capacity out) :
    out.next = out.pages * 65536 :=
  full.trans (capacity_below_limit (h := out) (by rw [result.pages]; exact below))

private theorem fill (ok : Valid h) (small : xs.length ≤ 8192)
    (space : h.next + 16 * xs.length = capacity h) :
    ∃ p out, Built h xs p out ∧ out.next = capacity out ∧ ¬ Room out := by
  obtain ⟨p, out, result⟩ := construct ok small (by omega)
  have full : out.next = capacity out := by
    rw [result.cursor, space]
    unfold capacity
    rw [result.pages]
  refine ⟨p, out, result, full, ?_⟩
  unfold Room
  rw [capacity, Nat.min_def] at full
  split at full <;> omega

/-- After 8192 real publications even an exactly full heap selects
    status 19 first. The entire heap, including its cursor, is unchanged. -/
theorem length_frontier (ok : Valid h) (size : xs.length = 8192)
    (space : h.next + 131072 = capacity h) :
    ∃ p out, Built h xs p out ∧ out.next = capacity out ∧ ¬ Room out ∧
      ∀ x, cons out x p = (.lengthLimit, out) := by
  obtain ⟨p, out, result, full, tight⟩ := fill (xs := xs) ok (by omega) (by omega)
  exact ⟨p, out, result, full, tight, limit_first result.valid result.root (by omega)⟩

/-- With one fewer slot the 8191-cell tail still admits a new head by
    length, so lack of space selects status 20 without changing the heap. -/
theorem capacity_frontier (ok : Valid h) (size : xs.length = 8191)
    (space : h.next + 131056 = capacity h) :
    ∃ p out, Built h xs p out ∧ out.next = capacity out ∧ ¬ Room out ∧
      ∀ x, cons out x p = (.exhausted, out) := by
  obtain ⟨p, out, result, full, tight⟩ :=
    fill (xs := xs) ok (by omega) (by omega)
  exact ⟨p, out, result, full, tight, exhaustion result.valid result.root (by omega) tight⟩

-- Both boundaries are reachable from reset, with arbitrary initial bytes.
-- Moving the arena start by one cell removes exactly one available slot.
set_option maxRecDepth 16384 in
private theorem full_at_reset (m : Bytes) (xs ys : List Word)
    (long : xs.length = 8192) (short : ys.length = 8191) :
    (∃ p out, Built (reset m 3 65536) xs p out ∧
      out.next = 196608 ∧ ∀ x, cons out x p = (.lengthLimit, out)) ∧
    (∃ p out, Built (reset m 3 65552) ys p out ∧
      out.next = 196608 ∧ ∀ x, cons out x p = (.exhausted, out)) := by
  constructor
  · obtain ⟨p, out, result, full, _, refuse⟩ :=
      length_frontier (h := reset m 3 65536) (xs := xs)
        (by simp only [Valid, reset]; decide) long (by simp only [capacity, reset]; decide)
    have physical := result.full_below_limit (by simp only [reset]; decide) full
    rw [result.pages] at physical
    simp only [reset, Nat.reduceMul] at physical
    exact ⟨p, out, result, physical, refuse⟩
  · obtain ⟨p, out, result, full, _, refuse⟩ :=
      capacity_frontier (h := reset m 3 65552) (xs := ys)
        (by simp only [Valid, reset]; decide) short (by simp only [capacity, reset]; decide)
    have physical := result.full_below_limit (by simp only [reset]; decide) full
    rw [result.pages] at physical
    simp only [reset, Nat.reduceMul] at physical
    exact ⟨p, out, result, physical, refuse⟩

theorem reachable (m : Bytes) (w : Word) :
    (∃ p out, Built (reset m 3 65536) (List.replicate 8192 w) p out ∧
      out.next = 196608 ∧ ∀ x, cons out x p = (.lengthLimit, out)) ∧
    (∃ p out, Built (reset m 3 65552) (List.replicate 8191 w) p out ∧
      out.next = 196608 ∧ ∀ x, cons out x p = (.exhausted, out)) :=
  full_at_reset m (List.replicate 8192 w) (List.replicate 8191 w)
    (List.length_replicate (n := 8192) (a := w))
    (List.length_replicate (n := 8191) (a := w))

#print axioms capacity_below_limit
#print axioms construct
#print axioms construct_below_limit
#print axioms Built.full_below_limit
#print axioms length_frontier
#print axioms capacity_frontier
#print axioms reachable

end FrameMemory.ListCell.Sequence
