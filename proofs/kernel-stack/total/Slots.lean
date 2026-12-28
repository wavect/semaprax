namespace CoreBytes.StackProof
open Kernel0 KernelStack Bridge Bridge.Build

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
theorem aboveLower (way : Way) (P : Prog) (Γ : Context) (arity n : Nat) (e : Expr)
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

theorem aboveArgs (way : Way) (P : Prog) (Γ : Context) (arity n : Nat) (args : List Expr)
    (h : arity < n) (room : ∀ k, way = some k → arity < k) : Above arity (lowerArgs way P Γ n args).ops := by
  cases args with
  | nil => simp [lowerArgs, Above]
  | cons a rest =>
    simp only [lowerArgs, Above.append]
    exact ⟨aboveLower way P Γ arity n a h room, aboveArgs way P Γ arity _ rest (by omega) room⟩
end

theorem aboveDemands (way : Way) (P : Prog) (Γ : Context) (arity n clause : Nat) (qs : List Expr)
    (h : arity < n) (room : ∀ k, way = some k → arity < k) :
    Above arity (lowerDemands way P Γ n clause qs).ops := by
  induction qs generalizing n with
  | nil => simp [lowerDemands, Above]
  | cons q qs ih =>
    simp only [lowerDemands, Above.append]
    exact ⟨aboveLower way P Γ arity n q h room, by simp [demandCode, Above], ih _ (by omega)⟩

theorem aboveParts (P : Prog) (fd : Fun) (inline : Bool) :
    Above fd.params.length ((body P fd inline).requires ++ (body P fd inline).body) ∧
      Above fd.params.length (body P fd inline).ensures := by
  have room : ∀ k, way P inline fd = some k → fd.params.length < k := fun _ => wayAbove
  exact ⟨Above.append.mpr ⟨aboveDemands _ P _ _ _ 1 _ (by omega) room,
    aboveLower _ P _ _ _ _ (by omega) room⟩, aboveDemands _ P _ _ _ 2 _ (by omega) room⟩

-- Phase 2 is the code after the write of the result slot, which can read it.
def Access (phase arity : Nat) (slots : List Nat) (Γ : Context) : Prop :=
  ∀ (j i : Nat) (ty : Ty), Γ[j]? = some (i,ty) →
    (phase = 2 ∨ i ≠ arity) ∧ slots[i]? = some (tag ty)

theorem initialAccess (phase : Nat) (ts rest : List Ty) :
    Access phase ts.length ((ts ++ rest).map tag) (paramCtx ts) := by
  intro j i ty atIndex
  rw [paramCtx, List.getElem?_map, List.getElem?_zipIdx, Nat.zero_add] at atIndex
  cases lookup : ts[j]? with
  | none => simp [lookup] at atIndex
  | some t =>
    rw [lookup, Option.map_some, Option.map_some] at atIndex
    cases Option.some.inj atIndex
    obtain ⟨bound, _⟩ := List.getElem?_eq_some_iff.mp lookup
    exact ⟨.inr (Nat.ne_of_lt bound), by rw [List.getElem?_map, List.getElem?_append_left bound,
      lookup, Option.map_some]⟩

theorem resultAccess (fd : Fun) (rest : List Ty) :
    Access 2 fd.params.length ((fd.params ++ fd.ret :: rest).map tag) (resultCtx fd) := by
  rintro (_|j) i ty atIndex
  · cases Option.some.inj atIndex
    exact ⟨.inl rfl, by simp⟩
  · exact initialAccess 2 fd.params (fd.ret :: rest) j i ty atIndex

-- A skipped write is still illegal, even if the other branch is clean.
example : ¬ Above 2 [.branch (some 126) [.setLocal 3] [.setLocal 2]] := by
  simp [Above]

example : ¬ Above 2 [.setLocal 1] := by simp [Above]

example : ¬ Access 1 1 [126,126] [(1,.int)] := by
  intro bad
  exact absurd (bad 0 1 .int rfl).1 (by decide)

example : ¬ Access 1 1 [127,126] [(0,.int)] := by
  intro bad
  cases (bad 0 0 .int rfl).2

end CoreBytes.StackProof
