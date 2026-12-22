/- Append after Reachable.lean and WasmExpr.lean, as in stack_replay.py.
   The machine receives only actual wrapper/helper bytes, arguments and
   depth. There is no expression evaluator parameter. -/
namespace SelectorStack
open Reachable
open WasmSelect (Op Expr)

-- An if has a scoped operand stack and a single i64 result. The continuation
-- follows the matching end. Both arms are decoded before either can run.
inductive Code where
  | done
  | arg (second : Bool) (next : Code)
  | const64 (n : Nat) (next : Code)
  | cmp (op : Op) (next : Code)
  | branch (yes no next : Code)
  deriving DecidableEq

def op : Nat → Option Op
  | 0x51 => some .eq
  | 0x52 => some .ne
  | 0x53 => some .lt
  | 0x55 => some .gt
  | 0x57 => some .le
  | 0x59 => some .ge
  | _ => none

def parse : Nat → Option Nat → List Nat → Option (Code × List Nat)
  | 0, _, _ => none
  | _ + 1, stop, [] => if stop.isNone then some (.done, []) else none
  | fuel + 1, stop, i :: rest => do
      if stop == some i then return (.done, rest)
      match i, rest with
      | 0x20, n :: tail =>
          if n > 1 then none else
          let (k, out) ← parse fuel stop tail
          some (.arg (n == 1) k, out)
      | 0x42, n :: tail =>
          if n ≥ 64 then none else
          let (k, out) ← parse fuel stop tail
          some (.const64 n k, out)
      | 0x04, 0x7e :: tail =>
          let (yes, afterYes) ← parse fuel (some 0x05) tail
          let (no, afterNo) ← parse fuel (some 0x0b) afterYes
          let (k, out) ← parse fuel stop afterNo
          some (.branch yes no k, out)
      | _, _ =>
          let test ← op i
          let (k, out) ← parse fuel stop rest
          some (.cmp test k, out)

def execute (x y : W64) : Code → List Value → Option (List Value)
  | .done, s => some s
  | .arg second k, s => execute x y k (.i64 (if second then y else x) :: s)
  | .const64 n k, s => execute x y k (.i64 (BitVec.ofNat 64 n) :: s)
  | .cmp test k, .i64 b :: .i64 a :: s =>
      execute x y k (.i32 (if WasmSelect.compare test a b then 1 else 0) :: s)
  | .branch yes no k, .i32 condition :: s => do
      let [.i64 result] ← (if condition == 0 then execute x y no [] else execute x y yes [])
        | none
      execute x y k (.i64 result :: s)
  | _, _ => none

-- This specification is used as the conclusion of byte decoding, never
-- as an execution input. Its correctness does not depend on the five fixtures.
def lower : Expr → Code → Code
  | .arg second, k => .arg second k
  | .literal n, k => .const64 n k
  | .choose test a b yes no, k =>
      lower a (lower b (.cmp test (.branch (lower yes .done) (lower no .done) k)))

theorem lower_correct (e : Expr) (x y : W64) (k : Code) (s : List Value) :
    execute x y (lower e k) s =
      execute x y k (.i64 (WasmSelect.evaluate e x y) :: s) := by
  induction e generalizing k s with
  | arg second => cases second <;> rfl
  | literal n => rfl
  | choose test a b yes no ha hb hy hn =>
    rw [lower, ha, hb]
    cases h : WasmSelect.compare test (WasmSelect.evaluate a x y) (WasmSelect.evaluate b x y) <;>
      simp [execute, h, hy, hn, WasmSelect.evaluate]

structure Program where
  wrapper : List Instr
  before : List Instr
  code : Code
  after : List Instr
  deriving DecidableEq

def decode (wrapper bytes : List Nat) : Option Program := do
  let w ← decodeWrapper wrapper
  if bytes.length ≤ 36 || bytes.take 3 != [1, 1, 0x7e] then none else
  let n := bytes.length - 36
  let pre ← decodeOps 32 ((bytes.drop 3).take 21)
  let post ← decodeOps 32 ((bytes.drop (24 + n)).take 11)
  let (program, rest) ← parse (n+1) none ((bytes.drop 24).take n)
  if !rest.isEmpty || bytes.drop (35 + n) != [0x0b] || pre != entry || post != exit then
    none
  else
    some ⟨w, pre, program, post⟩

-- The old decoder cannot emit .body. Explicitly refuse it here too, so no
-- outer instruction has access to a substitute for the expression program.
def outer : List Instr → State → Option State
  | [], s => some s
  | .body :: _, _ => none
  | i :: rest, s => (step (fun _ _ => 0) s i).bind (outer rest)

def run (wrapper bytes : List Nat) (x y : W64) (depth : W32) : Option State := do
  let p ← decode wrapper bytes
  let caller ← outer p.wrapper ⟨[], depth, x, y, 0⟩
  let [.i64 b, .i64 a] := caller.stack | none
  let start ← outer p.before ⟨[], caller.depth, a, b, 0⟩
  let stack ← execute start.x start.y p.code start.stack
  let final ← outer p.after { start with stack := stack }
  let [.i64 result] := final.stack | none
  some { caller with stack := [.i64 result], depth := final.depth }

def result (wrapper bytes : List Nat) (x y : W64) : Option W64 := do
  let final ← run wrapper bytes x y 0
  let [.i64 n] := final.stack | none
  if final.depth == 0 then some n else none

theorem returns (wrapper bytes : List Nat) (e : Expr) (x y : W64) (depth : W32)
    (h : decode wrapper bytes = some ⟨reset, entry, lower e .done, exit⟩) :
    run wrapper bytes x y depth =
      some ⟨[.i64 (WasmSelect.evaluate e x y)], 0, x, y, 0⟩ := by
  unfold run
  rw [h]
  simp [outer, step, reset, entry, exit, lower_correct, execute]

end SelectorStack
