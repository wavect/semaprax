/- Append after Kernel0.lean. Closing a let body under its outer bindings
   and then contracting the let agrees with closing under the extended
   environment. All substitutions here are Kernel-0's own definitions. -/
namespace KernelStack
open Kernel0

private theorem subst_value (base : Nat) (v : Expr) {x : Expr} (hx : IsValue x) :
    substEnvAt base [v] x = x := by
  cases hx <;> simp only [substEnvAt]

private theorem subst_cons_var (base : Nat) (v : Expr) (vs : List Expr)
    (h : ∀ x ∈ vs, IsValue x) (i : Nat) :
    substEnvAt base [v] (substEnvAt (base + 1) vs (.var i)) =
      substEnvAt base (v :: vs) (.var i) := by
  by_cases localVar : i < base
  · have below : i < base + 1 := by omega
    simp [substEnvAt, localVar, below]
  by_cases headVar : i = base
  · subst i
    simp [substEnvAt]
  have above : ¬ i < base + 1 := by omega
  by_cases bound : i - (base + 1) < vs.length
  · -- The same outer value occupies the successor slot in the extended environment.
    have index : i - base = i - (base + 1) + 1 := by omega
    have inside : i - (base + 1) + 1 < vs.length + 1 := by omega
    simp only [substEnvAt, localVar, above, bound, List.length_cons, index, inside,
      ↓reduceIte, ↓reduceDIte, List.getElem_cons_succ]
    exact subst_value base v (h _ (List.getElem_mem bound))
  · -- A free index descends by the size of the whole consumed environment.
    have outside : ¬ i - base < vs.length + 1 := by omega
    have hi : ¬ i - vs.length < base := by omega
    have free : ¬ i - (vs.length + base) < 0 + 1 := by omega
    simp only [substEnvAt, localVar, above, bound, List.length_cons, List.length_nil,
      outside, hi, free, ↓reduceIte, ↓reduceDIte, Nat.sub_sub]

mutual
private theorem subst_cons_expr (base : Nat) (v : Expr) (vs : List Expr)
    (h : ∀ x ∈ vs, IsValue x) : ∀ e : Expr,
    substEnvAt base [v] (substEnvAt (base + 1) vs e) = substEnvAt base (v :: vs) e
  | .intLit _ | .boolLit _ => by simp only [substEnvAt]
  | .var i => subst_cons_var base v vs h i
  | .arith _ a b | .cmp _ a b | .and a b | .or a b => by
    simp only [substEnvAt, subst_cons_expr base v vs h a, subst_cons_expr base v vs h b]
  | .neg a | .not a => by
    simp only [substEnvAt, subst_cons_expr base v vs h a]
  | .ite c a b => by
    simp only [substEnvAt, subst_cons_expr base v vs h c,
      subst_cons_expr base v vs h a, subst_cons_expr base v vs h b]
  | .letIn a b => by
    simp only [substEnvAt, subst_cons_expr base v vs h a,
      subst_cons_expr (base + 1) v vs h b]
  | .call _ args => by
    simp only [substEnvAt, subst_cons_args base v vs h args]

private theorem subst_cons_args (base : Nat) (v : Expr) (vs : List Expr)
    (h : ∀ x ∈ vs, IsValue x) : ∀ args : List Expr,
    (args.map (substEnvAt (base + 1) vs)).map (substEnvAt base [v]) =
      args.map (substEnvAt base (v :: vs))
  | [] => rfl
  | a :: args => by
    simp only [List.map_cons, subst_cons_expr base v vs h a, subst_cons_args base v vs h args]
end

theorem subst_cons (base : Nat) (v : Expr) (vs : List Expr) (h : ∀ x ∈ vs, IsValue x)
    (e : Expr) :
    substAt base v (substEnvAt (base + 1) vs e) = substEnvAt base (v :: vs) e :=
  subst_cons_expr base v vs h e

/-- Only the active argument moves. In particular no step is charged for
    descending into the argument or returning to its parent call. -/
theorem call_lift {P : Program} {f : Nat} {vs es : List Expr} {e out : Expr} {n : Nat}
    (hv : ∀ v ∈ vs, IsValue v) (s : Steps P e out n) :
    Steps P (.call f (vs ++ e :: es)) (.call f (vs ++ out :: es)) n := by
  induction s with
  | refl => exact .refl _
  | cons step _ ih => exact .cons (.callArgs hv step) ih

theorem call_fault {f : Nat} {vs es : List Expr} {e : Expr}
    (hv : ∀ v ∈ vs, IsValue v) (h : FaultRedex e) :
    FaultRedex (.call f (vs ++ e :: es)) :=
  .callArgs hv h

-- A nested binder keeps its own slot while the two outer slots close.
example :
    substAt 0 (.intLit 7) (substEnvAt 1 [.intLit 42]
      (.letIn (.var 0) (.call 0 [.var 2, .var 1, .var 0]))) =
      .letIn (.intLit 7) (.call 0 [.intLit 42, .intLit 7, .var 0]) := by
  rw [subst_cons 0 _ _ (by simp [IsValue.intLit])]
  simp [substEnvAt]

private def second : Program := [⟨[.int, .int, .int], .int, .var 1⟩]

example : Steps second
    (.call 0 [.intLit 7, .neg (.neg (.intLit 42)), .neg (.intLit 5)])
    (.call 0 [.intLit 7, .intLit 42, .neg (.intLit 5)]) 2 := by
  have path : Steps second (.neg (.neg (.intLit 42))) (.intLit 42) 2 :=
    .cons (.negStep (.negVal (m := -42) rfl)) (.cons (.negVal rfl) (.refl _))
  exact call_lift (vs := [.intLit 7]) (es := [.neg (.intLit 5)])
    (by simp [IsValue.intLit]) path

example : FaultRedex
    (.call 0 [.intLit 7, .arith .div (.intLit 1) (.intLit 0), .neg (.intLit i64Min)]) :=
  call_fault (vs := [.intLit 7]) (es := [.neg (.intLit i64Min)])
    (e := .arith .div (.intLit 1) (.intLit 0)) (by simp [IsValue.intLit]) (.arithBase rfl)

#print axioms subst_cons
#print axioms call_lift
#print axioms call_fault
end KernelStack
