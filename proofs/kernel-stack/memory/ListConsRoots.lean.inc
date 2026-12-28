namespace FrameMemory.ListExport

open ListCell ListCell.ListConsStores

variable {h : Heap} {xs : List Word} {ws : List Write} {q : Nat}

private theorem selected_memory (log : List Write) (pages p : Nat)
    (can : p + 12 ≤ pages * 65536) :
    selected (memory log) pages p = some (consLength log p) := by
  rw [selected, ite_eq_left can, consLength, read_memory]
  rfl

-- Even Nil performs the load before select. The returned bits matter
-- only for a live cell, entirely below the next write.
private theorem observed (ok : Valid h) (initial : h.bytes = memory ws)
    (tail : ListAt h q xs) :
    q + 12 ≤ h.pages * 65536 ∧ consLength ws q = xs.length := by
  obtain ⟨_, earlier, _, w, got, size⟩ := tail_info ok tail
  unfold Valid at ok
  have can : q + 12 ≤ h.pages * 65536 := by omega
  have loaded := selected_of_load (q := q) (by omega) got
  rw [size, initial, selected_memory _ _ _ can] at loaded
  exact ⟨can, Option.some.inj loaded⟩

private theorem fixed_log (ok : Valid h) (initial : h.bytes = memory ws)
    (tail : ListAt h q xs) (short : xs.length < 8192) (room : Room h) (x : Word) :
    runFixed h x q = (.allocated h.next,
      { h with bytes := memory (consLog ws h.next x.toNat q), next := h.next + 16 }) := by
  obtain ⟨_, earlier, _, w, got, size⟩ := tail_info ok tail
  have can := (observed ok initial tail).1
  unfold Valid at ok
  unfold Room at room
  have ptr : q < 4294967296 := by omega
  have addr := (slot_addr (p := h.next) (by omega)).1
  have fits : Fits h.pages (headSlot h.next) := by
    rw [Fits, addr]
    simp only [headSlot]
    omega
  have apart : Apart (headSlot h.next) (metaSlot q) := by
    have other := (slot_addr ptr).2
    exact Or.inr (by omega)
  have wrote := (load_store fits x h.bytes).1
  have reread := (load_other fits apart x h.bytes).trans got
  have first := selected_of_load ptr got
  have second := selected_of_load ptr reread
  rw [size] at first second
  have head : (store h.pages (headSlot h.next) x h.bytes).2 =
      memory (⟨h.next, 8, x.toNat⟩ :: ws) := by
    rw [store, ite_eq_left fits, addr, initial, memory_store]
    rfl
  have same := second
  rw [head, selected_memory _ _ _ can] at same
  have inc : (consLength (⟨h.next, 8, x.toNat⟩ :: ws) q + 1) % 4294967296 =
      xs.length + 1 := by rw [Option.some.inj same]; omega
  simp only [runFixed, first, ite_eq_right (Nat.not_le.mpr short), ite_eq_left room,
    wrote, ↓reduceIte, second]
  simp only [head, consLog, inc, memory_store]
  rfl

section

variable (grant : Bool) (a0 a1 a2 a3 a4 a5 a6 : Nat) (x : Word) (rest : Raw)
  (g0 g1 g2 : Nat) (more : Raw) (grows : Nat)
  (ok : Valid h) (initial : h.bytes = memory ws) (tail : ListAt h q xs)

include ok initial tail

/-- Status 19 takes priority even at the last representable cursor. -/
theorem cons_action_limit (limit : 8192 ≤ xs.length) :
    consCore.act grant
      ⟨a0 :: a1 :: a2 :: a3 :: a4 :: a5 :: a6 :: x.toNat :: q :: rest, [],
        g0 :: g1 :: g2 :: h.next :: more, h.pages, ws, grows, false⟩ =
      some ⟨a0 :: a1 :: a2 :: 19 :: a4 :: a5 :: a6 :: x.toNat :: q :: rest, [],
        g0 :: g1 :: g2 :: h.next :: more, h.pages, ws, grows, true⟩ ∧
    cons h x q = (.lengthLimit, h) := by
  obtain ⟨can, len⟩ := observed ok initial tail
  exact ⟨cons_length_action grant a0 a1 a2 a3 a4 a5 a6 x.toNat q rest
    g0 g1 g2 h.next more h.pages ws grows can (by rw [len]; exact limit),
    limit_first ok tail limit x⟩

theorem cons_action_cursor (short : xs.length < 8192) (limit : 4294967280 ≤ h.next) :
    consCore.act grant
      ⟨a0 :: a1 :: a2 :: a3 :: a4 :: a5 :: a6 :: x.toNat :: q :: rest, [],
        g0 :: g1 :: g2 :: h.next :: more, h.pages, ws, grows, false⟩ =
      some ⟨a0 :: a1 :: a2 :: 20 :: a4 :: a5 :: a6 :: x.toNat :: q :: rest, [],
        g0 :: g1 :: g2 :: h.next :: more, h.pages, ws, grows, true⟩ ∧
    cons h x q = (.exhausted, h) := by
  obtain ⟨can, len⟩ := observed ok initial tail
  exact ⟨cons_cursor_action grant a0 a1 a2 a3 a4 a5 a6 x.toNat q rest
    g0 g1 g2 h.next more h.pages ws grows can (by rw [len]; exact short) limit,
    exhaustion ok tail short (fun room => Nat.not_lt.mpr limit room.1) x⟩

theorem cons_action_preserves_roots (short : xs.length < 8192) (room : Room h) :
    ∃ out : Heap, consCore.act grant
      ⟨a0 :: a1 :: a2 :: a3 :: a4 :: a5 :: a6 :: x.toNat :: q :: rest, [],
        g0 :: g1 :: g2 :: h.next :: more, h.pages, ws, grows, false⟩ =
      some ⟨a0 :: a1 :: a2 :: a3 :: a4 :: a5 :: h.next :: x.toNat :: q :: rest, [],
        g0 :: g1 :: g2 :: (h.next + 16) :: more, h.pages,
        consLog ws h.next x.toNat q, grows, false⟩ ∧
      memory (consLog ws h.next x.toNat q) = out.bytes ∧
      cons h x q = (.allocated h.next, out) ∧ Valid out ∧
      out.next = h.next + 16 ∧ out.start = h.start ∧ out.pages = h.pages ∧
      readCell out h.next = some (x, xs.length + 1, q) ∧ ListAt out h.next (x :: xs) ∧
      ∀ p ys, ListAt h p ys → ListAt out p ys := by
  obtain ⟨can, len⟩ := observed ok initial tail
  have aligned : h.next % 16 = 0 := by unfold Valid at ok; omega
  have action := cons_store_action grant a0 a1 a2 a3 a4 a5 a6 x.toNat q rest
    g0 g1 g2 h.next more h.pages ws grows can (by rw [len]; exact short)
    room.1 aligned room.2
  obtain ⟨out, step, properties⟩ := ListConsStores.success ok tail short room x
  refine ⟨out, action, ?_, (runFixed_eq_cons ok tail x).symm.trans step, properties⟩
  rw [fixed_log ok initial tail short room x] at step
  cases step
  rfl

end

#print axioms cons_action_limit
#print axioms cons_action_cursor
#print axioms cons_action_preserves_roots

end FrameMemory.ListExport
