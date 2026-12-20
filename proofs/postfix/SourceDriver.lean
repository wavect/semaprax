import SourceCompiler

-- One line per source. Only input paths are accepted. No image is executed.
def renderImage : Option (List X86.Byte) → String
  | none => "-"
  | some bytes => String.intercalate "," (bytes.map fun b => toString b.toNat)

def main (paths : List String) : IO Unit := do
  for path in paths do
    let handle ← IO.FS.Handle.mk path .read
    let input ← handle.read 129
    let source := input.data.toList.map UInt8.toNat
    let direct := SourceCompiler.compileSource false source
    let optimized := SourceCompiler.compileSource true source
    IO.println (renderImage direct ++ " " ++ renderImage optimized)
