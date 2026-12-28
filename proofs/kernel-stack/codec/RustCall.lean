/- Append after RustLiterals and RustLinks. Model the two constants and
   call_import(output, STRING_IMPORT_BASE_NEW) of the scalar string arm.
   Assume the table history, the base ten-import profile and successful
   output appends. Resolving a signature does not execute the host. -/
namespace CoreBytes.Codec.RustCall

def write (prior : Bytes) (off size : Nat) : Option Bytes := do
  let pair ← RustLiterals.operands prior off size
  RustFrames.write 5 (pair ++ [0x10]) 7

def readCall : Reader Nat
  | 0x10 :: rest => u32 rest
  | _ => none

/-- Resolve the decoded function index, retaining both immediates and
    the suffix. A well-formed call can still denote a different import. -/
def read (types imports raw : Bytes) : Option (Nat × Nat × Nat × Bytes × Sig × Bytes) := do
  let (off, size, rest) ← RustLiterals.readOperands raw
  let (target, tail) ← readCall rest
  let (field, sig) ← RustLinks.resolve types imports target
  return (off, size, target, field, sig, tail)

private theorem append_call (pair : Bytes) :
    RustFrames.write 5 (pair ++ [0x10]) 7 = some (pair ++ [0x10, 7]) := by
  obtain ⟨_, step, shape, _, _⟩ := RustFrames.write_read 7 (pair ++ [0x10]) []
  rw [step, shape, List.append_assoc]
  rfl

private theorem read_seven (tail : Bytes) : readCall (0x10 :: 7 :: tail) = some (7, tail) :=
  readU32 7 tail (by decide)

/-- Every recorded occurrence yields an instruction sequence whose decoded
    call targets env.spx_string_new with the pointer and byte count selecting
    that occurrence's bytes in the decoded active segment. -/
theorem linked_literal {history : List Bytes} {t : RustTable.Table} {value : Bytes}
    {extra : List Sig} {types : Bytes}
    (built : RustTable.History history t) (present : value ∈ history)
    (encoded : typeBytes (RustLinks.base ++ extra) = some types)
    (codeBefore codeAfter dataBefore dataAfter : Bytes) :
    ∃ off code data,
      t.offsets value = some off ∧
      write codeBefore off value.length = some code ∧
      read types RustLinks.importPayload (code.drop codeBefore.length ++ codeAfter) =
        some (off, value.length, 7, "spx_string_new".toList.map Char.toNat,
          ([127, 127], some 126), codeAfter) ∧
      RustData.write dataBefore t.bytes = some data ∧
      RustData.read (data.drop dataBefore.length ++ dataAfter) = some (t.bytes, dataAfter) ∧
      1024 ≤ off ∧ off + value.length ≤ 1024 + t.bytes.length ∧
      off + value.length ≤ RustLiterals.pages t.bytes * 65536 ∧
      (t.bytes.drop (off - 1024)).take value.length = value := by
  obtain ⟨off, found, lower, upper, fits, exactBytes⟩ := RustTable.retrieve built present
  obtain ⟨pair, push, shape, decoded⟩ :=
    RustLiterals.operands_read codeBefore (0x10 :: 7 :: codeAfter) off value.length
      (by omega) (by omega)
  obtain ⟨data, emit, _, segment⟩ := RustData.write_read dataBefore t.bytes dataAfter fits
  refine ⟨off, pair ++ [0x10, 7], data, found, ?_, ?_, emit, segment, lower, upper,
    Nat.le_trans upper (RustLiterals.pages_exact t.bytes fits).2.2.1, exactBytes⟩
  · rw [write, push]
    exact append_call pair
  · have cut : (pair ++ [0x10, 7]).drop codeBefore.length ++ codeAfter =
        pair.drop codeBefore.length ++ (0x10 :: 7 :: codeAfter) := by
      simp only [shape, List.append_assoc, List.drop_left, List.cons_append, List.nil_append]
    rw [cut]
    simp [read, decoded, read_seven, (RustLinks.linked encoded).1]

-- A shifted call resolves as equality, even with correct operands.
theorem shifted {extra : List Sig} {types : Bytes}
    (encoded : typeBytes (RustLinks.base ++ extra) = some types) (tail : Bytes) :
    read types RustLinks.importPayload (0x41 :: 0x80 :: 8 :: 0x41 :: 3 :: 0x10 :: 8 :: tail) =
      some (1024, 3, 8, "spx_string_eq".toList.map Char.toNat, ([126, 126], some 127), tail) := by
  have operands : RustLiterals.readOperands (0x41 :: 0x80 :: 8 :: 0x41 :: 3 :: 0x10 :: 8 :: tail) =
      some (1024, 3, 0x10 :: 8 :: tail) := by rfl
  have call : readCall (0x10 :: 8 :: tail) = some (8, tail) := readU32 8 tail (by decide)
  simp [read, operands, call, (RustLinks.linked encoded).2.1]

theorem malformed :
    readCall [] = none ∧ readCall [0x11, 7] = none ∧ readCall [0x10] = none ∧
    readCall [0x10, 0x80] = none ∧ readCall [0x10, 0x87, 0] = none ∧
    readCall [0x10, 0x80, 0x80, 0x80, 0x80, 0x10] = none := by
  decide +kernel

#print axioms linked_literal
#print axioms shifted
#print axioms malformed
end CoreBytes.Codec.RustCall
