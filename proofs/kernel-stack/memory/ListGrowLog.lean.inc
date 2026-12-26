namespace FrameMemory.ListExport

/-- All recorded stores fit in the current memory, even those superseded
    by a later store. Memory growth must not expose a stale log entry. -/
def InBounds (ws : List Write) (pages : Nat) : Prop :=
  ∀ w ∈ ws, w.addr + w.width ≤ pages * 65536

variable {ws : List Write} {pages : Nat}

theorem inBounds_empty (pages : Nat) : InBounds [] pages := by
  simp [InBounds]

private theorem bounded_push {w : Write} :
    InBounds (w :: ws) pages ↔
      w.addr + w.width ≤ pages * 65536 ∧ InBounds ws pages := by
  simp only [InBounds, List.forall_mem_cons]

theorem inBounds_grow (ok : InBounds ws pages) : InBounds ws (pages + 1) := by
  intro w member
  have bound := ok w member
  omega

theorem inBounds_cons {c x q : Nat} (ok : InBounds ws pages)
    (room : c + 16 ≤ pages * 65536) : InBounds (consLog ws c x q) pages := by
  simp only [consLog, bounded_push]
  refine ⟨?_, ?_, ?_, ok⟩ <;> omega

theorem inBounds_result {b p : Nat} (ok : InBounds ws pages)
    (room : b + 24 ≤ pages * 65536) : InBounds (resultLog ws b p) pages := by
  have cleared : InBounds (emptyLog ws b) pages := by
    simp only [emptyLog, bounded_push]
    refine ⟨?_, ?_, ?_, ok⟩ <;> omega
  by_cases nil : p = 0
  · rw [resultLog, if_pos nil]
    exact cleared
  · simp only [resultLog, if_neg nil, headLog, tagLog, bounded_push]
    refine ⟨?_, ?_, ?_, cleared⟩ <;> omega

private theorem past_log (ok : InBounds ws pages) {i : Nat}
    (past : pages * 65536 ≤ i) : byteAt ws i = 0 := by
  induction ws with
  | nil => rfl
  | cons w ws ih =>
    obtain ⟨bound, rest⟩ := bounded_push.mp ok
    have away : ¬ (w.addr ≤ i ∧ i < w.addr + w.width) := by omega
    rw [byteAt, if_neg away]
    exact ih rest

/-- A zero-filled page grant requires no new writes. This is equality on
    all addresses, including the bytes beyond the newly granted page. -/
theorem grow_memory {h : ListCell.Heap} (ok : InBounds ws h.pages)
    (initial : h.bytes = memory ws) : (ListGrowth.extend h).bytes = memory ws := by
  funext i
  by_cases fresh : h.pages * 65536 ≤ i ∧ i < (h.pages + 1) * 65536
  · rw [ListGrowth.fresh_byte h fresh]
    apply Fin.ext
    change 0 = byteAt ws i % 256
    exact congrArg (fun n : Nat => n % 256) (past_log ok fresh.1).symm
  · simp only [ListGrowth.extend, if_neg fresh, initial]

-- A structurally valid one-page heap can still carry a bogus store at the
-- first byte of page two. Extending clears that byte, while replay keeps 1.
private def staleLog : List Write := [⟨65536, 4, 1⟩]
private def staleHeap : ListCell.Heap := ⟨memory staleLog, 1, 65536, 65536⟩

theorem stale_log :
    ListCell.Valid staleHeap ∧ staleHeap.bytes = memory staleLog ∧
    ¬ InBounds staleLog staleHeap.pages ∧
    (ListGrowth.extend staleHeap).bytes ≠ memory staleLog := by
  refine ⟨by decide, rfl, ?_, ?_⟩
  · intro ok
    have bad : 65536 + 4 ≤ 1 * 65536 := ok ⟨65536, 4, 1⟩ List.mem_cons_self
    omega
  · intro same
    have different : (ListGrowth.extend staleHeap).bytes 65536 ≠ memory staleLog 65536 :=
      by decide
    exact different (congrFun same 65536)

#print axioms inBounds_empty
#print axioms inBounds_grow
#print axioms inBounds_cons
#print axioms inBounds_result
#print axioms grow_memory
#print axioms stale_log

end FrameMemory.ListExport
