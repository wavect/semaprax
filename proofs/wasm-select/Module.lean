/- Append after the selector stack model. This decoder handles the precise
   module profile emitted for app.select. No externally supplied offsets,
   section contents or function slices are parameters of run. -/
namespace SelectorModule

abbrev Bytes := List Nat

-- Five bytes suffice for u32. A redundant most-significant zero group,
-- overflow, missing termination or truncated vector fails closed.
private def leb : Nat → Bytes → Option (Nat × Bytes)
  | 0, _ | _, [] => none
  | fuel + 1, b :: tail => do
    if b < 128 then return (b, tail)
    if b ≥ 256 then none else
    let (higher, rest) ← leb fuel tail
    if higher == 0 then none else
    some (b - 128 + 128 * higher, rest)

def u32 (bytes : Bytes) : Option (Nat × Bytes) := do
  let (n, rest) ← leb 5 bytes
  if n > 0xffffffff then none else some (n, rest)

def sized (bytes : Bytes) : Option (Bytes × Bytes) := do
  let (n, tail) ← u32 bytes
  if n > tail.length then none else some (tail.take n, tail.drop n)

def readSection (tag : Nat) (bytes : Bytes) : Option (Bytes × Bytes) := do
  let actual :: tail := bytes | none
  if actual != tag then none else sized tail

private def expect (tag : Nat) (payload bytes : Bytes) : Option Bytes := do
  let (actual, rest) ← readSection tag bytes
  if actual != payload then none else some rest

-- Only short ASCII names occur in this ABI. Each name has a one-byte
-- length. Array sizes, function signature indices and kinds are exact.
private def name (s : String) : Bytes :=
  let chars := s.toList.map Char.toNat
  chars.length :: chars

private def types : Bytes :=
  [4, 96, 2, 126, 126, 1, 126, 96, 1, 126, 1, 126,
   96, 1, 127, 0, 96, 0, 1, 126]

private def imports : Bytes :=
  let host := fun (field : String) (index : Nat) =>
    name "env" ++ name field ++ [0, index]
  [7] ++ host "spx_add" 0 ++ host "spx_sub" 0 ++ host "spx_mul" 0 ++
    host "spx_div" 0 ++ host "spx_rem" 0 ++ host "spx_neg" 1 ++
    host "spx_contract_fail" 2

-- A nullary entry has a single result temporary (local 0 rather than 2).
-- Its only call after the guard is a direct call to helper 7 with two
-- canonical, nonnegative, one-byte signed i64 immediates.
def decodeMain (bytes : Bytes) : Option (Nat × Nat) := do
  if bytes.take 3 != [1, 1, 0x7e] then none else
  let pre ← Reachable.decodeOps 32 ((bytes.drop 3).take 21)
  let 0x42 :: x :: 0x42 :: y :: 0x10 :: 7 :: tail := bytes.drop 24 | none
  if pre != Reachable.entry || x > 63 || y > 63 ||
      tail != [0x21, 0, 0x23, 0, 0x41, 1, 0x6b, 0x24, 0, 0x20, 0, 0x0b] then
    none
  else some (x, y)

def extract (raw : Bytes) : Option (Bytes × Bytes × Nat × Nat) := do
  if raw.length > 1048576 || raw.any (fun n => decide (n > 255)) then none else
  if raw.take 8 != [0, 97, 115, 109, 1, 0, 0, 0] then none else
  let afterTypes ← expect 1 types (raw.drop 8)
  let afterImports ← expect 2 imports afterTypes
  -- With seven function imports, helper, private main and wrapper have
  -- function indices 7, 8 and 9 respectively. Their type indices are 0,3,0.
  let afterFunctions ← expect 3 [3, 0, 3, 0] afterImports
  let afterGlobals ← expect 6 [1, 127, 1, 65, 0, 11] afterFunctions
  let afterExports ← expect 7 ([1] ++ name "spx_scalar_6170702e73656c656374" ++ [0, 9]) afterGlobals
  let (code, beyond) ← readSection 10 afterExports
  let (count, bodies) ← u32 code
  if !beyond.isEmpty || count != 3 then none else
  let (helper, afterHelper) ← sized bodies
  let (main, afterMain) ← sized afterHelper
  let (wrapper, rest) ← sized afterMain
  let (x, y) ← decodeMain main
  if !rest.isEmpty || helper.length ≤ 36 || helper.length > 548 then none else
    some (wrapper, helper, x, y)

def run (raw : Bytes) (x y : BitVec 64) (depth : BitVec 32) : Option Reachable.State := do
  let (wrapper, helper, _, _) ← extract raw
  SelectorStack.run wrapper helper x y depth

-- Unlike the scalar export, private main does not reset depth. Enter the
-- callee with the caller's incremented depth and its own zeroed temporary.
-- The two local-0 accesses in main use the frame's sole temporary slot.
def runMain (raw : Bytes) (depth : BitVec 32) : Option (BitVec 64 × BitVec 32) := do
  let (wrapper, helper, x, y) ← extract raw
  let p ← SelectorStack.decode wrapper helper
  let caller ← SelectorStack.outer Reachable.entry ⟨[], depth, 0, 0, 0⟩
  let [] := caller.stack | none
  let start ← SelectorStack.outer p.before ⟨[], caller.depth, BitVec.ofNat 64 x,
    BitVec.ofNat 64 y, 0⟩
  let stack ← SelectorStack.execute start.x start.y p.code start.stack
  let callee ← SelectorStack.outer p.after { start with stack := stack }
  let [.i64 value] := callee.stack | none
  let final ← SelectorStack.outer Reachable.exit
    { caller with stack := [.i64 value], depth := callee.depth }
  let [.i64 result] := final.stack | none
  some (result, final.depth)

def result (raw : Bytes) (x y : BitVec 64) : Option (BitVec 64) := do
  let state ← run raw x y 0
  let [.i64 value] := state.stack | none
  if state.depth == 0 then some value else none

example : u32 [255, 255, 255, 255, 15, 42] = some (0xffffffff, [42]) := by decide
example : u32 [255, 255, 255, 255, 16] = none := by decide
example : u32 [128, 128, 128, 128, 128, 1] = none := by decide
example : u32 [128, 0] = none := by decide
example : sized [5, 0, 1, 2] = none := by decide

end SelectorModule
