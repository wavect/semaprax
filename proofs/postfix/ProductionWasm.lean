/- Closed, finite straight-line fragment for production postfix Wasm.
   The host imports implement checked signed i64 arithmetic. The caller
   supplies bytes extracted from the code section and decoded postfix ops. -/
namespace ProductionWasm

inductive Op where
  | lit (value : Nat)
  | add (left right : Nat)
  | sub (left right : Nat)
  | mul (left right : Nat)
  | neg (operand : Nat)
  deriving Repr, DecidableEq

def inst (index : Nat) : Op → List Nat
  | .lit n => [66,n,33,index+1]
  | .add a b => [32,a+1,32,b+1,16,0,33,index+1]
  | .sub a b => [32,a+1,32,b+1,16,1,33,index+1]
  | .mul a b => [32,a+1,32,b+1,16,2,33,index+1]
  | .neg a => [66,0,32,a+1,16,1,33,index+1]

def enter : List Nat := [35,0,65,1,106,36,0,35,0,65,128,2,75,4,64,65,18,16,6,0,11]
def leave : List Nat := [35,0,65,1,107,36,0]
def encode (ops : List Op) : List Nat :=
  [ops.length + 1] ++ (List.replicate (ops.length+1) [1,126]).flatten ++ enter ++
  (ops.zipIdx.map fun (op,i) => inst i op).flatten ++
  [32,ops.length,33,0] ++ leave ++ [32,0,11]

def fits (x : Int) : Bool := decide (-9223372036854775808 ≤ x ∧ x ≤ 9223372036854775807)

def value (locals : List Int) : Op → Int
  | .lit n => Int.ofNat n
  | .add a b => locals.getD a 0 + locals.getD b 0
  | .sub a b => locals.getD a 0 - locals.getD b 0
  | .mul a b => locals.getD a 0 * locals.getD b 0
  | .neg a => 0 - locals.getD a 0

def run (locals : List Int) : List Op → Option Int
  | [] => locals.getLast?
  | op :: rest =>
    let v := value locals op
    if fits v then run (locals ++ [v]) rest else none

-- Interpret the actual encoded Wasm operations with an explicit operand
-- stack. Local zero is the final result slot. Slots 1..n are assigned once,
-- left to right, and reads of future or unset locals refuse. Import indexes
-- 0, 1 and 2 have checked signed i64 arithmetic and trap on overflow.
def interpret (fuel : Nat) (decls : Nat) (locals stack : List Int) (bytes : List Nat) : Option Int :=
  match fuel with
  | 0 => none
  | fuel + 1 =>
    if bytes = [32,locals.length,33,0] ++ leave ++ [32,0,11] then
      if stack.isEmpty && locals.length > 0 && decls == locals.length + 1 then locals.getLast? else none
    else
      match bytes with
      | 66 :: n :: rest =>
        if n ≤ 9 then interpret fuel decls locals (Int.ofNat n :: stack) rest else none
      | 32 :: slot :: rest =>
        if slot > 0 && slot ≤ locals.length then
          interpret fuel decls locals (locals.getD (slot-1) 0 :: stack) rest
        else none
      | 33 :: slot :: rest =>
        match stack with
        | value :: tail =>
          if slot == locals.length+1 && slot < decls then
            interpret fuel decls (locals ++ [value]) tail rest
          else none
        | _ => none
      | 16 :: id :: rest =>
        match stack with
        | right :: left :: tail =>
          if id ≤ 2 then
            let result := if id == 0 then left + right else if id == 1 then left - right else left * right
            if fits result then interpret fuel decls locals (result :: tail) rest else none
          else none
        | _ => none
      | _ => none

-- Only the inspected local declarations and checked-depth prologue are
-- admitted. The invocation assumes the wrapper reset global 0 to zero.
def machine (bytes : List Nat) : Option Int :=
  match bytes with
  | n :: rest =>
    if n > 1 && n ≤ 32 then
      let preamble := (List.replicate n [1,126]).flatten ++ enter
      if rest.take preamble.length == preamble then
        interpret 256 n [] [] (rest.drop preamble.length)
      else none
    else none
  | _ => none

def execute (bytes : List Nat) (ops : List Op) : Option Int :=
  if bytes = encode ops then machine bytes else none
end ProductionWasm

namespace ProductionWasm

-- Canonical source witness for the two released backends. Only backwards
-- references and decimal digits are admitted in this straight-line subset.
def valid (i : Nat) : Op → Bool
  | .lit n => n < 10
  | .neg a => a < i
  | .add a b | .sub a b | .mul a b => a < i && b < i

-- Use ASCII directly. Reducing nested UTF-8 string appends in the kernel
-- makes its memory cost depend heavily on the longest temporary chain.
def decimal (n : Nat) : List Nat :=
  if n < 10 then [48+n] else [48+n/10,48+n%10]

def variableName (n : Nat) : List Nat := 118 :: decimal n

def rhs : Op → List Nat
  | .lit n => decimal n
  | .neg a => [48,32,45,32] ++ variableName a
  | .add a b => variableName a ++ [32,43,32] ++ variableName b
  | .sub a b => variableName a ++ [32,45,32] ++ variableName b
  | .mul a b => variableName a ++ [32,42,32] ++ variableName b

def binding (op : Op) (i : Nat) : List Nat :=
  [32,32,32,32,108,101,116,32] ++ variableName i ++ [32,61,32] ++ rhs op ++ [59,10]

def render (ops : List Op) : List Nat :=
  let header := "module compiled;\n\n@id(\"compiled.main\")\nfn main() -> i64\n{\n"
  header.toList.map Char.toNat ++ (ops.zipIdx.flatMap fun (op,i) => binding op i) ++
    [32,32,32,32] ++ variableName (ops.length-1) ++ [10,125,10]

def meaning (source : List Nat) (ops : List Op) (_exact : render ops = source) : Option Int :=
  if ops.length > 0 && ops.length ≤ 31 && ops.zipIdx.all (fun (op,i) => valid i op)
    then run [] ops else none
end ProductionWasm
