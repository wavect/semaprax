namespace CoreBytes.StackProof
open Bridge Bridge.Build Kernel0

theorem Above.append {arity l r} :
    Above arity (l ++ r) ↔ Above arity l ∧ Above arity r := by
  induction l with
  | nil => simp [Above]
  | cons op l ih => cases op <;> simp only [List.cons_append, Above, ih, and_assoc]

theorem aboveArith {arity : Nat} (way : Way) (op : ArithOp)
    (room : ∀ k, way = some k → arity < k) : Above arity (arithCode way op) := by
  cases way with
  | none => simp [arithCode, Above]
  | some k =>
    have a := room k rfl
    have b : arity < k + 1 := by omega
    have c : arity < k + 2 := by omega
    cases op <;> simp [arithCode, binaryCode, blockCode, blockCode.divideTest, storeCode, signCode,
      smallCode, nearZeroCode, hostIf, Above, a, b, c]

theorem aboveNeg {arity : Nat} (way : Way)
    (room : ∀ k, way = some k → arity < k) : Above arity (negCode way) := by
  cases way with
  | none => simp [negCode, Above]
  | some k => simp [negCode, negateCode, negateTest, Above, room k rfl]

-- The cursor starts beyond the reserved result. A let stores only at the
-- next free slot, after allocating the slots for its initializer.
mutual
theorem aboveLower (way : Way) (P : Program) (Γ : Context) (arity n : Nat) (e : Expr)
    (h : arity < n) (room : ∀ k, way = some k → arity < k) : Above arity (lower way P Γ n e).ops := by
  cases e with
  | intLit | boolLit | var => simp [lower, Above]
  | neg a =>
    simp only [lower, Above.append]
    exact ⟨aboveLower way P Γ arity n a h room, aboveNeg way room⟩
  | not a =>
    simpa only [lower, Above.append, Above, and_true] using aboveLower way P Γ arity n a h room
  | arith op a b =>
    simp only [lower, Above.append]
    exact ⟨aboveLower way P Γ arity n a h room, aboveLower way P Γ arity _ b (by omega) room,
      aboveArith way op room⟩
  | cmp _ a b | and a b | or a b =>
    simp only [lower, Above.append, Above, and_true, true_and]
    exact ⟨aboveLower way P Γ arity n a h room, aboveLower way P Γ arity _ b (by omega) room⟩
  | ite c a b =>
    simp only [lower, Above.append, Above, and_true]
    exact ⟨aboveLower way P Γ arity n c h room, aboveLower way P Γ arity _ a (by omega) room,
      aboveLower way P Γ arity _ b (by omega) room⟩
  | letIn a b =>
    simp only [lower, Above.append, Above]
    exact ⟨aboveLower way P Γ arity n a h room, by omega, aboveLower way P _ arity _ b (by omega) room⟩
  | call _ args =>
    simpa only [lower, Above.append, Above, and_true] using aboveArgs way P Γ arity n args h room

theorem aboveArgs (way : Way) (P : Program) (Γ : Context) (arity n : Nat) (args : List Expr)
    (h : arity < n) (room : ∀ k, way = some k → arity < k) : Above arity (lowerArgs way P Γ n args).ops := by
  cases args with
  | nil => simp [lowerArgs, Above]
  | cons a rest =>
    simp only [lowerArgs, Above.append]
    exact ⟨aboveLower way P Γ arity n a h room, aboveArgs way P Γ arity _ rest (by omega) room⟩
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
