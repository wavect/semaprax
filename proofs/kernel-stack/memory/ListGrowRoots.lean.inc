namespace FrameMemory.ListExport

open ListCell

variable {h : Heap} {xs : List Word} {ws : List Write} {q : Nat}

-- Once the length and cursor guards pass, the aligned cursor either
-- has a whole cell or is exactly at a physical frontier. In the latter
-- case the maximum page count cannot have been reached.
theorem capacity_cases (h : Heap) (ok : Valid h) (safe : h.next < 4294967280) :
    Room h ∨ (h.next = h.pages * 65536 ∧ h.pages < 65536) := by
  unfold Valid at ok
  unfold Room
  omega

section

variable (a0 a1 a2 a3 a4 a5 a6 : Nat) (x : Word) (rest : Raw)
  (g0 g1 g2 : Nat) (more : Raw) (grows : Nat)
  (ok : Valid h) (initial : h.bytes = memory ws) (tail : ListAt h q xs)
  (short : xs.length < 8192) (frontier : h.next = h.pages * 65536)

include ok initial tail short frontier

/-- A failed growth counts one attempt, records 20 and exits. No old
    byte, global or pointer changes and no length store takes place. -/
theorem cons_action_denied :
    consCore.act false
      ⟨a0 :: a1 :: a2 :: a3 :: a4 :: a5 :: a6 :: x.toNat :: q :: rest, [],
        g0 :: g1 :: g2 :: h.next :: more, h.pages, ws, grows, false⟩ =
      some ⟨a0 :: a1 :: a2 :: 20 :: a4 :: a5 :: a6 :: x.toNat :: q :: rest, [],
        g0 :: g1 :: g2 :: h.next :: more, h.pages, ws, grows + 1, true⟩ ∧
    ListGrowth.attempt h x q false = (.exhausted, h) := by
  obtain ⟨can, len⟩ := observed ok initial tail
  have below : h.pages < 65536 := by unfold Valid at ok; omega
  exact ⟨cons_denied_action a0 a1 a2 a3 a4 a5 a6 x.toNat q rest
    g0 g1 g2 h.next more h.pages ws grows can (by rw [len]; exact short)
    (by omega) frontier ok.1 below, ListGrowth.denied ok tail short frontier x⟩

/-- A successful growth exposes only zeros before the stores. The
    resulting heap is valid, the bounded log determines its bytes and
    prior roots remain readable, even after granting the last page. -/
theorem cons_action_granted (bounded : InBounds ws h.pages) :
    ∃ out : Heap, consCore.act true
      ⟨a0 :: a1 :: a2 :: a3 :: a4 :: a5 :: a6 :: x.toNat :: q :: rest, [],
        g0 :: g1 :: g2 :: h.next :: more, h.pages, ws, grows, false⟩ =
      some ⟨a0 :: a1 :: a2 :: a3 :: a4 :: a5 :: h.next :: x.toNat :: q :: rest, [],
        g0 :: g1 :: g2 :: (h.next + 16) :: more, h.pages + 1,
        consLog ws h.next x.toNat q, grows + 1, false⟩ ∧
      out.bytes = memory (consLog ws h.next x.toNat q) ∧
      InBounds (consLog ws h.next x.toNat q) out.pages ∧
      ListGrowth.attempt h x q true = (.allocated h.next, out) ∧ Valid out ∧
      out.next = h.next + 16 ∧ out.start = h.start ∧ out.pages = h.pages + 1 ∧
      readCell out h.next = some (x, xs.length + 1, q) ∧ ListAt out h.next (x :: xs) ∧
      ∀ p ys, ListAt h p ys → ListAt out p ys := by
  obtain ⟨can, len⟩ := observed ok initial tail
  have bound : h.pages + 1 ≤ 65536 := by unfold Valid at ok; omega
  have safe : h.next < 4294967280 := by omega
  have act := cons_granted_action a0 a1 a2 a3 a4 a5 a6 x.toNat q rest
    g0 g1 g2 h.next more h.pages ws grows can (by rw [len]; exact short)
    safe frontier ok.1 bound
  obtain ⟨out, step, properties⟩ := ListGrowth.granted ok tail short frontier bound x
  have room : Room (ListGrowth.extend h) := by
    simp only [Room, ListGrowth.extend]
    omega
  refine ⟨out, act, ?_, ?_, step, properties⟩
  · have valid := ListGrowth.valid_extend ok bound
    have old := ListGrowth.preserve bound tail
    have no : ¬ Room h := by unfold Room; omega
    have full := exhaustion ok tail short no x
    have retry : ListGrowth.attempt h x q true = cons (ListGrowth.extend h) x q := by
      simp only [ListGrowth.attempt, full, frontier, bound, and_self, ↓reduceIte]
    rw [retry, ← ListConsStores.runFixed_eq_cons valid old,
      fixed_log valid (grow_memory bounded initial) old short room] at step
    exact congrArg Heap.bytes (Prod.mk.inj step).2.symm
  · rw [properties.2.2.2.1]
    exact inBounds_cons (inBounds_grow bounded) (by omega)

end

#print axioms capacity_cases
#print axioms cons_action_denied
#print axioms cons_action_granted

end FrameMemory.ListExport
