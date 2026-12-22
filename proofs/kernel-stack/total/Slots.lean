namespace CoreBytes.StackProof
open Bridge Bridge.Build Kernel0

theorem Above.append {arity l r} :
    Above arity (l ++ r) ↔ Above arity l ∧ Above arity r := by
  induction l with
  | nil => simp [Above]
  | cons op l ih => cases op <;> simp only [List.cons_append, Above, ih, and_assoc]

-- The cursor starts beyond the reserved result. A let stores only at the
-- next free slot, after allocating the slots for its initializer.
mutual
theorem aboveLower (P : Program) (Γ : Context) (arity n : Nat) (e : Expr)
    (h : arity < n) : Above arity (lower P Γ n e).ops := by
  cases e with
  | intLit | boolLit | var => simp [lower, Above]
  | neg a | not a =>
    simpa only [lower, Above.append, Above, and_true] using aboveLower P Γ arity n a h
  | arith _ a b | cmp _ a b | and a b | or a b =>
    simp only [lower, Above.append, Above, and_true, true_and]
    exact ⟨aboveLower P Γ arity n a h, aboveLower P Γ arity _ b (by omega)⟩
  | ite c a b =>
    simp only [lower, Above.append, Above, and_true]
    exact ⟨aboveLower P Γ arity n c h, aboveLower P Γ arity _ a (by omega),
      aboveLower P Γ arity _ b (by omega)⟩
  | letIn a b =>
    simp only [lower, Above.append, Above]
    exact ⟨aboveLower P Γ arity n a h, by omega, aboveLower P _ arity _ b (by omega)⟩
  | call _ args =>
    simpa only [lower, Above.append, Above, and_true] using aboveArgs P Γ arity n args h

theorem aboveArgs (P : Program) (Γ : Context) (arity n : Nat) (args : List Expr)
    (h : arity < n) : Above arity (lowerArgs P Γ n args).ops := by
  cases args with
  | nil => simp [lowerArgs, Above]
  | cons a rest =>
    simp only [lowerArgs, Above.append]
    exact ⟨aboveLower P Γ arity n a h, aboveArgs P Γ arity _ rest (by omega)⟩
end

def Access (arity : Nat) (slots : List Nat) (Γ : Context) : Prop :=
  ∀ (j i : Nat) (ty : Ty), Γ[j]? = some (i,ty) → i ≠ arity ∧ slots[i]? = some (tag ty)

theorem initialAccess (ts rest : List Ty) :
    Access ts.length ((ts ++ rest).map tag) (paramCtx ts) := by
  intro j i ty atIndex
  rw [paramCtx, List.getElem?_map, List.getElem?_zipIdx, Nat.zero_add] at atIndex
  cases lookup : ts[j]? with
  | none => simp [lookup] at atIndex
  | some t =>
    rw [lookup, Option.map_some, Option.map_some] at atIndex
    cases Option.some.inj atIndex
    obtain ⟨bound, _⟩ := List.getElem?_eq_some_iff.mp lookup
    exact ⟨Nat.ne_of_lt bound, by rw [List.getElem?_map, List.getElem?_append_left bound,
      lookup, Option.map_some]⟩

-- A skipped write is still illegal, even if the other branch is clean.
example : ¬ Above 2 [.branch (some 126) [.setLocal 3] [.setLocal 2]] := by
  simp [Above]

example : ¬ Above 2 [.setLocal 1] := by simp [Above]

example : ¬ Access 1 [126,126] [(1,.int)] := by
  intro bad
  exact (bad 0 1 .int rfl).1 rfl

example : ¬ Access 1 [127,126] [(0,.int)] := by
  intro bad
  cases (bad 0 0 .int rfl).2

end CoreBytes.StackProof
