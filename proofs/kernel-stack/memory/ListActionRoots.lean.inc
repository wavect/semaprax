namespace FrameMemory.ListExport

open ListCell

/-- An incoming state with a valid root and a separate writable result
    frame executes the checker's uncons fragment. Both temporary locals
    receive the original pointer. The exact write history decodes to the
    selected case, with all previously readable lists still readable. -/
theorem action_preserves_roots (grant : Bool)
    (a0 a1 base a3 a4 a5 p a7 a8 a9 a10 a11 : Nat) (rest stack globals : Raw)
    (ws : List Write) (grows : Nat) (h : Heap) (xs : List Word)
    (ok : Valid h) (initial : h.bytes = memory ws)
    (frame : ListUncons.Writable h (base + 8)) (root : ListAt h p xs) :
    ∃ out : Heap,
      uncons.act grant
        ⟨a0 :: a1 :: base :: a3 :: a4 :: a5 :: p :: a7 :: a8 :: a9 :: a10 :: a11 :: rest,
         stack, globals, h.pages, ws, grows, false⟩ =
        some ⟨a0 :: a1 :: base :: a3 :: a4 :: a5 :: p :: a7 :: a8 :: p :: a10 :: p :: rest,
          stack, globals, h.pages, resultLog ws (base + 8) p, grows, false⟩ ∧
      memory (resultLog ws (base + 8) p) = out.bytes ∧
      ListUncons.uncons h (base + 8) p = some out ∧
      Valid out ∧ out.pages = h.pages ∧ out.start = h.start ∧ out.next = h.next ∧
      ListUncons.Decoded h out (base + 8) p xs ∧
      (∀ i, i < base + 8 ∨ base + 8 + 24 ≤ i → out.bytes i = h.bytes i) ∧
      ∀ r ys, ListAt h r ys → ListAt out r ys := by
  obtain ⟨fits, small, cell⟩ := ListUncons.access_bounds ok frame root
  obtain ⟨out, step, properties⟩ := ListUncons.uncons_preserves_roots ok frame root
  have act := uncons_action grant a0 a1 base a3 a4 a5 p a7 a8 a9 a10 a11
    rest stack globals h.pages ws grows fits small cell
  refine ⟨out, act, ?_, step, properties⟩
  rw [ListUncons.uncons, ite_eq_left (And.intro frame cell)] at step
  cases step
  rw [result_memory, ← initial]
  rfl

#print axioms memory_store
#print axioms read_memory
#print axioms result_memory
#print axioms uncons_action
#print axioms action_preserves_roots

end FrameMemory.ListExport
