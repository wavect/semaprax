/- Closed Wasm scalar expression subset. Wrapper/depth bytes are checked
   separately; this model starts after the admitted guard. -/
namespace WasmSelect
abbrev Word := BitVec 64
inductive Op where
  | eq | ne | lt | gt | le | ge
  deriving Repr, DecidableEq
inductive Expr where
  | arg (index : Bool)
  | literal (n : Nat)
  | choose (op : Op) (left right yes no : Expr)
  deriving Repr, DecidableEq

def opcode (op : Op) : Nat :=
  match op with
  | .eq => 0x51 | .ne => 0x52 | .lt => 0x53
  | .gt => 0x55 | .le => 0x57 | .ge => 0x59

def encode (e : Expr) : List Nat :=
  match e with
  | .arg false => [0x20, 0]
  | .arg true => [0x20, 1]
  | .literal n => [0x42, n]
  | .choose op left right yes no =>
      encode left ++ encode right ++ [opcode op, 0x04, 0x7e] ++
      encode yes ++ [0x05] ++ encode no ++ [0x0b]

def compare (op : Op) (a b : Word) : Bool :=
  match op with
  | .eq => a == b | .ne => a != b
  | .lt => a.slt b | .gt => b.slt a
  | .le => !(b.slt a) | .ge => !(a.slt b)

def evaluate (e : Expr) (x y : Word) : Word :=
  match e with
  | .arg false => x
  | .arg true => y
  | .literal n => BitVec.ofNat 64 n
  | .choose op left right yes no =>
      if compare op (evaluate left x y) (evaluate right x y) then
        evaluate yes x y else evaluate no x y
-- The admitted export resets the i32 global to zero, enters once, checks
-- unsigned depth > 256, then decrements before returning its scalar value.
def invoke (e : Expr) (x y : Word) : Option Word :=
  let initial : BitVec 32 := 0
  let entered := initial + 1
  if (BitVec.ofNat 32 256).ult entered then none else
    let restored := entered - 1
    if restored == initial then some (evaluate e x y) else none

theorem invoke_result (e : Expr) (x y : Word) :
    invoke e x y = some (evaluate e x y) := by
  rfl
end WasmSelect
