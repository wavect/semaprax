/- Append after Kernel0 and wasm-arithmetic/Host. Finite, left-to-right
   evaluation. Binding environments are ordered with index zero first. -/
namespace KernelStack
open Kernel0

inductive Val where
  | i (n : Int)
  | b (v : Bool)
  deriving Repr, DecidableEq

def lit : Val → Expr
  | .i n => .intLit n
  | .b v => .boolLit v

def fits (n : Int) := i64Min ≤ n ∧ n ≤ i64Max
abbrev Env := List Val

/-- Why an evaluation stops early. Arithmetic keeps the code of the ABI. A
    false contract clause is 1 for `requires` and 2 for `ensures`. -/
inductive Fault where
  | arithmetic (code : Nat)
  | contract (clause : Nat)
  deriving Repr, DecidableEq

/-- A Kernel-0 function with its contract. The clauses of `requires` see the
    parameters. In `ensures` index zero is the result, before the parameters. -/
structure Fun where
  params : List Ty
  ret : Ty
  body : Expr
  requires : List Expr
  ensures : List Expr
  deriving Repr

abbrev Prog := List Fun
abbrev Result := Except Fault Val
abbrev Results := Except Fault (List Val)

def ofHost : Except Nat Int → Result
  | .ok n => .ok (.i n)
  | .error c => .error (.arithmetic c)

def arith (op : ArithOp) (a b : Int) : Result := ofHost (CheckedArith.binary op a b)
def negate (a : Int) : Result := ofHost (CheckedArith.unary a)

mutual
inductive Eval (P : Prog) : Env → Expr → Result → Prop where
  | int {ρ : Env} (n : Int) (h : fits n) : Eval P ρ (.intLit n) (.ok (.i n))
  | bool {ρ : Env} (b : Bool) : Eval P ρ (.boolLit b) (.ok (.b b))
  | var {ρ : Env} {j v} (read : ρ[j]? = some v) : Eval P ρ (.var j) (.ok v)
  | bin {ρ : Env} {a b x y} (op : ArithOp) (l : Eval P ρ a (.ok (.i x)))
      (r : Eval P ρ b (.ok (.i y))) (hx : fits x) (hy : fits y) :
      Eval P ρ (.arith op a b) (arith op x y)
  | binL {ρ : Env} {a c} (op : ArithOp) (b : Expr) (l : Eval P ρ a (.error c)) :
      Eval P ρ (.arith op a b) (.error c)
  | binR {ρ : Env} {a b v c} (op : ArithOp) (l : Eval P ρ a (.ok v)) (r : Eval P ρ b (.error c)) :
      Eval P ρ (.arith op a b) (.error c)
  | cmpI {ρ : Env} {a b x y} (op : CmpOp) (l : Eval P ρ a (.ok (.i x)))
      (r : Eval P ρ b (.ok (.i y))) :
      Eval P ρ (.cmp op a b) (.ok (.b (evalCmp op x y)))
  | cmpB {ρ : Env} {a b x y} (op : CmpOp) (hop : BoolEquality op) (l : Eval P ρ a (.ok (.b x)))
      (r : Eval P ρ b (.ok (.b y))) :
      Eval P ρ (.cmp op a b) (.ok (.b (evalBoolCmp op x y)))
  | cmpL {ρ : Env} {a c} (op : CmpOp) (b : Expr) (l : Eval P ρ a (.error c)) :
      Eval P ρ (.cmp op a b) (.error c)
  | cmpR {ρ : Env} {a b v c} (op : CmpOp) (l : Eval P ρ a (.ok v)) (r : Eval P ρ b (.error c)) :
      Eval P ρ (.cmp op a b) (.error c)
  | neg {ρ : Env} {a x} (v : Eval P ρ a (.ok (.i x))) (hx : fits x) :
      Eval P ρ (.neg a) (negate x)
  | negErr {ρ : Env} {a c} (v : Eval P ρ a (.error c)) : Eval P ρ (.neg a) (.error c)
  | flip {ρ : Env} {a x} (v : Eval P ρ a (.ok (.b x))) : Eval P ρ (.not a) (.ok (.b (!x)))
  | flipErr {ρ : Env} {a c} (v : Eval P ρ a (.error c)) : Eval P ρ (.not a) (.error c)
  | andT {ρ : Env} {a b r} (l : Eval P ρ a (.ok (.b true))) (rhs : Eval P ρ b r) :
      Eval P ρ (.and a b) r
  | andF {ρ : Env} {a} (b : Expr) (l : Eval P ρ a (.ok (.b false))) :
      Eval P ρ (.and a b) (.ok (.b false))
  | andErr {ρ : Env} {a c} (b : Expr) (l : Eval P ρ a (.error c)) : Eval P ρ (.and a b) (.error c)
  | orT {ρ : Env} {a} (b : Expr) (l : Eval P ρ a (.ok (.b true))) :
      Eval P ρ (.or a b) (.ok (.b true))
  | orF {ρ : Env} {a b r} (l : Eval P ρ a (.ok (.b false))) (rhs : Eval P ρ b r) :
      Eval P ρ (.or a b) r
  | orErr {ρ : Env} {a c} (b : Expr) (l : Eval P ρ a (.error c)) : Eval P ρ (.or a b) (.error c)
  | yes {ρ : Env} {a b r} (d : Expr) (l : Eval P ρ a (.ok (.b true))) (rhs : Eval P ρ b r) :
      Eval P ρ (.ite a b d) r
  | no {ρ : Env} {a d r} (b : Expr) (l : Eval P ρ a (.ok (.b false))) (rhs : Eval P ρ d r) :
      Eval P ρ (.ite a b d) r
  | condErr {ρ : Env} {a c} (b d : Expr) (l : Eval P ρ a (.error c)) :
      Eval P ρ (.ite a b d) (.error c)
  | bind {ρ : Env} {a b v r} (l : Eval P ρ a (.ok v)) (body : Eval P (v::ρ) b r) :
      Eval P ρ (.letIn a b) r
  | bindErr {ρ : Env} {a c} (b : Expr) (l : Eval P ρ a (.error c)) :
      Eval P ρ (.letIn a b) (.error c)
  | invoke {ρ : Env} {f args fd vs r} (lookup : P[f]? = some fd) (arity : vs.length = fd.params.length)
      (argv : Args P ρ args (.ok vs)) (enter : Enter P vs fd r) :
      Eval P ρ (.call f args) r
  | argErr {ρ : Env} {args c} (f : Nat) (argv : Args P ρ args (.error c)) :
      Eval P ρ (.call f args) (.error c)
inductive Args (P : Prog) : Env → List Expr → Results → Prop where
  | nil {ρ : Env} : Args P ρ [] (.ok [])
  | cons {ρ : Env} {a es v vs} (h : Eval P ρ a (.ok v)) (t : Args P ρ es (.ok vs)) :
      Args P ρ (a::es) (.ok (v::vs))
  | headErr {ρ : Env} {a c} (es : List Expr) (h : Eval P ρ a (.error c)) :
      Args P ρ (a::es) (.error c)
  | tailErr {ρ : Env} {a es v c} (h : Eval P ρ a (.ok v)) (t : Args P ρ es (.error c)) :
      Args P ρ (a::es) (.error c)
/-- The clauses in source order, up to the first that does not hold. -/
inductive Checks (P : Prog) : Nat → Env → List Expr → Except Fault Unit → Prop where
  | done {k : Nat} {ρ : Env} : Checks P k ρ [] (.ok ())
  | holds {k : Nat} {ρ : Env} {q qs r} (now : Eval P ρ q (.ok (.b true)))
      (rest : Checks P k ρ qs r) : Checks P k ρ (q::qs) r
  | broken {k : Nat} {ρ : Env} {q} (qs : List Expr) (now : Eval P ρ q (.ok (.b false))) :
      Checks P k ρ (q::qs) (.error (.contract k))
  | stop {k : Nat} {ρ : Env} {q c} (qs : List Expr) (now : Eval P ρ q (.error c)) :
      Checks P k ρ (q::qs) (.error c)
/-- A call after its arguments: `requires`, the body, then `ensures`. -/
inductive Enter (P : Prog) : Env → Fun → Result → Prop where
  | value {vs : Env} {fd v} (pre : Checks P 1 vs fd.requires (.ok ()))
      (body : Eval P vs fd.body (.ok v)) (post : Checks P 2 (v::vs) fd.ensures (.ok ())) :
      Enter P vs fd (.ok v)
  | refused {vs : Env} {fd c} (pre : Checks P 1 vs fd.requires (.error c)) :
      Enter P vs fd (.error c)
  | failed {vs : Env} {fd c} (pre : Checks P 1 vs fd.requires (.ok ()))
      (body : Eval P vs fd.body (.error c)) : Enter P vs fd (.error c)
  | broke {vs : Env} {fd v c} (pre : Checks P 1 vs fd.requires (.ok ()))
      (body : Eval P vs fd.body (.ok v)) (post : Checks P 2 (v::vs) fd.ensures (.error c)) :
      Enter P vs fd (.error c)
end
end KernelStack
