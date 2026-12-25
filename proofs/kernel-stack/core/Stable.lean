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

-- The same import refuses a deep call, but with its own code.
theorem stableDemand (m : Image) (room : Nat) {clause : Nat} (known : clause = 1 ∨ clause = 2) :
    Stable m (demandCode clause) room := by
  refine (stableBasic m room (.simple 69) trivial).append (b := [.branch none _ []]) ⟨2, ?_⟩
  intro n hn s _
  obtain ⟨k, rfl⟩ : ∃ k, n = k + 2 := ⟨n-2, by omega⟩
  change StableEnd s.depth (CoreBytes.branch (CoreBytes.execute m (k+1)) none _ [] s)
  unfold CoreBytes.branch
  split
  · split
    · rfl
    · rcases known with rfl | rfl <;> exact fun impossible => by contradiction
  · trivial

-- Straight code and flag or value blocks, without a call of a module function.
def calm : List Op → Bool
  | [] => true
  | .branch (some _) a b :: ops => calm a && calm b && calm ops
  | .c32 _ :: ops | .c64 _ :: ops | .get _ :: ops | .setLocal _ :: ops | .tee _ :: ops
  | .simple _ :: ops => calm ops
  | .call f :: ops => decide (f < 6) && calm ops
  | _ => false

theorem stableCalm (m : Image) (room : Nat) :
    ∀ ops : List Op, calm ops = true → Stable m ops room
  | [], _ => stableNil _ _
  | .branch (some _) a b :: ops, h => by
    simp only [calm, Bool.and_eq_true] at h
    exact (stableBranch _ (stableCalm m room a h.1.1) (stableCalm m room b h.1.2)).append
      (stableCalm m room ops h.2)
  | .branch none _ _ :: _, h => by simp [calm] at h
  | .globalGet :: _, h | .globalSet :: _, h => by simp [calm] at h
  | .call f :: ops, h => by
    simp only [calm, Bool.and_eq_true, decide_eq_true_eq] at h
    exact (stableBasic _ _ (.call f) h.1).append (stableCalm m room ops h.2)
  | .c32 x :: ops, h => (stableBasic _ _ (.c32 x) trivial).append
    (stableCalm m room ops (by simpa only [calm] using h))
  | .c64 x :: ops, h => (stableBasic _ _ (.c64 x) trivial).append
    (stableCalm m room ops (by simpa only [calm] using h))
  | .get i :: ops, h => (stableBasic _ _ (.get i) trivial).append
    (stableCalm m room ops (by simpa only [calm] using h))
  | .setLocal i :: ops, h => (stableBasic _ _ (.setLocal i) trivial).append
    (stableCalm m room ops (by simpa only [calm] using h))
  | .tee i :: ops, h => (stableBasic _ _ (.tee i) trivial).append
    (stableCalm m room ops (by simpa only [calm] using h))
  | .simple i :: ops, h => (stableBasic _ _ (.simple i) trivial).append
    (stableCalm m room ops (by simpa only [calm] using h))

theorem stableArith (m : Image) (room : Nat) (way : Way) (op : ArithOp) :
    Stable m (arithCode way op) room :=
  stableCalm _ _ _ (by
    cases way <;> cases op <;> simp [calm, arithCode, binaryCode, blockCode, blockCode.divideTest,
      storeCode, signCode, smallCode, nearZeroCode, hostIf, binarySlot])

theorem stableNeg (m : Image) (room : Nat) (way : Way) : Stable m (negCode way) room :=
  stableCalm _ _ _ (by
    cases way <;> simp [calm, negCode, negateCode, negateTest])

end Bridge
