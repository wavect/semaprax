import ModuleTarget

-- This parser supplies a candidate only. ModuleTarget.compile checks the
-- complete original byte string against the canonical rendering and checks
-- all references and arithmetic before it produces an image.
def readModule (path : String) : IO (List Nat) := do
  let handle ← IO.FS.Handle.mk path .read
  let mut data := ByteArray.empty
  while data.size < 8193 do
    let chunk ← handle.read (8193 - data.size).toUSize
    if chunk.isEmpty then break
    data := data ++ chunk
  return data.data.toList.map UInt8.toNat

def variableIndex (s : String) : Option Nat :=
  match s.toList with
  | 'v' :: rest => (String.ofList rest).toNat?
  | _ => none

def expression (s : String) : Option ProductionWasm.Op := do
  let chars := s.toList.reverse
  let ';' :: chars := chars | none
  let rhs := String.ofList chars.reverse
  match rhs.splitOn " " with
  | [digit] => return .lit (← digit.toNat?)
  | ["0", "-", operand] => return .neg (← variableIndex operand)
  | [left, "+", right] => return .add (← variableIndex left) (← variableIndex right)
  | [left, "-", right] => return .sub (← variableIndex left) (← variableIndex right)
  | [left, "*", right] => return .mul (← variableIndex left) (← variableIndex right)
  | _ => none

def binding (line : String) : Option ProductionWasm.Op := do
  match line.splitOn " = " with
  | [_, rhs] => expression rhs
  | _ => none

def candidate (source : List Nat) : Option (List ProductionWasm.Op) := do
  guard (source.length ≤ 8192)
  let bytes : ByteArray := ⟨(source.map Nat.toUInt8).toArray⟩
  let text ← String.fromUTF8? bytes
  let lines := (text.splitOn "\n").filter (·.startsWith "    let ")
  guard (!lines.isEmpty && lines.length ≤ 31)
  lines.mapM binding

def compileModule (source : List Nat) : Option (List X86.Byte) := do
  let ops ← candidate source
  ModuleTarget.compile source ops

def relativePath (path : String) : Bool :=
  !path.isEmpty && !path.startsWith "/" && !(path.splitOn "/").contains ".."

def renderModule : Option (List X86.Byte) → String
  | none => "none"
  | some bytes => String.intercalate "," (bytes.map fun b => toString b.toNat)

def readAndCompile (path : String) : IO (Option (List X86.Byte)) := do
  try
    return compileModule (← readModule path)
  catch _ =>
    return none

def main (args : List String) : IO UInt32 := do
  match args with
  | "batch" :: paths =>
    if paths.isEmpty then
      IO.eprintln "expected batch FILE... or FILE"
      return 2
    for path in paths do
      let result ← if relativePath path then readAndCompile path else pure none
      IO.println (renderModule result)
    return 0
  | [path] =>
    match ← readAndCompile path with
    | none =>
      IO.eprintln "invalid module"
      return 2
    | some bytes =>
      let out ← IO.getStdout
      out.write ⟨(bytes.map fun b => b.toNat.toUInt8).toArray⟩
      out.flush
      return 0
  | _ =>
    IO.eprintln "expected batch FILE... or FILE"
    return 2
