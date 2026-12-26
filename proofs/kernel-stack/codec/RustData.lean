/- Append after RustFrames and RustI32. The uses_strings arm in src/wasm.rs
   receives a byte pool. Assume successful bounded output and the writer
   operations modeled in those units. This proves section framing, without
   assuming that the pool preserves any particular source string or that
   the enclosing module supplies a sufficiently large memory. -/
namespace CoreBytes.Codec.RustData

/-- Count one, active memory 0, i32.const 1024, end, byte vector. -/
def payload (body : Bytes) : Bytes :=
  [1, 0, 0x41, 0x80, 8, 0x0b] ++ KernelStack.vec body

-- The inline length cast, write_u32 and extend_bytes have the same
-- operations as writeBytes. The section length is a separate cast.
def write (prior body : Bytes) : Option Bytes := do
  let data ← RustFrames.write 5 [] 1
  let data ← RustI32.write 5 (data ++ [0, 0x41]) 1024
  let data ← RustFrames.writeBytes (data ++ [0x0b]) body
  RustFrames.writeSection prior 11 data

/-- Decode only within the outer frame. Reject a second segment or any
    trailing bytes inside it, leaving the following sections untouched. -/
def read (raw : Bytes) : Option (Bytes × Bytes) := do
  let (data, tail) ← readSection 11 raw
  let (count, rest) ← u32 data
  guard (count = 1)
  let 0 :: 0x41 :: init := rest | none
  let (base, rest) ← signedConst false init
  guard (base = 1024)
  let 0x0b :: encoded := rest | none
  let (body, extra) ← vector encoded
  guard extra.isEmpty
  return (body, tail)

theorem payload_fits (body : Bytes) (fits : 1024 + body.length < 4294967296) :
    (payload body).length < 4294967296 := by
  have bound : (KernelStack.unsigned 5 body.length).length ≤ 5 :=
    (unsignedBounds 4 body.length).2.1
  simp only [payload, KernelStack.vec, KernelStack.count, List.length_append,
    List.length_cons, List.length_nil]
  omega

theorem write_read (prior body tail : Bytes) (fits : 1024 + body.length < 4294967296) :
    ∃ out, write prior body = some out ∧
      out = prior ++ KernelStack.frameSection 11 (payload body) ∧
      read (out.drop prior.length ++ tail) = some (body, tail) := by
  have small : body.length < 4294967296 := by omega
  obtain ⟨out, step, eq, frame⟩ :=
    RustFrames.section_read prior (payload body) tail 11 (payload_fits body fits)
  refine ⟨out, ?_, eq, ?_⟩
  · have one : RustFrames.write 5 [] 1 = some [1] := by decide
    have base : RustI32.write 5 [1, 0, 0x41] 1024 = some [1, 0, 0x41, 0x80, 8] := by decide
    obtain ⟨data, packed, shape, _⟩ :=
      RustFrames.bytes_read [1, 0, 0x41, 0x80, 8, 0x0b] body [] small
    rw [shape] at packed
    simp only [write, one, Option.bind_eq_bind, Option.bind_some, List.cons_append,
      List.nil_append, base, packed]
    exact step
  · have one (rest : Bytes) : u32 (1 :: rest) = some (1, rest) :=
      readU32 1 rest (by decide)
    have base (rest : Bytes) :
        signedConst false (0x80 :: 8 :: rest) = some (1024, rest) :=
      read32 1024 rest (by decide)
    have bytes : vector (KernelStack.vec body) = some (body, []) := by
      simpa only [List.append_nil] using readVector readU32 body [] small
    change readSection 11 _ = some (payload body, tail) at frame
    simp [read, frame, payload, one, base, bytes, guard]

-- The count and offset are interpreted even when the data vector is empty.
-- Extra bytes inside the section cannot be reclassified as the suffix.
example : read [11,7,1,0,65,128,8,11,0,255] = some ([], [255]) := by decide
example : read [11,7,2,0,65,128,8,11,0] = none := by decide
example : read [11,7,1,0,65,129,8,11,0] = none := by decide
example : read [11,8,1,0,65,128,8,11,0,255] = none := by decide

#print axioms payload_fits
#print axioms write_read
end CoreBytes.Codec.RustData
