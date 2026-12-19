/- A closed validator for the success paths emitted by Ubuntu clang 18 for
   this scalar fragment. Inputs are bytes from the linked ELF. Addresses
   are relative to its load bias. The boundary is the System V printf ABI. -/
namespace ProductionNative
abbrev Bytes := List Nat

def word (n : Nat) : Bytes := [n % 256, n / 256 % 256, n / 65536 % 256, n / 16777216 % 256]
def unsigned (a b c d : Nat) := a + 256 * b + 65536 * c + 16777216 * d
def signed (a b c d : Nat) : Int :=
  let v := Int.ofNat (unsigned a b c d)
  if d < 128 then v else v - 4294967296

-- Load the format pointer, clear AL for the variadic ABI, call the
-- resolved printf slot and return zero. The simple frame saves one word.
def folded (entry fmt plt : Nat) (text : Bytes) : Option Int := do
  let 80 :: 72 :: 141 :: 61 :: a :: b :: c :: d :: rest := text | none
  guard (Int.ofNat (entry + 8) + signed a b c d = Int.ofNat fmt)
  let (value, tail) ← match rest with
    | 49 :: 246 :: xs => some ((0 : Int),xs)
    | 190 :: i :: j :: k :: l :: xs => some (Int.ofNat (unsigned i j k l),xs)
    | 72 :: 199 :: 198 :: i :: j :: k :: l :: xs => some (signed i j k l,xs)
    | _ => none
  let [49,192,232,i,j,k,l,49,192,89,195] := tail | none
  guard (Int.ofNat (entry + text.length - 4) + signed i j k l = Int.ofNat plt)
  return value

inductive Op | add | timesNine | negate
  deriving DecidableEq

-- The helper pushes five words, performs arithmetic and branches on no
-- overflow to offset 340. Check the store to the out pointer, zero status,
-- jump to offset 585 and the balanced return. Error-only code is skipped.
def helper (op : Op) (bytes : Bytes) : Bool :=
  let (alu,store) := match op with
    | .add => ([72,1,214,15,129,68,1,0,0],49)
    | .timesNine => ([72,107,198,9,15,129,67,1,0,0],2)
    | .negate => ([72,247,222,15,129,68,1,0,0],50)
  let head := [85,65,87,65,86,83,80] ++ alu
  bytes.take head.length == head &&
    (bytes.drop 340).take 10 == [72,137,store,49,237,233,235,0,0,0] &&
    (bytes.drop 585).take 13 == [137,232,72,131,196,8,91,65,94,65,95,93,195]

-- Encode one stack-relative ModR/M + SIB operand with the shortest displacement.
def slot (reg offset : Nat) : Bytes :=
  if offset = 0 then [8*reg+4,36]
  else if offset < 128 then [8*reg+68,36,offset]
  else [8*reg+132,36] ++ word offset

-- The fixed frame initializes the context depth to one and clears the
-- diagnostics. Validate the entire prologue, including all stack offsets.
def setup (frame ctx scratch : Nat) : Bytes :=
  [85,65,86,83,72,129,236] ++ word frame ++ [15,87,192] ++
  [0,16,32,48,64].flatMap (fun n => [15,41] ++ slot 0 (ctx+n)) ++
  [72,199] ++ slot 0 (ctx+80) ++ word 0 ++ [199] ++ slot 0 ctx ++ word 0x53505843 ++
  [72,199] ++ slot 0 (ctx+8) ++ word 1 ++ [72,199] ++ slot 0 (ctx+16) ++ word 1 ++
  [72,141] ++ slot 0 scratch ++ [72,137] ++ slot 0 (ctx+24) ++
  [199] ++ slot 0 (ctx+32) ++ word 1 ++
  [15,17] ++ slot 0 (ctx+36) ++ [15,17] ++ slot 0 (ctx+52) ++
  [199] ++ slot 0 (ctx+80) ++ word 1

def consume (expected bytes : Bytes) : Option Bytes :=
  if bytes.take expected.length = expected then some (bytes.drop expected.length) else none

def inRange (v : Int) : Bool := decide (-9223372036854775808 ≤ v ∧ v < 9223372036854775808)

-- Follow only the successful branches. Each iteration checks the exact
-- destination address and the reload of that same fresh eight-byte cell.
def steps (op : Op) (ctx limit fnAddr : Nat) (value : Int) (bytes : Bytes) :
    Nat → Option (Int × Bytes)
  | 0 => some (value,bytes)
  | k+1 => do
    let dest := (k+1)*8 + (if op = .negate then 88 else 0)
    guard (dest + 8 ≤ ctx ∨ (ctx + 88 ≤ dest ∧ dest + 8 ≤ 320))
    let outReg := if op = .add then 1 else 2
    let addr := if ctx = 0 then [72,137,231] else [72,141] ++ slot 7 ctx
    let after ← consume ([72,199] ++ slot 0 dest ++ word 0 ++ addr ++ [72,141] ++ slot outReg dest) bytes
    let (answer,callBytes) ← match op, after with
      | .add, 190 :: i :: j :: m :: n :: tail => do
        let r ← if k = 4 then consume ([186] ++ word 9) tail else some tail
        pure ((if k = 4 then 9 else value) + Int.ofNat (unsigned i j m n), r)
      | .timesNine, tail => do
        let r ← if k = 12 then consume ([190] ++ word 729) tail else some tail
        pure ((if k = 12 then 729 else value) * 9, r)
      | .negate, tail => do
        let r ← if k = 28 then consume ([190] ++ word 1) tail else some tail
        pure (-(if k = 28 then 1 else value), r)
      | _,_ => none
    guard (inRange answer)
    let 232 :: a :: b :: c :: d :: 133 :: 192 :: branch := callBytes | none
    guard (Int.ofNat (limit - callBytes.length + 5) + signed a b c d = Int.ofNat fnAddr)
    let success ← match branch with
      | 117 :: _ :: tail => some tail
      | 15 :: 133 :: _ :: _ :: _ :: _ :: tail => some tail
      | _ => none
    let reg := if op = .add ∧ k ≠ 0 then 2 else 6
    let next ← consume ([72,139] ++ slot reg dest) success
    steps op ctx limit fnAddr answer next k

def chain (entry fmt plt fnAddr : Nat) (op : Op) (text body : Bytes) : Option Int := do
  guard (helper op body)
  let (frame,ctx,scratch,count) := match op with
    | .add => (1504,48,144,5)
    | .timesNine => (1568,112,208,13)
    | .negate => (1680,0,320,29)
  let start ← consume (setup frame ctx scratch) text
  let limit := entry + text.length
  let (value,tail) ← steps op ctx limit fnAddr 0 start count
  -- depth=1, saved status=0. Skip the failure assignment and both untaken branches.
  let off := slot 1 (ctx+80)
  let 15 :: 132 :: _ :: _ :: _ :: _ :: more ← consume ([235,2,49,246,139] ++ off ++ [133,201]) tail | none
  let a :: b :: c :: d :: 49 :: 219 :: 49 :: 192 :: 232 :: i :: j :: k :: l :: rest ←
    consume ([255,201,137] ++ off ++ [133,192,117,30,72,141,61]) more | none
  guard (Int.ofNat (limit - rest.length - 9) + signed a b c d = Int.ofNat fmt)
  guard (Int.ofNat (limit - rest.length) + signed i j k l = Int.ofNat plt)
  let _ ← consume ([137,216,72,129,196] ++ word frame ++ [91,65,94,93,195]) rest
  return value
end ProductionNative
