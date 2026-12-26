/- A read addresses the slot of a live binding. A scoped write can only
   use a fresh slot. Its contents can remain in the physical locals
   after the binder is dropped from the environment. -/
namespace Bridge
open Kernel0 KernelStack CoreBytes

private theorem atBinding {R : α → β → Prop} {xs ys a b} {j : Nat}
    (h : Aligned R xs ys) (x : xs[j]? = some a) (y : ys[j]? = some b) : R a b := by
  induction h generalizing j with
  | nil => simp at x
  | cons head _ ih =>
    cases j with
    | zero =>
      simp at x y
      subst_vars
      exact head
    | succ j => exact ih x y

theorem localRead {m slots Γ ρ s} {j i : Nat} {ty v}
    (h : Frame slots Γ ρ s) (atSlot : Γ[j]? = some (i, ty)) (read : ρ[j]? = some v) :
    Gives m [.get i] s (Post slots Γ ρ s ty) (.ok v) := by
  obtain ⟨good, found⟩ := atBinding h.2.1 atSlot read
  refine .done (t := {s with stack := word v :: s.stack}) ?_ ⟨good, rfl, rfl, h⟩
  refine ⟨1, ?_⟩
  rintro (_|n) hn
  · omega
  change s.locals[i]? = some (word v) at found
  simp [CoreBytes.execute, CoreBytes.advance, step, found]

theorem preserveBindings {Γ : Context} {ρ : Env} {ls : List Word} {i : Nat} (w : Word)
    (h : Aligned (fun (p : Nat × Ty) v => Good p.2 v ∧ ls[p.1]? = some (word v)) Γ ρ)
    (fresh : i ∉ Γ.map Prod.fst) :
    Aligned (fun (p : Nat × Ty) v => Good p.2 v ∧ (ls.set i w)[p.1]? = some (word v)) Γ ρ := by
  induction h with
  | nil => exact .nil
  | cons head _ ih =>
    simp only [List.map_cons, List.mem_cons, not_or] at fresh
    exact .cons ⟨head.1, (List.getElem?_set_ne fresh.1).trans head.2⟩ (ih fresh.2)

-- The write of a fresh slot keeps every live binding.
theorem store {m slots Γ ρ s} {i : Nat} {ty v}
    (h : Frame slots Γ ρ s) (ht : Good ty v) (slot : slots[i]? = some (tag ty))
    (fresh : i ∉ Γ.map Prod.fst) :
    ∃ t, Runs m [.setLocal i] {s with stack := word v :: s.stack} (.next t) ∧
      Frame slots ((i,ty)::Γ) (v::ρ) t ∧ t.stack = s.stack ∧ t.depth = s.depth := by
  let t := {s with locals := s.locals.set i (word v)}
  obtain ⟨hs, elem⟩ := List.getElem?_eq_some_iff.mp slot
  have within : i < s.locals.length := by simpa [← h.1] using hs
  have same : laneOf s.locals[i] = laneOf (word v) := by
    rw [goodLane ht]
    rw [← h.1, List.getElem?_map, List.getElem?_eq_getElem within] at slot
    exact Option.some.inj slot
  have write : Runs m [.setLocal i] {s with stack := word v :: s.stack} (.next t) := by
    refine ⟨1, ?_⟩
    rintro (_|n) hn
    · omega
    simp [CoreBytes.execute, CoreBytes.advance, step, List.getElem?_eq_getElem within, same, t]
    rfl
  have types : t.locals.map laneOf = slots := by
    change (s.locals.set i (word v)).map laneOf = slots
    rw [List.map_set, goodLane ht, h.1, ← elem, List.set_getElem_self hs]
  exact ⟨t, write,
    ⟨types, .cons ⟨ht, List.getElem?_set_self within⟩ (preserveBindings _ h.2.1 fresh), h.2.2⟩,
    rfl, rfl⟩

theorem localBind {m slots Γ ρ s} {i : Nat} {ty ret v body r}
    (h : Frame slots Γ ρ s) (ht : Good ty v) (slot : slots[i]? = some (tag ty))
    (fresh : i ∉ Γ.map Prod.fst)
    (ih : ∀ t, Frame slots ((i,ty)::Γ) (v::ρ) t →
      Gives m body t (Post slots ((i,ty)::Γ) (v::ρ) t ret) r) :
    Gives m (.setLocal i :: body) {s with stack := word v :: s.stack}
      (Post slots Γ ρ s ret) r := by
  obtain ⟨t, write, live, st, dp⟩ := store (m := m) h ht slot fresh
  cases ih t live with
  | done run post =>
    obtain ⟨ok, stack, depth, types, align, bound⟩ := post
    cases align with
    | cons _ rest =>
      exact .done (write.chain run)
        ⟨ok, by rw [stack, st], depth.trans dp, types, rest, bound⟩
  | fail run status => exact .fail (write.chain run) status
  | limit run hit => exact .limit (write.chain run) hit

-- As the block has no inputs, the chosen arm must compute its result
-- starting from an empty operand stack. A stopped arm never rejoins.
private theorem stoppedArm {m} {s : State} {ty yes no o} (b : Bool)
    (run : Runs m (if b then yes else no) {s with stack := []} (.stop o)) :
    Runs m [.branch (some (tag ty)) yes no] {s with stack := word (.b b) :: s.stack}
      (.stop o) := by
  obtain ⟨k, steps⟩ := run
  refine ⟨k+1, ?_⟩
  rintro (_|n) hn
  · omega
  have chosen := steps n (by omega)
  cases b <;> simp [CoreBytes.execute, CoreBytes.advance, step, branch, word] at chosen ⊢ <;> simp [chosen]

theorem selectHere {m slots Γ ρ s ty yes no r} (b : Bool)
    (arm : Gives m (if b then yes else no) {s with stack := []}
      (Post slots Γ ρ {s with stack := []} ty) r) :
    Gives m [.branch (some (tag ty)) yes no] {s with stack := word (.b b) :: s.stack}
      (Post slots Γ ρ s ty) r := by
  cases arm with
  | fail run status => exact .fail (stoppedArm b run) status
  | limit run hit => exact .limit (stoppedArm b run) hit
  | @done v t run post =>
    obtain ⟨ok, stack, depth, live⟩ := post
    change t.stack = [word v] at stack
    refine .done (t := {t with stack := word v :: s.stack}) ?_ ⟨ok, rfl, depth, live⟩
    obtain ⟨k, steps⟩ := run
    refine ⟨k+1, ?_⟩
    rintro (_|n) hn
    · omega
    have chosen := steps n (by omega)
    cases b <;> simp [CoreBytes.execute, CoreBytes.advance, step, branch, word] at chosen ⊢ <;>
      simp [chosen, stack, goodLane ok] <;> rfl

theorem selectArm {m slots Γ ρ s ty yes no r} (b : Bool) (h : Frame slots Γ ρ s)
    (ih : ∀ t, Frame slots Γ ρ t →
      Gives m (if b then yes else no) t (Post slots Γ ρ t ty) r) :
    Gives m [.branch (some (tag ty)) yes no] {s with stack := word (.b b) :: s.stack}
      (Post slots Γ ρ s ty) r :=
  selectHere b (ih {s with stack := []} h)

end Bridge
