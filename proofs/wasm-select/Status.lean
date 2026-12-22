/- Append after Module.lean. An imported call is an observable event even
   if the host returns and the following unreachable instruction traps. -/
namespace SelectorStatus
open Reachable
open SelectorStack (outer execute lower)
open SelectorModule (Bytes extract)

inductive Site where
  | caller | helper
  deriving DecidableEq

inductive Outcome where
  | returned (value : W64) (depth : W32)
  | failed (site : Site) (index : Nat) (code depth : W32)
  deriving DecidableEq

def erase : Outcome → Option (W64 × W32)
  | .returned value d => some (value, d)
  | .failed .. => none

-- Reachable.decodeOps maps exactly 04 40 41 12 10 06 00 0b to guard.
-- Keep ill-typed stacks and invalid instructions separate from that event.
def enterFrame (ops : List Instr) (s : State) : Option (Sum W32 State) := do
  if ops.drop 7 != [.guard] then none else
  let t ← outer (ops.take 7) s
  let .i32 n :: rest := t.stack | none
  if n == 0 then some (.inr { t with stack := rest }) else some (.inl t.depth)

def run (raw : Bytes) (depth : W32) : Option Outcome := do
  let (wrapper, helper, x, y) ← extract raw
  let p ← SelectorStack.decode wrapper helper
  let first ← enterFrame entry ⟨[], depth, 0, 0, 0⟩
  let .inr caller := first | return .failed .caller 6 18 (first.elim id State.depth)
  let [] := caller.stack | none
  let second ← enterFrame p.before ⟨[], caller.depth, BitVec.ofNat 64 x, BitVec.ofNat 64 y, 0⟩
  let .inr start := second | return .failed .helper 6 18 (second.elim id State.depth)
  let stack ← execute start.x start.y p.code start.stack
  let callee ← outer p.after { start with stack := stack }
  let [.i64 value] := callee.stack | none
  let final ← outer Reachable.exit { caller with stack := [.i64 value], depth := callee.depth }
  let [.i64 result] := final.stack | none
  return .returned result final.depth

-- Unsigned comparisons occur after each wrapping i32 increment.
def expected (answer : W64) (d : W32) : Outcome :=
  if (256 : W32).ult (d + 1) then .failed .caller 6 18 (d + 1)
  else if (256 : W32).ult (d + 1 + 1) then .failed .helper 6 18 (d + 1 + 1)
  else .returned answer d

theorem classified (raw wrapper helper : Bytes) (x y : Nat)
    (e : WasmSelect.Expr) (d : W32)
    (he : extract raw = some (wrapper, helper, x, y))
    (hp : SelectorStack.decode wrapper helper =
      some ⟨reset, entry, lower e .done, Reachable.exit⟩) :
    let answer := WasmSelect.evaluate e (BitVec.ofNat 64 x) (BitVec.ofNat 64 y)
    run raw d = some (expected answer d) ∧
    SelectorModule.runMain raw d = erase (expected answer d) := by
  cases h₁ : (256#32).ult (d + 1#32) <;>
    cases h₂ : (256#32).ult (d + 1#32 + 1#32) <;>
      simp [run, SelectorModule.runMain, he, hp, enterFrame, outer, entry,
            step, Reachable.exit, SelectorStack.lower_correct, execute,
            expected, erase, h₁, h₂, BitVec.add_sub_cancel]

theorem partition (answer : W64) (d : W32) :
    expected answer d =
      if d.toNat < 255 ∨ d.toNat = 4294967295 then .returned answer d
      else if d.toNat = 255 then .failed .helper 6 18 257
      else .failed .caller 6 18 (d + 1) := by
  have limit := d.isLt
  unfold expected
  simp [BitVec.ult, BitVec.toNat_add]
  repeat' split
  all_goals first | rfl | omega | (congr 1; apply BitVec.eq_of_toNat_eq; simp [BitVec.toNat_add]; omega)

end SelectorStatus
