import SourceCompiler

-- Stop after the first byte beyond the limit. A short read need not be EOF.
def readSource (path : String) : IO (List Nat) := do
  let handle ← IO.FS.Handle.mk path .read
  let mut data := ByteArray.empty
  while data.size < 129 do
    let chunk ← handle.read (129 - data.size).toUSize
    if chunk.isEmpty then break
    data := data ++ chunk
  return data.data.toList.map UInt8.toNat

def renderImage : Option (List X86.Byte) → String
  | none => "-"
  | some bytes => String.intercalate "," (bytes.map fun b => toString b.toNat)

-- The batch transport used by the replay never executes a submitted file.
def main (args : List String) : IO UInt32 := do
  match args with
  | "batch" :: paths =>
    for path in paths do
      let source ← readSource path
      let direct := SourceCompiler.compileSource false source
      let optimized := SourceCompiler.compileSource true source
      IO.println (renderImage direct ++ " " ++ renderImage optimized)
    return 0
  | [mode, path] =>
    if mode == "direct" || mode == "optimized" then
      let source ← readSource path
      match SourceCompiler.compileSource (mode == "optimized") source with
      | none =>
        IO.eprintln "invalid expression"
        return 2
      | some bytes =>
        let out ← IO.getStdout
        out.write ⟨(bytes.map fun b => b.toNat.toUInt8).toArray⟩
        out.flush
        return 0
  | _ => pure ()
  IO.eprintln "expected direct FILE, optimized FILE or batch FILE..."
  return 2
