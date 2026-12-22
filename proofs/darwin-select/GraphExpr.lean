/- Bounded, separately authored semantics for the checked selection graph.
   The Python bridge admits only expressions constructed from this grammar. -/
namespace GraphExpr
abbrev Word := BitVec 64

inductive Op where
  | lt | gt | le | ge | eq | ne
  deriving Repr, DecidableEq

inductive Expr where
  | x | y
  | literal (n : Word)
  | choose (op : Op) (left right yes no : Expr)
  deriving Repr

def compare (op : Op) (a b : Word) : Bool :=
  match op with
  | .lt => a.slt b
  | .gt => b.slt a
  | .le => !(b.slt a)
  | .ge => !(a.slt b)
  | .eq => a == b
  | .ne => a != b

def evaluate (e : Expr) (x y : Word) : Word :=
  match e with
  | .x => x
  | .y => y
  | .literal n => n
  | .choose op left right yes no =>
      if compare op (evaluate left x y) (evaluate right x y) then
        evaluate yes x y else evaluate no x y
end GraphExpr
