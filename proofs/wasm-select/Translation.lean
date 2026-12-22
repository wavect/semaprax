/- Append after GraphExpr, SelectorRoundTrip, SelectorModule and SelectorStatus.
   The validator compares the complete decoded bodies to a reference lowering
   of the independent checked graph. It does not infer a graph from Wasm. -/
namespace SelectorTranslation
open Reachable (W32 W64)
open SelectorRoundTrip (helper wrapper encodable)

def op : GraphExpr.Op → WasmSelect.Op
  | .eq => .eq
  | .ne => .ne
  | .lt => .lt
  | .le => .le
  | .gt => .gt
  | .ge => .ge

def lower : GraphExpr.Expr → WasmSelect.Expr
  | .x => .arg false
  | .y => .arg true
  | .literal v => .literal v.toNat
  | .choose cmp a b t f => .choose (op cmp) (lower a) (lower b) (lower t) (lower f)

def supported : GraphExpr.Expr → Bool
  | .x | .y => true
  | .literal n => decide (n.toNat < 64)
  | .choose _ a b t f => supported a && supported b && supported t && supported f

theorem profile (g : GraphExpr.Expr) : supported g = true ↔ encodable (lower g) := by
  induction g <;> simp_all [lower, supported, encodable, and_assoc]

theorem preserves (g : GraphExpr.Expr) (x y : W64) :
    WasmSelect.evaluate (lower g) x y = GraphExpr.evaluate g x y := by
  induction g with
  | x | y => rfl
  | literal n => simp [lower, WasmSelect.evaluate, GraphExpr.evaluate]
  | choose cmp a b t f ha hb ht hf =>
    cases cmp <;>
      simp [lower, op, WasmSelect.evaluate, GraphExpr.evaluate,
            WasmSelect.compare, GraphExpr.compare, ha, hb, ht, hf] <;> rfl

def accepts (file : SelectorModule.Bytes) (g : GraphExpr.Expr) (a b : Nat) : Bool :=
  supported g &&
    SelectorModule.extract file == some (wrapper, helper (lower g), a, b)

theorem validated (file : SelectorModule.Bytes) (g : GraphExpr.Expr) (a b : Nat)
    (accepted : accepts file g a b = true) (x y : W64) (depth : W32) :
    let answer := GraphExpr.evaluate g (BitVec.ofNat 64 a) (BitVec.ofNat 64 b)
    let observation := SelectorStatus.expected answer depth
    SelectorModule.run file x y depth =
      some ⟨[.i64 (GraphExpr.evaluate g x y)], 0, x, y, 0⟩ ∧
    SelectorStatus.run file depth = some observation ∧
    SelectorModule.runMain file depth = SelectorStatus.erase observation := by
  simp only [accepts, Bool.and_eq_true, beq_iff_eq, profile] at accepted
  obtain ⟨valid, parsed⟩ := accepted
  constructor
  · unfold SelectorModule.run
    rw [parsed, ← preserves g x y]
    exact SelectorRoundTrip.returns (lower g) valid x y depth
  · simpa only [preserves] using SelectorStatus.classified _ _ _ a b (lower g) depth
      parsed (SelectorRoundTrip.decode_helper _ valid)

-- A literal outside the signed one-byte profile must refuse even in an
-- unselected branch. The semantic lowering alone would not ensure this.
example (file : SelectorModule.Bytes) :
    accepts file (.choose .eq .x .x (.literal 63) (.literal 64)) 0 0 = false := by
  simp [accepts, supported]

end SelectorTranslation
