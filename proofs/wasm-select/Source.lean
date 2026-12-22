/- An independently specified canonical source projection. Literal strings
   and decimal digits here are ASCII, so code points coincide with bytes. -/
namespace SelectorSource
open Reachable (W32 W64)
open SelectorModule (Bytes)

def atom : GraphExpr.Expr → Bool
  | .choose .. => false
  | _ => true

-- A comparison in this source profile can read either argument or a
-- literal. Selections may be nested arbitrarily in either result arm.
def simple : GraphExpr.Expr → Bool
  | .choose _ a b t f => atom a && atom b && simple t && simple f
  | _ => true

def spelling : GraphExpr.Op → String
  | .eq => "=="
  | .ne => "!="
  | .lt => "<"
  | .le => "<="
  | .gt => ">"
  | .ge => ">="

def expression : GraphExpr.Expr → String
  | .x => "x"
  | .y => "y"
  | .literal v => toString v.toNat
  | .choose cmp a b t f =>
    "if " ++ expression a ++ " " ++ spelling cmp ++ " " ++ expression b ++
    " { " ++ expression t ++ " } else { " ++ expression f ++ " }"

def render (g : GraphExpr.Expr) (a b : Nat) : Bytes :=
  ("module select;\n\n@id(\"app.select\")\nfn select(x: i64, y: i64) -> i64\n{\n    " ++
   expression g ++ "\n}\n\n@id(\"app.main\")\nfn main() -> i64\n{\n    select(" ++
   toString a ++ ", " ++ toString b ++ ")\n}\n").toList.map Char.toNat

def accepts (source file : Bytes) (g : GraphExpr.Expr) (a b : Nat) : Bool :=
  simple g && (source == render g a b) && SelectorTranslation.accepts file g a b

theorem bound (source file : Bytes) (g : GraphExpr.Expr) (a b : Nat)
    (accepted : accepts source file g a b = true) (x y : W64) (depth : W32) :
    let answer := GraphExpr.evaluate g (BitVec.ofNat 64 a) (BitVec.ofNat 64 b)
    let observation := SelectorStatus.expected answer depth
    simple g = true ∧ source = render g a b ∧
    SelectorModule.run file x y depth =
      some ⟨[.i64 (GraphExpr.evaluate g x y)], 0, x, y, 0⟩ ∧
    SelectorStatus.run file depth = some observation ∧
    SelectorModule.runMain file depth = SelectorStatus.erase observation := by
  simp only [accepts, Bool.and_eq_true, beq_iff_eq] at accepted
  exact ⟨accepted.1.1, accepted.1.2, SelectorTranslation.validated file g a b accepted.2 x y depth⟩

example : simple (.choose .eq (.choose .lt .x .y .x .y) .y .x .y) = false := by decide
end SelectorSource
