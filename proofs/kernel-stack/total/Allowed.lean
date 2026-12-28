namespace CoreBytes.StackProof
open Kernel0 KernelStack Bridge Bridge.Build CoreBytes.Codec

variable {inline : Bool}

private theorem joinAllowed {l r : List Op} :
    Allowed (l ++ r) ↔ Allowed l ∧ Allowed r := by
  induction l with
  | nil => simp [Allowed]
  | cons op l ih =>
    cases op with
    | branch ty => cases ty <;> simp only [List.cons_append, Allowed, ih, and_assoc]
    | _ => simp only [List.cons_append, Allowed, ih, and_assoc]

private theorem indexBound {α} {xs : List α} {i : Nat} {x}
    (h : xs[i]? = some x) : i < xs.length := by
  obtain ⟨bound, _⟩ := List.getElem?_eq_some_iff.mp h
  exact bound

private theorem scratchBound {slots Γ} {way : Way}
    (room : ∀ k, way = some k → Scratch slots Γ k) (bound : slots.length < 4294967296)
    (k : Nat) (eq : way = some k) : k + 2 < 4294967296 :=
  Nat.lt_trans (indexBound (room k eq (k+2) (by omega) (by omega)).1) bound

private theorem arithAllowed (way : Way) (op : ArithOp)
    (room : ∀ k, way = some k → k + 2 < 4294967296) : Allowed (arithCode way op) := by
  cases way with
  | none => cases op <;> simp only [arithCode, Allowed, and_true] <;> rfl
  | some k =>
    have c := room k rfl
    have a : k < 4294967296 := by omega
    have b : k + 1 < 4294967296 := by omega
    cases op <;> simp [arithCode, binaryCode, blockCode, blockCode.divideTest, storeCode, signCode,
      smallCode, nearZeroCode, hostIf, binarySlot, Allowed, atom, lane, CoreBytes.Codec.small,
      a, b, c]

private theorem negAllowed (way : Way)
    (room : ∀ k, way = some k → k + 2 < 4294967296) : Allowed (negCode way) := by
  cases way with
  | none => simp only [negCode, Allowed, and_true]; rfl
  | some k =>
    have c := room k rfl
    have a : k < 4294967296 := by omega
    simp [negCode, negateCode, negateTest, Allowed, atom, lane, CoreBytes.Codec.small, a]

-- Layout supplies signed literal bounds and call targets. Access propagates
-- the slot types through each let, including both arms of skipped branches.
theorem payloadAllowed {P slots Γ e t ops} (h : Layout P slots Γ e t ops)
    (small : 7 + P.length < 4294967296) (bound : slots.length < 4294967296)
    (phase a : Nat) : Access phase a slots Γ → Above a ops → Allowed ops := by
  induction h using Layout.rec
      (motive_2 := fun ctx _ _ code _ => Access phase a slots ctx → Above a code → Allowed code) with
  | num x fit =>
    intro _ _
    have range : -9223372036854775808 ≤ x ∧ x < 9223372036854775808 := by
      change -9223372036854775808 ≤ x ∧ x ≤ 9223372036854775807 at fit
      omega
    simp [Allowed, atom, range]
  | flag b =>
    intro _ _
    cases b <;> simp only [Allowed, and_true] <;> rfl
  | @read _ _ i _ atIndex =>
    intro access _
    have ok : i < 4294967296 := Nat.lt_trans (indexBound (access _ _ _ atIndex).2) bound
    simp [Allowed, atom, ok]
  | bin op way room _ _ l r =>
    intro access above
    simp only [joinAllowed]
    simp only [Above.append] at above
    exact ⟨l access above.1, r access above.2.1, arithAllowed way op (scratchBound room bound)⟩
  | @cmp _ _ _ ty _ _ op _ _ _ l r =>
    intro access above
    simp only [joinAllowed]
    simp only [Above.append] at above
    exact ⟨l access above.1, r access above.2.1,
      by cases ty <;> cases op <;> simp only [Allowed, and_true] <;> rfl⟩
  | neg way room _ ih =>
    intro access above
    exact joinAllowed.mpr ⟨ih access (Above.append.mp above).1,
      negAllowed way (scratchBound room bound)⟩
  | flip _ ih =>
    intro access above
    simp only [joinAllowed, Allowed, and_true]
    exact ⟨ih access (Above.append.mp above).1, rfl⟩
  | conj _ _ l r =>
    intro access above
    simp only [Above.append, Above] at above
    simp only [joinAllowed, Allowed, and_true]
    exact ⟨l access above.1, rfl, r access above.2.1, rfl⟩
  | disj _ _ l r =>
    intro access above
    simp only [Above.append, Above] at above
    simp only [joinAllowed, Allowed, and_true]
    exact ⟨l access above.1, rfl, rfl, r access above.2.2.1⟩
  | @cond _ _ _ _ ty _ _ _ _ _ _ test l r =>
    intro access above
    simp only [Above.append, Above] at above
    simp only [joinAllowed, Allowed, and_true]
    exact ⟨test access above.1, by cases ty <;> rfl,
      l access above.2.1, r access above.2.2.1⟩
  | bind i site _ _ _ first body =>
    intro access above
    simp only [Above.append, Above] at above
    have ok := Nat.lt_trans (indexBound site) bound
    simp only [joinAllowed, Allowed]
    exact ⟨first access above.1, by simp [atom, ok],
      body (push access above.2.1 site) above.2.2⟩
  | @call _ f _ _ _ found _ args =>
    intro access above
    have ok := Nat.lt_trans (Nat.add_lt_add_left (indexBound found) 7) small
    exact joinAllowed.mpr ⟨args access (Above.append.mp above).1, by simp [Allowed, atom, ok]⟩
  | nil => simp [Allowed]
  | cons _ _ item items =>
    rename_i access above
    obtain ⟨one, two⟩ := Above.append.mp above
    exact joinAllowed.mpr ⟨item access one, items access two⟩

private theorem demandsAllowed {P slots Γ clause qs ops} (h : Demands P slots Γ clause qs ops)
    (known : clause = 1 ∨ clause = 2) (small : 7 + P.length < 4294967296)
    (bound : slots.length < 4294967296) (a : Nat) (access : Access clause a slots Γ)
    (above : Above a ops) : Allowed ops := by
  induction h with
  | nil => simp [Allowed]
  | cons x _ ih =>
    simp only [Above.append] at above
    simp only [joinAllowed]
    exact ⟨payloadAllowed x small bound clause a access above.1,
      by rcases known with rfl | rfl <;> simp [demandCode, Allowed, atom, CoreBytes.Codec.small],
      ih above.2.2⟩

private theorem framedAllowed {arity : Nat} {ops checks : List Op}
    (ok : arity < 4294967296) (allowed : Allowed ops) (later : Allowed checks) :
    Allowed (framedCode arity ops checks) := by
  simp only [framedCode, enclosed, joinAllowed]
  simp [allowed, later, enter, leave, Allowed, atom, CoreBytes.Codec.small, ok]

theorem allAllowed {P main} (ok : Bridge.admit P main = true)
    (small : 7 + P.length < 4294967296)
    (slots : ∀ f ∈ (Bridge.Build.image P main inline).funcs,
      f.params.length + f.locals.length < 4294967296) :
    ∀ f ∈ (Bridge.Build.image P main inline).funcs, Allowed f.code := by
  obtain ⟨typed, entry⟩ := admit_iff.mp ok
  intro f member
  have bound := slots f member
  change f ∈ P.map (function P · inline) ++ [lastFunc main] at member
  rcases List.mem_append.mp member with ordinary | wrapper
  · obtain ⟨fd, mem, rfl⟩ := List.mem_map.mp ordinary
    obtain ⟨i, index⟩ := List.mem_iff_getElem?.mp mem
    let extra := (body P fd inline).extra
    let a := fd.params.length
    have parts := bodyLayout (inline := inline) typed index
    have room : ((fd.params ++ fd.ret :: extra).map tag).length < 4294967296 := by
      rw [List.map_append, List.length_append]
      exact bound
    obtain ⟨above, later⟩ := aboveParts P fd inline
    have low := Above.append.mp above
    have access := initialAccess 1 fd.params (fd.ret :: extra)
    have size : a < 4294967296 := by
      simp only [List.length_map, List.length_append] at room
      omega
    exact framedAllowed size
      (joinAllowed.mpr ⟨demandsAllowed parts.requires (.inl rfl) small room a access low.1,
        payloadAllowed parts.body small room 1 a access low.2⟩)
      (demandsAllowed parts.ensures (.inr rfl) small room a (resultAccess fd extra) later)
  · obtain rfl := List.mem_singleton.mp wrapper
    obtain ⟨fd, index, _, _⟩ := entry
    have ok := Nat.lt_trans (Nat.add_lt_add_left (indexBound index) 7) small
    simp [lastFunc, Allowed, atom, ok]

example : ¬ Allowed [.branch (some 126) [.c64 0] [.get 4294967296]] := by
  simp [Allowed, atom]

example : ¬ Allowed [.call 4294967296] := by simp [Allowed, atom]

example : ¬ Allowed [.c64 (-9223372036854775809)] := by simp [Allowed, atom]

end CoreBytes.StackProof
