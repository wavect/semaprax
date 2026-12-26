/- Append after Immediate and the first two framing theorems. Model of
   src/wasm.rs::write_u32, write_bytes, write_name and section. Assume the
   Rust bit operations have the stated BitVec meanings and each successful
   ByteOutput push or extend appends the requested bytes. The length cast
   must be lossless and the section must expose a stable slice. Neither capped output failure nor section contents,
   section ordering or module validity is established here. -/
namespace CoreBytes.Codec.RustFrames

private def low (x : BitVec 32) : BitVec 8 := (x &&& 0x7f).setWidth 8

def write : Nat → Bytes → BitVec 32 → Option Bytes
  | 0, _, _ => none
  | fuel + 1, out, value =>
    let byte := low value
    let next := value.ushiftRight 7
    let marked := if next ≠ 0 then byte ||| 0x80 else byte
    let pushed := out ++ [marked.toNat]
    if next = 0 then some pushed else write fuel pushed next

private theorem low_value (x : BitVec 32) : (low x).toNat = x.toNat % 128 := by
  rw [low, BitVec.toNat_setWidth, BitVec.toNat_and]
  change (x.toNat &&& (2 ^ 7 - 1)) % 256 = _
  rw [Nat.and_two_pow_sub_one_eq_mod]
  omega

private theorem marked_value (x : BitVec 32) :
    (low x ||| 0x80).toNat = 128 + x.toNat % 128 := by
  have small : (low x).toNat < 2 ^ 7 := by rw [low_value]; omega
  rw [BitVec.toNat_or]
  change (low x).toNat ||| 2 ^ 7 = _
  rw [Nat.or_two_pow_eq_add_of_lt small, low_value, Nat.add_comm]

private theorem shifted (x : BitVec 32) :
    (x.ushiftRight 7).toNat = x.toNat / 128 := by
  change (x >>> (7 : Nat)).toNat = _
  rw [BitVec.toNat_ushiftRight, Nat.shiftRight_eq_div_pow] <;> rfl

private theorem stops (x : BitVec 32) : x.ushiftRight 7 = 0 ↔ x.toNat < 128 := by
  rw [← BitVec.toNat_inj, shifted]
  change x.toNat / 128 = 0 ↔ x.toNat < 128
  omega

private theorem emits (k : Nat) (prior : Bytes) (x : BitVec 32)
    (fits : x.toNat < 128 ^ (k + 1)) :
    write (k + 1) prior x = some (prior ++ KernelStack.unsigned (k + 1) x.toNat) := by
  induction k generalizing prior x with
  | zero =>
    have last : x.toNat < 128 := fits
    rw [write, KernelStack.unsigned]
    simp only [ne_eq, stops, last, not_true_eq_false, ite_false, ite_true, low_value,
      Nat.mod_eq_of_lt last]
  | succ k ih =>
    rw [write, KernelStack.unsigned]
    by_cases last : x.toNat < 128
    · simp only [ne_eq, stops, last, not_true_eq_false, ite_false, ite_true, low_value,
        Nat.mod_eq_of_lt last]
    · have smaller : (x.ushiftRight 7).toNat < 128 ^ (k + 1) := by
        rw [Nat.pow_succ] at fits
        rw [shifted]
        omega
      simp only [ne_eq, stops, ite_eq_left last, ite_eq_right last, marked_value]
      rw [ih _ _ smaller, shifted, List.append_assoc, List.singleton_append]

/-- Every u32 appends one through five bytes. The canonical reader
    consumes exactly those bytes and leaves an arbitrary suffix alone. -/
theorem write_read (x : BitVec 32) (prior tail : Bytes) :
    ∃ out, write 5 prior x = some out ∧ out = prior ++ KernelStack.count x.toNat ∧
      Bounded 5 (out.drop prior.length) ∧
      u32 (out.drop prior.length ++ tail) = some (x.toNat, tail) := by
  have fits : x.toNat < 4294967296 := x.isLt
  refine ⟨_, emits 4 prior x (Nat.lt_trans fits (by decide)), rfl, ?_, ?_⟩
  · rw [List.drop_left]
    exact unsignedBounds 4 x.toNat
  · rw [List.drop_left]
    exact readU32 x.toNat tail fits

-- Both helpers cast a byte count to u32 before invoking the writer.
def writeBytes (prior body : Bytes) : Option Bytes := do
  let out ← write 5 prior (BitVec.ofNat 32 body.length)
  return out ++ body

def writeName (prior : Bytes) (name : String) : Option Bytes :=
  writeBytes prior (name.toUTF8.data.toList.map UInt8.toNat)

def writeSection (prior : Bytes) (tag : BitVec 8) (body : Bytes) : Option Bytes :=
  writeBytes (prior ++ [tag.toNat]) body

theorem bytes_read (prior body tail : Bytes) (fits : body.length < 4294967296) :
    ∃ out, writeBytes prior body = some out ∧ out = prior ++ KernelStack.vec body ∧
      vector (out.drop prior.length ++ tail) = some (body, tail) := by
  have cast : (BitVec.ofNat 32 body.length).toNat = body.length := Nat.mod_eq_of_lt fits
  obtain ⟨out, step, eq, _, _⟩ := write_read (BitVec.ofNat 32 body.length) prior tail
  rw [cast] at eq
  refine ⟨prior ++ KernelStack.vec body, ?_, rfl, ?_⟩
  · simp [writeBytes, step, eq, KernelStack.vec, List.append_assoc]
  · rw [List.drop_left]
    exact readVector readU32 body tail fits

/-- Assume Rust as_bytes agrees with this UTF-8 byte sequence. The
    encoded length counts bytes, including embedded zero bytes. -/
theorem name_read (prior body tail : Bytes) (name : String)
    (utf8 : name.toUTF8.data.toList.map UInt8.toNat = body)
    (fits : body.length < 4294967296) :
    ∃ out, writeName prior name = some out ∧ out = prior ++ KernelStack.vec body ∧
      vector (out.drop prior.length ++ tail) = some (body, tail) := by
  rw [writeName, utf8]
  exact bytes_read prior body tail fits

theorem section_read (prior body tail : Bytes) (tag : BitVec 8)
    (fits : body.length < 4294967296) :
    ∃ out, writeSection prior tag body = some out ∧
      out = prior ++ KernelStack.frameSection tag.toNat body ∧
      readSection tag.toNat (out.drop prior.length ++ tail) = some (body, tail) := by
  obtain ⟨out, step, eq, _⟩ := bytes_read (prior ++ [tag.toNat]) body tail fits
  rw [List.append_assoc, List.singleton_append] at eq
  refine ⟨out, step, eq, ?_⟩
  rw [eq, List.drop_left]
  exact readFramedSection readU32 tag.toNat body tail fits

#print axioms write_read
#print axioms bytes_read
#print axioms name_read
#print axioms section_read

end CoreBytes.Codec.RustFrames
