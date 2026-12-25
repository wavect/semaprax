/- An independent decoder for the scalar Core Wasm profile in Wire.lean.
   Inputs include section framing, imports, depth checks and the reset wrapper.
   No source tree, lowered instructions or expected module bytes are inputs. -/
namespace CoreBytes

private abbrev Reader (α : Type) := Bytes → Option (α × Bytes)
private abbrev Sig := List Nat × Option Nat

-- Decode the more significant limbs first. A redundant all-zero or all-one
-- extension is legal only when it changes the sign of the preceding limb.
private def leb (signed : Bool) : Nat → Reader Int
  | 0, _ | _, [] => none
  | fuel + 1, b :: bs => do
    if b < 128 then
      return (if signed && b ≥ 64 then Int.ofNat b - 128 else Int.ofNat b, bs)
    let (hi, rest) ← leb signed fuel bs
    let lo := b - 128
    guard (hi != 0 || (signed && lo ≥ 64))
    guard (hi != -1 || lo < 64)
    return (hi * 128 + Int.ofNat lo, rest)

private def u32 : Reader Nat := fun raw => do
  let (n, rest) ← leb false 5 raw
  guard (n < 4294967296)
  return (n.toNat, rest)

private def signedConst (wide : Bool) : Reader Int := fun raw => do
  let (n, rest) ← leb true (if wide then 10 else 5) raw
  let limit : Int := if wide then 9223372036854775808 else 2147483648
  guard (-limit ≤ n ∧ n < limit)
  return (n, rest)

private def vector : Reader Bytes := fun raw => do
  let (n, rest) ← u32 raw
  let chunk := rest.take n
  guard (chunk.length == n)
  return (chunk, rest.drop n)

private def readSection (tag : Nat) : Reader Bytes := fun raw => do
  let first :: rest := raw | none
  guard (first == tag)
  vector rest

private def countItems {α : Type} (read : Reader α) : Nat → Reader (List α)
  | 0, raw => some ([], raw)
  | n + 1, raw => do
    let (item, tail) ← read raw
    let (items, rest) ← countItems read n tail
    return (item :: items, rest)

private def items {α : Type} (read : Reader α) : Reader (List α) := fun raw => do
  let (n, rest) ← u32 raw
  -- Each admitted item consumes at least one byte.
  guard (n ≤ rest.length)
  countItems read n rest

private def complete {α : Type} (read : Reader α) (raw : Bytes) : Option α := do
  let (value, []) ← read raw | none
  return value

private def lane (b : Nat) : Bool := b == 126 || b == 127

private def signature : Reader Sig := fun raw => do
  let 96 :: rest := raw | none
  let (params, rest) ← vector rest
  let (results, rest) ← vector rest
  guard (params.all lane && results.all lane && results.length ≤ 1)
  return ((params, results.head?), rest)

private def importSpec : Reader (Bytes × Nat) := fun raw => do
  let (modName, rest) ← vector raw
  guard (modName == [101, 110, 118])
  let (field, 0 :: rest) ← vector rest | none
  let (ty, rest) ← u32 rest
  return ((field, ty), rest)

private def imports : List (Bytes × Nat) :=
  [("spx_add", 0), ("spx_sub", 0), ("spx_mul", 0), ("spx_div", 0), ("spx_rem", 0),
   ("spx_neg", 1), ("spx_contract_fail", 2)].map fun (field, ty) =>
    (field.toList.map Char.toNat, ty)

private def exported : Reader Nat := fun raw => do
  let (1, rest) ← u32 raw | none
  let (field, 0 :: rest) ← vector rest | none
  guard (field == "semaprax_main".toList.map Char.toNat)
  u32 rest

private def localGroup : Reader Nat := fun raw => do
  let (1, t :: rest) ← u32 raw | none
  guard (lane t)
  return (t, rest)

private def plain (opcode : Nat) : Reader Op := fun raw => do
  match opcode with
  | 65 | 66 =>
    let (n, rest) ← signedConst (opcode == 66) raw
    return (if opcode == 65 then .c32 n else .c64 n, rest)
  | 32 | 33 | 34 | 16 =>
    let (index, rest) ← u32 raw
    return (if opcode == 32 then .get index else if opcode == 33 then .setLocal index
            else if opcode == 34 then .tee index
            else .call index, rest)
  | 35 | 36 =>
    let (0, rest) ← u32 raw | none
    return (if opcode == 35 then .globalGet else .globalSet, rest)
  | 0 | 69 | 70 | 71 | 75 | 81 | 82 | 83 | 85 | 87 | 89 | 106 | 107
  | 80 | 88 | 113 | 114 | 124 | 125 | 126 | 127 | 129 | 131 | 132 | 133 | 136 =>
    return (.simple opcode, raw)
  | _ => none

-- The only void branch is the guard with no else. Value branches always
-- contain an else, and each recursive read consumes its own delimiter.
private def instructions : Nat → Nat → Reader (List Op)
  | 0, _, _ | _, _, [] => none
  | fuel + 1, stop, opcode :: bs => do
    if opcode == stop then return ([], bs)
    let (op, after) ← if opcode == 4 then do
      let t :: rest := bs | none
      if t == 64 then
        let (yes, tail) ← instructions fuel 11 rest
        pure (Op.branch none yes [], tail)
      else
        guard (lane t)
        let (yes, tail) ← instructions fuel 5 rest
        let (no, tail) ← instructions fuel 11 tail
        pure (Op.branch (some t) yes no, tail)
    else plain opcode bs
    let (tail, rest) ← instructions fuel stop after
    return (op :: tail, rest)

private def popTypes : List Nat → List Nat → Option (List Nat)
  | [], s => some s
  | t :: ts, x :: xs => if x == t then popTypes ts xs else none
  | _, [] => none

-- Operand lanes, top first, and result lane of the instructions around inline
-- arithmetic. The remaining instructions are typed in `stackTypes`.
private def inlineSig (op : Nat) : Option (List Nat × Nat) :=
  if op == 80 then some ([126], 127)
  else if op == 88 then some ([126, 126], 127)
  else if op == 113 || op == 114 then some ([127, 127], 127)
  else if [124, 125, 126, 127, 129, 131, 132, 133, 136].contains op then
    some ([126, 126], 126)
  else none

-- Stack top is first. Both arms are checked above a fresh empty frame,
-- so neither may consume values from the surrounding operand stack.
-- Phase 1 is the code before the write of the result slot and phase 2 the
-- code after it, which may read that slot. A void branch only reports a
-- false clause of its own phase.
private def refuses (phase : Nat) : List Op → List Op → Bool
  | [.c32 clause, .call 6, .simple 0], [] => clause == Int.ofNat phase
  | _, _ => false

private def stackTypes (phase : Nat) (targets : List Sig) (arity : Nat) (slots : List Nat) :
    Nat → List Op → List Nat → Option (List Nat)
  | _, [], s => some s
  | 0, _ :: _, _ => none
  | fuel + 1, op :: rest, s => do
    let next ← match op with
      | .c64 _ => pure (126 :: s)
      | .c32 n => do
        guard (n == 0 || n == 1)
        pure (127 :: s)
      | .get i => do
        guard (phase == 2 || i != arity)
        let t ← slots[i]?
        pure (t :: s)
      | .setLocal i => do
        guard (arity < i)
        let t ← slots[i]?
        popTypes [t] s
      | .tee i => do
        guard (arity < i)
        let t ← slots[i]?
        let tail ← popTypes [t] s
        pure (t :: tail)
      | .call f => do
        let (params, some ret) ← targets[f]? | none
        let tail ← popTypes params.reverse s
        pure (ret :: tail)
      | .simple 69 => do
        let tail ← popTypes [127] s
        pure (127 :: tail)
      | .simple op => match inlineSig op with
       | some (args, ret) => do
        let tail ← popTypes args s
        pure (ret :: tail)
       | none => do
        guard ([70, 71, 81, 82, 83, 85, 87, 89].contains op)
        let t := if op < 80 then 127 else 126
        let tail ← popTypes [t, t] s
        pure (127 :: tail)
      | .branch (some t) yes no => do
        let tail ← popTypes [127] s
        let left ← stackTypes phase targets arity slots fuel yes []
        let right ← stackTypes phase targets arity slots fuel no []
        guard (left == [t] && right == [t])
        pure (t :: tail)
      | .branch none yes no => do
        guard (refuses phase yes no)
        popTypes [127] s
      | _ => none
    stackTypes phase targets arity slots fuel rest next

-- The first write of the result slot ends the body.
private def splitResult (arity : Nat) : List Op → Option (List Op × List Op)
  | [] => none
  | .setLocal i :: rest =>
    if i == arity then some ([], rest)
    else (splitResult arity rest).map fun p => (.setLocal i :: p.1, p.2)
  | op :: rest => (splitResult arity rest).map fun p => (op :: p.1, p.2)

-- Check the read and write sites for the reserved result slot. Retain the
-- full decoded instruction stream in the image, including this envelope.
private def payload (arity : Nat) (code : List Op) :
    Option (List Op × List Op) := do
  let .globalGet :: .c32 1 :: .simple 106 :: .globalSet :: .globalGet :: .c32 256 ::
      .simple 75 :: .branch none [.c32 18, .call 6, .simple 0] [] :: rest := code | none
  let .get src :: .globalSet :: .simple 107 :: .c32 1 :: .globalGet :: inner :=
      rest.reverse | none
  guard (src == arity)
  splitResult arity inner.reverse

private def mainSig : Sig := ([], some 126)

private def functionBody (targets : List Sig) (wrapper : Bool) (sig : Sig) (raw : Bytes) :
    Option Func := do
  let (params, some ret) := sig | none
  let (locals, bytes) ← items localGroup raw
  let code ← complete (instructions bytes.length 11) bytes
  if wrapper then
    guard (sig == mainSig && locals.isEmpty)
    let [.c32 0, .globalSet, .call f] := code | none
    guard (7 ≤ f && targets[f]? == some mainSig)
  else
    guard (locals.head? == some ret)
    let (ops, checks) ← payload params.length code
    let final ← stackTypes 1 targets params.length (params ++ locals) bytes.length ops []
    guard (final == [ret])
    let after ← stackTypes 2 targets params.length (params ++ locals) bytes.length checks []
    guard (after == [])
  return ⟨params, ret, locals, code⟩

private def hostSigs : List Sig :=
  List.replicate 5 ([126, 126], some 126) ++ [([126], some 126), ([127], none)]

/-- Strict scalar memory-free profile. All indices use the original Wasm
    numbering. The last defined function is the sole exported entry. -/
def decode (raw : Bytes) : Option Image := do
  guard (raw.length ≤ 1048576 && raw.all (fun b => b < 256))
  let 0 :: 97 :: 115 :: 109 :: 1 :: 0 :: 0 :: 0 :: bs := raw | none
  let (types, bs) ← readSection 1 bs
  let (importsRaw, bs) ← readSection 2 bs
  let (indices, bs) ← readSection 3 bs
  let (globals, bs) ← readSection 6 bs
  let (exports, bs) ← readSection 7 bs
  let (code, []) ← readSection 10 bs | none
  let table ← complete (items signature) types
  let fields ← complete (items importSpec) importsRaw
  guard (fields == imports)
  let ids ← complete (items u32) indices
  let declared ← ids.mapM fun i => table[i]?
  guard (declared.length ≥ 2 && declared.getLast? == some mainSig)
  guard (table == (hostSigs ++ declared).eraseDups)
  guard ((declared.map fun s => s.1.length).sum ≤ 1048576)
  guard (globals == [1, 127, 1, 65, 0, 11])
  let entry ← complete exported exports
  guard (entry == 7 + declared.length - 1)
  let bodies ← complete (items vector) code
  guard (bodies.length == declared.length)
  let targets := hostSigs ++ declared.dropLast
  let funcs ← (declared.zip bodies).zipIdx.mapM fun ((sig, body), i) =>
    functionBody targets (7 + i == entry) sig body
  return ⟨funcs, entry⟩

example : u32 [128, 1, 9] = some (128, [9]) := by decide
example : u32 [128, 128, 0] = none := by decide
example : signedConst true [128,128,128,128,128,128,128,128,128,1] = none := by decide
example : u32 [128, 0] = none := by decide
example : u32 [255, 255, 255, 255, 16] = none := by decide
example : signedConst true [191, 127] = some (-65, []) := by decide
example : signedConst true [255, 127] = none := by decide
example : signedConst false [128, 128, 128, 128, 8] = none := by decide
example : (instructions 8 11 [4, 126, 66, 0, 11, 11]).isNone = true := by decide
example : (instructions 8 11 [4, 64, 0, 5, 11, 11]).isNone = true := by decide
example : stackTypes 1 [] 0 [] 4 [.c32 1, .branch (some 126) [.c64 0] [.c32 0]] [] =
    none := by decide
example : instructions 8 11 [34, 3, 124, 129, 11] =
    some ([.tee 3, .simple 124, .simple 129], []) := rfl
example : plain 128 [] = none ∧ plain 130 [] = none := by decide
example : stackTypes 1 [] 0 [126, 126] 4 [.c64 1, .tee 1, .get 1, .simple 88] [] =
    some [127] := by decide
example : stackTypes 1 [] 0 [126, 126] 4 [.c64 1, .tee 0] [] = none := by decide
example : stackTypes 1 [] 0 [] 4 [.c64 1, .c32 1, .simple 124] [] = none := by decide
example : stackTypes 1 [] 0 [126] 4 [.get 0] [] = none ∧
    stackTypes 2 [] 0 [126] 4 [.get 0] [] = some [126] := by decide
example : stackTypes 1 [] 0 [] 4 [.c32 1, .branch none [.c32 1, .call 6, .simple 0] []] [] =
    some [] := by decide
example : stackTypes 2 [] 0 [] 4 [.c32 1, .branch none [.c32 1, .call 6, .simple 0] []] [] =
    none := by decide
example : stackTypes 1 [] 0 [] 4 [.c32 1, .branch none [.simple 0] []] [] = none := by decide
example : (decode [0, 97, 115, 109, 1, 0, 0, 0]).isNone = true := by decide

end CoreBytes
