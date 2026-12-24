/- Sequential code, isolated branches and primitive operations preserve
   the current frame depth. An arithmetic exception is still possible. -/
namespace Bridge
open Kernel0 KernelStack CoreBytes

theorem Stable.append {m a b room} (x : Stable m a room) (y : Stable m b room) :
    Stable m (a ++ b) room := by
  obtain ⟨i, first⟩ := x
  obtain ⟨j, rest⟩ := y
  refine ⟨max i j + 1, ?_⟩
  rintro (_|n) hn s hs
  · omega
  have one := first (n+1) (by omega) s hs
  simp only [CoreBytes.execute, List.foldl_append] at one ⊢
  cases h : a.foldl (CoreBytes.advance m (CoreBytes.execute m n)) (some (.next s)) with
  | none =>
    clear rest
    induction b with
    | nil => trivial
    | cons _ _ ih => exact ih
  | some f =>
    rw [h] at one
    cases f with
    | stop o =>
      clear rest
      induction b with
      | nil => exact one
      | cons _ _ ih => exact ih
    | next t =>
      change t.depth = s.depth at one
      rw [← one]
      exact rest (n+1) (by omega) t (by rwa [one])

theorem stableNil (m : Image) (room : Nat) : Stable m [] room := by
  refine ⟨1, ?_⟩
  rintro (_|n) hn s hs
  · omega
  rfl

-- Invalid operands can cause a failed step, but cannot select a depth fault.
private theorem stableBind {d : BitVec 32} {x : Option α} {k : α → Option Flow}
    (h : ∀ a, StableEnd d (k a)) : StableEnd d (x >>= k) := by
  cases x with
  | none => trivial
  | some a => exact h a

theorem stableBranch {m a b room} (ty : Nat) (x : Stable m a room) (y : Stable m b room) :
    Stable m [.branch (some ty) a b] room := by
  obtain ⟨i, yes⟩ := x
  obtain ⟨j, no⟩ := y
  refine ⟨max i j + 1, ?_⟩
  rintro (_|n) hn s hs
  · omega
  change StableEnd s.depth (CoreBytes.branch (CoreBytes.execute m n) (some ty) a b s)
  unfold CoreBytes.branch
  split
  · rename_i test tail cond
    have chosen : StableEnd s.depth (CoreBytes.execute m n
        (if test == 0 then b else a) {s with stack := []}) := by
      split
      · exact no n (by omega) _ hs
      · exact yes n (by omega) _ hs
    cases h : CoreBytes.execute m n (if test == 0 then b else a) {s with stack := []} with
    | none => trivial
    | some f =>
      rw [h] at chosen
      cases f with
      | stop _ => exact chosen
      | next t =>
        change StableEnd s.depth (do
          guard (t.stack.map laneOf = (some ty).toList)
          pure (.next {t with stack := t.stack ++ tail}))
        exact stableBind (fun _ => chosen)
  · trivial

def Basic : Op → Prop
  | .c32 _ | .c64 _ | .get _ | .setLocal _ | .tee _ | .simple _ => True
  | .call f => f < 6
  | _ => False

private theorem stableImport (s : State) (slot : Nat) :
    StableEnd s.depth (CoreBytes.arithmetic slot s) := by
  unfold CoreBytes.arithmetic
  refine stableBind (fun args => stableBind (fun result => ?_))
  cases result with
  | ok _ => rfl
  | error _ => exact fun impossible => by contradiction

private theorem stableDivide (s : State) (quotient : Bool) :
    StableEnd s.depth (CoreBytes.divide quotient s) := by
  unfold CoreBytes.divide
  split
  · split
    · exact fun impossible => by contradiction
    · rfl
  · trivial

theorem stableBasic (m : Image) (room : Nat) (op : Op) (h : Basic op) :
    Stable m [op] room := by
  refine ⟨1, ?_⟩
  rintro (_|n) hn s hs
  · omega
  change StableEnd s.depth (CoreBytes.step m (CoreBytes.execute m n) s op)
  cases op with
  | c32 | c64 => rfl
  | get _ => exact stableBind (fun _ => rfl)
  | setLocal i | tee i =>
    simp only [CoreBytes.step]
    split
    · exact stableBind (fun _ => stableBind (fun _ => rfl))
    · trivial
  | globalGet | globalSet | branch => contradiction
  | call f =>
    change f < 6 at h
    simpa only [CoreBytes.step, CoreBytes.invoke, h, ↓reduceIte, bind_pure] using stableImport s f
  | simple opcode =>
    simp only [CoreBytes.step, CoreBytes.scalar]
    split
    · exact fun impossible => by contradiction
    · exact stableDivide s true
    · exact stableDivide s false
    · exact stableBind (fun _ => rfl)

end Bridge
