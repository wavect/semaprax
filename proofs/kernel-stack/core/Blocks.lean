/- The instructions that the compiler emits for `i64` arithmetic. A certified
   build calls the import. A plain build computes the result itself
   (`src/wasm/checked_i64.rs`): three scratch locals at `k` hold the left
   operand, the right operand and the result, and no live binding may use them. -/
namespace Bridge
open Kernel0 KernelStack CoreBytes

/-- `zeroOrMinusOne` of the local `i`. -/
def nearZeroCode (i : Nat) : List Op :=
  [.get i, .c64 1, .simple 0x7c, .c64 1, .simple 0x58]

def negateTest (k : Nat) : List Op :=
  [.tee k, .c64 (-9223372036854775808), .simple 0x51]

def negateCode (k : Nat) : List Op :=
  negateTest k ++ [.branch (some 126) [.get k, .call 5] [.c64 0, .get k, .simple 0x7d]]

/-- Call the import on the saved operands if the test on the stack holds. -/
def hostIf (k : Nat) (op : ArithOp) (other : List Op) : List Op :=
  [.branch (some 126) [.get k, .get (k+1), .call (binarySlot op)] other]

def signCode (k first second : Nat) : List Op :=
  [.get k, .get first, .simple 0x85, .get second, .get (k+2), .simple 0x85, .simple 0x83,
    .c64 0, .simple 0x53]

def smallCode (k : Nat) : List Op :=
  [.get k, .c64 2147483648, .simple 0x7c, .get (k+1), .c64 2147483648, .simple 0x7c,
    .simple 0x84, .c64 32, .simple 0x88, .c64 0, .simple 0x51]

def storeCode (k op : Nat) : List Op :=
  [.get k, .get (k+1), .simple op, .setLocal (k+2)]

/-- The test for a fault and the result, with both operands in their locals. -/
def blockCode (k : Nat) : ArithOp → List Op
  | .add => storeCode k 0x7c ++ (signCode k (k+2) (k+1) ++ hostIf k .add [.get (k+2)])
  | .sub => storeCode k 0x7d ++ (signCode k (k+1) k ++ hostIf k .sub [.get (k+2)])
  | .mul => storeCode k 0x7e ++ (smallCode k ++ [.branch (some 126) [.get (k+2)]
      ((nearZeroCode k ++ [.branch (some 127)
        [.get k, .c64 (-1), .simple 0x51, .get (k+1), .c64 (-9223372036854775808), .simple 0x51,
          .simple 0x71]
        [.get (k+2), .get k, .simple 0x7f, .get (k+1), .simple 0x52]]) ++
        hostIf k .mul [.get (k+2)])])
  | .div => divideTest k ++ hostIf k .div [.get k, .get (k+1), .simple 0x7f]
  | .mod => divideTest k ++ hostIf k .mod [.get k, .get (k+1), .simple 0x81]
where
  divideTest (k : Nat) : List Op := nearZeroCode (k+1) ++ [.branch (some 127)
    [.get (k+1), .simple 0x50, .get k, .c64 (-9223372036854775808), .simple 0x51, .simple 0x72]
    [.c32 0]]

def binaryCode (k : Nat) (op : ArithOp) : List Op :=
  [.setLocal (k+1), .setLocal k] ++ blockCode k op

/-- The first scratch local, or none to call the import. -/
abbrev Way := Option Nat

def arithCode : Way → ArithOp → List Op
  | none, op => [.call (binarySlot op)]
  | some k, op => binaryCode k op

def negCode : Way → List Op
  | none => [.call 5]
  | some k => negateCode k

/-- Three `i64` locals outside the live bindings. -/
def Scratch (slots : Slots) (Γ : Context) (k : Nat) : Prop :=
  ∀ i, k ≤ i → i < k + 3 → slots[i]? = some 126 ∧ i ∉ Γ.map Prod.fst

end Bridge
