/- Checked expression trees with two i64 inputs. The source projection
   instantiates both inputs before taking any Kernel-0 reduction steps. -/
namespace CheckedArith
open Kernel0

inductive Tree where
  | x
  | y
  | neg (arg : Tree)
  | bin (op : ArithOp) (left right : Tree)
deriving Repr, DecidableEq

def source : Tree → Int → Int → Expr
  | .x, x, _ => .intLit x
  | .y, _, y => .intLit y
  | .neg t, x, y => .neg (source t x y)
  | .bin op l r, x, y => .arith op (source l x y) (source r x y)

def eval : Tree → Int → Int → Except Nat Int
  | .x, x, _ => .ok x
  | .y, _, y => .ok y
  | .neg t, x, y =>
    match eval t x y with
    | .error code => .error code
    | .ok a => unary a
  | .bin op l r, x, y =>
    match eval l x y with
    | .error code => .error code
    | .ok a =>
      match eval r x y with
      | .error code => .error code
      | .ok b => binary op a b

/-- Kernel-0 leaves faults unlabelled. Record the status at the failing
    operation and propagate it through exactly the strict source contexts. -/
inductive FaultAt (code : Nat) : Expr → Prop where
  | negBase {a} (fault : evalNeg a = .none) (err : unary a = .error code) :
      FaultAt code (.neg (.intLit a))
  | arithBase {op a b} (fault : evalArith op a b = .none) (err : binary op a b = .error code) :
      FaultAt code (.arith op (.intLit a) (.intLit b))
  | negStep {e} (h : FaultAt code e) : FaultAt code (.neg e)
  | left {op l r} (h : FaultAt code l) : FaultAt code (.arith op l r)
  | right {op a r} (h : FaultAt code r) : FaultAt code (.arith op (.intLit a) r)

theorem FaultAt.redex {code e} (h : FaultAt code e) : FaultRedex e := by
  induction h with
  | negBase fault _ => exact .negBase fault
  | arithBase fault _ => exact .arithBase fault
  | negStep _ ih => exact .negStep ih
  | left _ ih => exact .arithStep1 ih
  | right _ ih => exact .arithStep2 (.intLit _) ih

def Reaches (e : Expr) : Except Nat Int → Prop
  | .ok v => (i64Min ≤ v ∧ v ≤ i64Max) ∧ ∃ n, Steps [] e (.intLit v) n
  | .error code => ∃ out n, Steps [] e out n ∧ FaultAt code out

private theorem prepend {e e' result} (step : Step [] e e') (last : Reaches e' result) :
    Reaches e result := by
  cases result with
  | ok v =>
    obtain ⟨hv, _, tail⟩ := last
    exact ⟨hv, _, .cons step tail⟩
  | error code =>
    obtain ⟨out, _, tail, fault⟩ := last
    exact ⟨out, _, .cons step tail, fault⟩

/-- Lift an operand's steps under its parent before running the continuation. -/
private theorem under (ctx : Expr → Expr)
    (liftStep : ∀ {s t}, Step [] s t → Step [] (ctx s) (ctx t))
    {s t n result} (path : Steps [] s t n) (last : Reaches (ctx t) result) :
    Reaches (ctx s) result := by
  induction path with
  | refl => exact last
  | cons head _ ih => exact prepend (liftStep head) (ih last)

theorem eval_reaches (t : Tree) (x y : Int)
    (hx : i64Min ≤ x ∧ x ≤ i64Max) (hy : i64Min ≤ y ∧ y ≤ i64Max) :
    Reaches (source t x y) (eval t x y) := by
  induction t with
  | x => exact ⟨hx, 0, .refl _⟩
  | y => exact ⟨hy, 0, .refl _⟩
  | neg t ih =>
    rw [source, eval]
    cases h : eval t x y with
    | error code =>
      rw [h] at ih
      obtain ⟨out, _, path, fault⟩ := ih
      exact under Expr.neg (fun step => .negStep step) path ⟨_, 0, .refl _, .negStep fault⟩
    | ok a =>
      rw [h] at ih
      obtain ⟨ha, _, path⟩ := ih
      apply under Expr.neg (fun step => .negStep step) path
      change Reaches _ (unary a)
      have agree := unary_agrees a ha
      cases hu : unary a with
      | error code =>
        rw [hu] at agree
        exact ⟨_, 0, .refl _, .negBase agree.symm hu⟩
      | ok v =>
        rw [hu] at agree
        exact ⟨unary_range a ha hu, 1, .cons (.negVal agree.symm) (.refl _)⟩
  | bin op l r il ir =>
    rw [source, eval]
    cases hl : eval l x y with
    | error code =>
      rw [hl] at il
      obtain ⟨out, _, path, fault⟩ := il
      exact under (fun e => .arith op e (source r x y)) (fun step => .arithStep1 step)
        path ⟨_, 0, .refl _, .left fault⟩
    | ok a =>
      rw [hl] at il
      obtain ⟨ha, _, leftPath⟩ := il
      apply under (fun e => .arith op e (source r x y)) (fun step => .arithStep1 step) leftPath
      cases hr : eval r x y with
      | error code =>
        rw [hr] at ir
        obtain ⟨out, _, path, fault⟩ := ir
        exact under (.arith op (.intLit a)) (fun step => .arithStep2 (.intLit a) step)
          path ⟨_, 0, .refl _, .right fault⟩
      | ok b =>
        rw [hr] at ir
        obtain ⟨hb, _, rightPath⟩ := ir
        apply under (.arith op (.intLit a)) (fun step => .arithStep2 (.intLit a) step) rightPath
        change Reaches _ (binary op a b)
        have agree := binary_agrees op a b ha hb
        cases hop : binary op a b with
        | error code =>
          rw [hop] at agree
          exact ⟨_, 0, .refl _, .arithBase agree.symm hop⟩
        | ok v =>
          rw [hop] at agree
          exact ⟨binary_range op a b ha hb hop, 1, .cons (.arithVal agree.symm) (.refl _)⟩

theorem eval_ok (t : Tree) (x y : Int)
    (hx : i64Min ≤ x ∧ x ≤ i64Max) (hy : i64Min ≤ y ∧ y ≤ i64Max)
    {v : Int} (ok : eval t x y = .ok v) :
    (i64Min ≤ v ∧ v ≤ i64Max) ∧ ∃ n, Steps [] (source t x y) (.intLit v) n := by
  have reached := eval_reaches t x y hx hy
  rw [ok] at reached
  exact reached

theorem eval_range (t : Tree) (x y : Int)
    (hx : i64Min ≤ x ∧ x ≤ i64Max) (hy : i64Min ≤ y ∧ y ≤ i64Max)
    {v : Int} (ok : eval t x y = .ok v) : i64Min ≤ v ∧ v ≤ i64Max :=
  (eval_ok t x y hx hy ok).1

theorem eval_fault (t : Tree) (x y : Int)
    (hx : i64Min ≤ x ∧ x ≤ i64Max) (hy : i64Min ≤ y ∧ y ≤ i64Max)
    {code : Nat} (err : eval t x y = .error code) :
    ∃ e n, Steps [] (source t x y) e n ∧ FaultAt code e := by
  have reached := eval_reaches t x y hx hy
  rw [err] at reached
  exact reached

theorem eval_error (t : Tree) (x y : Int)
    (hx : i64Min ≤ x ∧ x ≤ i64Max) (hy : i64Min ≤ y ∧ y ≤ i64Max)
    {code : Nat} (err : eval t x y = .error code) :
    ∃ e n, Steps [] (source t x y) e n ∧ FaultRedex e := by
  obtain ⟨e, n, path, fault⟩ := eval_fault t x y hx hy err
  exact ⟨e, n, path, fault.redex⟩

-- Both operands can fail. The left error wins, and a successful
-- division makes the right negation observable.
example : eval (.bin .add (.bin .div .x .y) (.neg .x)) i64Min 0 = .error 4 := rfl
example : eval (.bin .add (.bin .div .x .y) (.neg .x)) i64Min 2 = .error 8 := rfl
example : eval (.bin .add (.bin .div .x .y) (.neg .x)) (-7) 2 = .ok 4 := rfl

#print axioms eval_ok
#print axioms eval_fault
#print axioms eval_error
end CheckedArith
