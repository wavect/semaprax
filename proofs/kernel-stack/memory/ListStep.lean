import ListGrowth
import ListConsStores

/-!
  Composition at the boundary between the two component proofs. The
  operation below substitutes separate metadata stores on both the
  original and the extended heap. It inherits the fixed heap domain and
  the one-answer policy of ListGrowth. No extra sources are certified.
-/
namespace FrameMemory.ListStep

open ListCell ListCell.ListConsStores ListGrowth

variable {h : Heap} {q : Nat} {xs : List Word}

def step (h : Heap) (x : Word) (q : Nat) (grant : Bool) : Outcome × Heap :=
  match runFixed h x q with
  | (.exhausted, _) =>
      if grant = true ∧ h.next = h.pages * 65536 ∧ h.pages + 1 < 65536 then
        runFixed (extend h) x q
      else (.exhausted, h)
  | result => result

/-- Equality of outcomes and entire heaps for either growth response. -/
theorem agrees (ok : Valid h) (tail : ListAt h q xs) (x : Word) (grant : Bool) :
    step h x q grant = attempt h x q grant := by
  unfold step attempt
  rw [runFixed_eq_cons ok tail]
  generalize cons h x q = result
  obtain ⟨outcome, out⟩ := result
  cases outcome <;> try rfl
  by_cases bound : h.pages + 1 < 65536
  · rw [runFixed_eq_cons (valid_extend ok bound) (preserve bound tail)]
  · simp [bound]

/-- At the growth frontier the new head can share an existing tail,
    and no root from before the extension is lost. -/
theorem allocated_across_page (ok : Valid h) (tail : ListAt h q xs)
    (small : xs.length < 8192) (frontier : h.next = h.pages * 65536)
    (bound : h.pages + 1 < 65536) (x : Word) :
    ∃ out, step h x q true = (.allocated h.next, out) ∧ Valid out ∧
      out.next = h.next + 16 ∧ out.pages = h.pages + 1 ∧
      ListAt out h.next (x :: xs) ∧ ∀ p ys, ListAt h p ys → ListAt out p ys := by
  rw [agrees ok tail]
  obtain ⟨out, result, valid, next, _, pages, _, root, keep⟩ :=
    granted ok tail small frontier bound x
  exact ⟨out, result, valid, next, pages, root, keep⟩

#print axioms agrees
#print axioms allocated_across_page

end FrameMemory.ListStep
