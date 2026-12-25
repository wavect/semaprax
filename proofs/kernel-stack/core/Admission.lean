/- The checker descends through syntax, never through an invoked body.
   The table pass checks every body once, including unreachable ones. -/
namespace Bridge
open Kernel0 KernelStack CoreBytes

local instance fitsDec (n : Int) : Decidable (fits n) :=
  inferInstanceAs (Decidable (i64Min ≤ n ∧ n ≤ i64Max))

local instance boolEqDec (op : CmpOp) : Decidable (BoolEquality op) := by
  cases op <;> unfold BoolEquality <;> infer_instance

private def acceptWhen (p : Prop) [Decidable p] (x : α) : Option α :=
  if p then some x else none

private theorem accepted {p : Prop} [Decidable p] {x y : α} :
    acceptWhen p x = some y ↔ p ∧ x = y := by
  by_cases h : p <;> simp [acceptWhen, h]

mutual
def typeOfExpr (P : Program) (Γ : List Ty) : Expr → Option Ty
  | .intLit x => acceptWhen (fits x) .int
  | .boolLit _ => some .bool
  | .var i => Γ[i]?
  | .arith _ a b => acceptWhen (typeOfExpr P Γ a = some .int ∧ typeOfExpr P Γ b = some .int) .int
  | .cmp op a b =>
      let left := typeOfExpr P Γ a
      let right := typeOfExpr P Γ b
      acceptWhen ((left = some .int ∧ right = some .int) ∨
        (BoolEquality op ∧ left = some .bool ∧ right = some .bool)) .bool
  | .neg a => acceptWhen (typeOfExpr P Γ a = some .int) .int
  | .not a => acceptWhen (typeOfExpr P Γ a = some .bool) .bool
  | .and a b | .or a b => acceptWhen
      (typeOfExpr P Γ a = some .bool ∧ typeOfExpr P Γ b = some .bool) .bool
  | .ite c a b =>
      (typeOfExpr P Γ a).bind fun t =>
        acceptWhen (typeOfExpr P Γ c = some .bool ∧ typeOfExpr P Γ b = some t) t
  | .letIn a b => (typeOfExpr P Γ a).bind fun t => typeOfExpr P (t :: Γ) b
  | .call f args => P[f]?.bind fun fd =>
      acceptWhen (typesOfArgs P Γ args = some fd.params) fd.ret
def typesOfArgs (P : Program) (Γ : List Ty) : List Expr → Option (List Ty)
  | [] => some []
  | a :: rest => (typeOfExpr P Γ a).bind fun t =>
      (typesOfArgs P Γ rest).bind fun ts => some (t :: ts)
end

mutual
theorem typeOfExpr_iff (P : Program) (Γ : List Ty) :
    ∀ (e : Expr) (t : Ty), typeOfExpr P Γ e = some t ↔ HasType P Γ e t ∧ Sized e
  | .intLit x, t => by
    rw [typeOfExpr, accepted, Sized]
    constructor
    · rintro ⟨fit, rfl⟩; exact ⟨.intLit, fit⟩
    · rintro ⟨h, fit⟩; cases h; exact ⟨fit, rfl⟩
  | .boolLit b, t => by
    rw [typeOfExpr, Option.some.injEq, Sized]
    constructor
    · rintro rfl; exact ⟨.boolLit, trivial⟩
    · rintro ⟨h,_⟩; cases h; rfl
  | .var j, t => by
    rw [typeOfExpr, Sized]
    constructor
    · exact fun h => ⟨.var h, trivial⟩
    · rintro ⟨h,_⟩; cases h with | var read => exact read
  | .arith op a b, t => by
    rw [typeOfExpr, accepted, typeOfExpr_iff P Γ a, typeOfExpr_iff P Γ b, Sized]
    constructor
    · rintro ⟨⟨⟨x, hx⟩, y, hy⟩, rfl⟩; exact ⟨.arith x y, hx, hy⟩
    · rintro ⟨h, hx, hy⟩
      cases h with | arith x y => exact ⟨⟨⟨x, hx⟩, y, hy⟩, rfl⟩
  | .cmp op a b, t => by
    simp only [typeOfExpr, accepted, typeOfExpr_iff P Γ a, typeOfExpr_iff P Γ b, Sized]
    constructor
    · rintro ⟨h, rfl⟩
      rcases h with ⟨⟨x,hx⟩,y,hy⟩ | ⟨eq,⟨x,hx⟩,y,hy⟩
      · exact ⟨.cmpInt x y,hx,hy⟩
      · exact ⟨.cmpBool eq x y,hx,hy⟩
    · rintro ⟨h,hx,hy⟩
      cases h with
      | cmpInt x y => exact ⟨.inl ⟨⟨x,hx⟩,y,hy⟩,rfl⟩
      | cmpBool eq x y => exact ⟨.inr ⟨eq,⟨x,hx⟩,y,hy⟩,rfl⟩
  | .neg a, t => by
    rw [typeOfExpr, accepted, typeOfExpr_iff P Γ a, Sized]
    constructor
    · rintro ⟨⟨x,hx⟩,rfl⟩; exact ⟨.neg x,hx⟩
    · rintro ⟨h,hx⟩; cases h with | neg x => exact ⟨⟨x,hx⟩,rfl⟩
  | .not a, t => by
    rw [typeOfExpr, accepted, typeOfExpr_iff P Γ a, Sized]
    constructor
    · rintro ⟨⟨x,hx⟩,rfl⟩; exact ⟨.not x,hx⟩
    · rintro ⟨h,hx⟩; cases h with | not x => exact ⟨⟨x,hx⟩,rfl⟩
  | .and a b, t => by
    rw [typeOfExpr, accepted, typeOfExpr_iff P Γ a, typeOfExpr_iff P Γ b, Sized]
    constructor
    · rintro ⟨⟨⟨x,hx⟩,y,hy⟩,rfl⟩; exact ⟨.and x y,hx,hy⟩
    · rintro ⟨h,hx,hy⟩
      cases h with | and x y => exact ⟨⟨⟨x,hx⟩,y,hy⟩,rfl⟩
  | .or a b, t => by
    rw [typeOfExpr, accepted, typeOfExpr_iff P Γ a, typeOfExpr_iff P Γ b, Sized]
    constructor
    · rintro ⟨⟨⟨x,hx⟩,y,hy⟩,rfl⟩; exact ⟨.or x y,hx,hy⟩
    · rintro ⟨h,hx,hy⟩
      cases h with | or x y => exact ⟨⟨⟨x,hx⟩,y,hy⟩,rfl⟩
  | .ite c a b, t => by
    simp only [typeOfExpr, Option.bind_eq_some_iff, accepted, typeOfExpr_iff P Γ c,
      typeOfExpr_iff P Γ a, typeOfExpr_iff P Γ b, Sized]
    constructor
    · rintro ⟨_,⟨x,hx⟩,⟨⟨test,ht⟩,y,hy⟩,rfl⟩
      exact ⟨.ite test x y,ht,hx,hy⟩
    · rintro ⟨h,ht,hx,hy⟩
      cases h with | ite test x y => exact ⟨_,⟨x,hx⟩,⟨⟨test,ht⟩,y,hy⟩,rfl⟩
  | .letIn a b, t => by
    simp only [typeOfExpr, Option.bind_eq_some_iff, typeOfExpr_iff P Γ a, Sized]
    constructor
    · rintro ⟨s,⟨x,hx⟩,rest⟩
      obtain ⟨y,hy⟩ := (typeOfExpr_iff P (s :: Γ) b t).mp rest
      exact ⟨.letIn x y,hx,hy⟩
    · rintro ⟨h,hx,hy⟩
      cases h with
      | letIn x y => exact ⟨_,⟨x,hx⟩,(typeOfExpr_iff P (_ :: Γ) b t).mpr ⟨y,hy⟩⟩
  | .call f args, t => by
    simp only [typeOfExpr, Option.bind_eq_some_iff, accepted, typesOfArgs_iff P Γ args, Sized]
    constructor
    · rintro ⟨_,lookup,⟨xs,sized⟩,rfl⟩; exact ⟨.call lookup xs,sized⟩
    · rintro ⟨h,sized⟩
      cases h with | call lookup xs => exact ⟨_,lookup,⟨xs,sized⟩,rfl⟩

theorem typesOfArgs_iff (P : Program) (Γ : List Ty) :
    ∀ (es : List Expr) (ts : List Ty), typesOfArgs P Γ es = some ts ↔ ArgsHaveTypes P Γ es ts ∧ SizedArgs es
  | [], ts => by
    rw [typesOfArgs, Option.some.injEq, SizedArgs]
    constructor
    · rintro rfl; exact ⟨.nil,trivial⟩
    · rintro ⟨h,_⟩; cases h; rfl
  | a :: rest, ts => by
    simp only [typesOfArgs, Option.bind_eq_some_iff, Option.some.injEq, typeOfExpr_iff P Γ a,
      typesOfArgs_iff P Γ rest, SizedArgs]
    constructor
    · rintro ⟨_,⟨x,hx⟩,_,⟨xs,hxs⟩,rfl⟩; exact ⟨.cons x xs,hx,hxs⟩
    · rintro ⟨h,hx,hxs⟩
      cases h with | cons x xs => exact ⟨_,⟨x,hx⟩,_,⟨xs,hxs⟩,rfl⟩
end

local instance (P : Prog) (Γ : List Ty) (qs : List Expr) :
    Decidable (∀ q ∈ qs, typeOfExpr (kernel P) Γ q = some .bool) := List.decidableBAll ..

def accepts (P : Prog) (fd : Fun) : Bool :=
  decide (∀ q ∈ fd.requires, typeOfExpr (kernel P) fd.params q = some .bool) &&
    decide (typeOfExpr (kernel P) fd.params fd.body = some fd.ret) &&
    decide (∀ q ∈ fd.ensures, typeOfExpr (kernel P) (fd.ret :: fd.params) q = some .bool)

theorem accepts_iff {P : Prog} {fd : Fun} : accepts P fd = true ↔ Accepted P fd := by
  simp only [accepts, Bool.and_eq_true, decide_eq_true_eq, typeOfExpr_iff]
  exact ⟨fun ⟨⟨a, b⟩, c⟩ => ⟨a, b, c⟩, fun ⟨a, b, c⟩ => ⟨⟨a, b⟩, c⟩⟩

def admit (P : Prog) (main : Nat) : Bool :=
  P.all (accepts P) &&
    match P[main]? with
    | none => false
    | some fd => decide (fd.params = [] ∧ fd.ret = .int)

theorem admit_iff {P : Prog} {main : Nat} :
    admit P main = true ↔ Admitted P ∧ Entry P main := by
  simp only [admit, Bool.and_eq_true, List.all_eq_true, accepts_iff]
  constructor
  · rintro ⟨all, root⟩
    refine ⟨fun i fd h => all fd (List.mem_of_getElem? h), ?_⟩
    split at root
    · contradiction
    · rename_i fd lookup
      exact ⟨fd,lookup,of_decide_eq_true root⟩
  · rintro ⟨ok,fd,lookup,params,ret⟩
    refine ⟨?_,?_⟩
    · intro fn mem
      obtain ⟨i,h⟩ := List.mem_iff_getElem?.mp mem
      exact ok i fn h
    · rw [lookup]
      exact decide_eq_true ⟨params,ret⟩

-- Both signed endpoints, a forward call, ordered arguments, a let-bound
-- value and a caller parameter shifted beneath the innermost binder.
example : admit [
    ⟨[], .int, .call 1 [.boolLit false, .intLit (-9223372036854775808)], [], []⟩,
    ⟨[.bool,.int], .int, .letIn (.cmp .eq (.var 0) (.boolLit true))
      (.ite (.var 0) (.intLit 9223372036854775807) (.var 2)), [], []⟩] 0 = true := by decide
-- Admissibility is independent of termination and permits recursion.
example : admit [⟨[], .int, .call 0 [], [], []⟩] 0 = true := by decide
example : admit [⟨[], .int, .ite (.boolLit true) (.intLit 1)
    (.intLit 9223372036854775808), [], []⟩] 0 = false := by decide
example : admit [⟨[], .int, .intLit 1, [], []⟩, ⟨[], .int, .intLit (-9223372036854775809), [], []⟩]
    0 = false := by decide
example : admit [⟨[], .int, .ite (.boolLit true) (.intLit 1) (.boolLit true), [], []⟩]
    0 = false := by decide
example : admit [⟨[], .int, .intLit 1, [], []⟩,
    ⟨[], .bool, .and (.boolLit false) (.cmp .lt (.boolLit true) (.boolLit false)), [], []⟩]
    0 = false := by decide
example : admit [⟨[], .int, .call 1 [], [], []⟩] 0 = false := by decide
example : admit [⟨[], .int, .call 1 [.intLit 1, .boolLit true], [], []⟩,
    ⟨[.bool,.int], .int, .var 1, [], []⟩] 0 = false := by decide
example : admit [⟨[], .int, .letIn (.var 0) (.var 0), [], []⟩] 0 = false := by decide
example : admit [⟨[.int], .int, .var 0, [], []⟩] 0 = false := by decide
example : admit [⟨[], .bool, .boolLit true, [], []⟩] 0 = false := by decide
-- A clause must be a Boolean. Only `ensures` has the result, at index zero.
example : admit [⟨[], .int, .intLit 1, [.boolLit true], [.cmp .eq (.var 0) (.intLit 1)]⟩] 0 =
    true := by decide
example : admit [⟨[], .int, .intLit 1, [.cmp .eq (.var 0) (.intLit 1)], []⟩] 0 = false := by decide
example : admit [⟨[], .int, .intLit 1, [], [.intLit 1]⟩] 0 = false := by decide
example : admit [⟨[], .int, .intLit 1, [], []⟩] 1 = false := by decide

end Bridge
