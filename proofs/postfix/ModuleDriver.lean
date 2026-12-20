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

def relativePath (path : String) : Bool :=
  !path.isEmpty && !path.startsWith "/" && !(path.splitOn "/").contains ".."

def renderModule : Option (List X86.Byte) → String
  | none => "none"
  | some bytes => String.intercalate "," (bytes.map fun b => toString b.toNat)

def readAndCompile (path : String) : IO (Option (List X86.Byte)) := do
  try
    return ModuleTarget.fromBytes (← readModule path)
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
