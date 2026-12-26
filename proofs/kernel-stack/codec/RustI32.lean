/- Append after codec/Immediate.lean. Model of src/wasm.rs::write_i32.
   Assume Rust's i32 to u8 truncation, arithmetic right shift and bitwise
   operations have the stated BitVec meanings. Each successful ByteOutput
   push appends one byte. This does not model allocation failure, truncation
   by a capped sink, or establish that a Rust compiler implements this model.
   No decoder or mathematical signed writer is used to choose a byte. -/
namespace CoreBytes.Codec.RustI32

private def low (x : BitVec 32) : BitVec 8 := x.setWidth 8 &&& 0x7f

private def done (next : BitVec 32) (byte : BitVec 8) : Bool :=
  decide ((next = 0 ∧ byte &&& 0x40 = 0) ∨ (next = -1 ∧ byte &&& 0x40 ≠ 0))

/-- One unit of fuel per loop iteration, including the final push.
    Exhausting the bound without taking the break returns none. -/
def write : Nat → Bytes → BitVec 32 → Option Bytes
  | 0, _, _ => none
  | fuel + 1, out, value =>
    let byte := low value
    let next := value.sshiftRight 7
    let stop := done next byte
    let pushed := out ++ [(if stop then byte else byte ||| 0x80).toNat]
    if stop then some pushed else write fuel pushed next

private theorem low_value (x : BitVec 32) :
    (low x).toNat = (x.toInt % 128).toNat := by
  rw [low, BitVec.toNat_and, BitVec.toNat_setWidth]
  change ((x.toNat % 256) &&& (2 ^ 7 - 1)) = _
  rw [Nat.and_two_pow_sub_one_eq_mod, BitVec.toInt_eq_toNat_cond]
  split <;> omega

private theorem shifted (x : BitVec 32) :
    (x.sshiftRight 7).toInt = x.toInt / 128 := by
  exact BitVec.toInt_sshiftRight.trans (Int.shiftRight_eq_div_pow x.toInt 7)

-- Only this single-byte fact uses finite enumeration, in the kernel.
private theorem sign_bit : ∀ b : BitVec 8, (b &&& 0x40 = 0 ↔ b.toNat % 128 < 64) := by
  decide +kernel

private theorem stops (x : BitVec 32) :
    done (x.sshiftRight 7) (low x) = true ↔ -64 ≤ x.toInt ∧ x.toInt < 64 := by
  have zero : x.sshiftRight 7 = 0 ↔ x.toInt / 128 = 0 := by
    rw [← BitVec.toInt_inj, shifted] <;> rfl
  have ones : x.sshiftRight 7 = -1 ↔ x.toInt / 128 = -1 := by
    rw [← BitVec.toInt_inj, shifted] <;> rfl
  simp only [done, decide_eq_true_eq, zero, ones, ne_eq, sign_bit, low_value]
  omega

private theorem continued (x : BitVec 32) :
    (low x ||| 0x80).toNat = 128 + (x.toInt % 128).toNat := by
  have small : (low x).toNat < 2 ^ 7 := by rw [low_value]; omega
  rw [BitVec.toNat_or]
  change (low x).toNat ||| 2 ^ 7 = _
  rw [Nat.or_two_pow_eq_add_of_lt small, low_value, Nat.add_comm] <;> rfl

-- The bound shrinks by one seven-bit limb on every continuation.
private theorem emits (k : Nat) (out : Bytes) (x : BitVec 32)
    (fits : -(128 ^ k * 64) ≤ x.toInt ∧ x.toInt < 128 ^ k * 64) :
    write (k + 1) out x = some (out ++ KernelStack.signed (k + 1) x.toInt) := by
  induction k generalizing out x with
  | zero =>
    have last : -64 ≤ x.toInt ∧ x.toInt < 64 := by simpa using fits
    rw [write, KernelStack.signed]
    simp only [ite_eq_left ((stops x).mpr last), ite_eq_left last, low_value]
  | succ k ih =>
    rw [write, KernelStack.signed]
    by_cases last : -64 ≤ x.toInt ∧ x.toInt < 64
    · simp only [ite_eq_left ((stops x).mpr last), ite_eq_left last, low_value]
    · have more : ¬ done (x.sshiftRight 7) (low x) = true := mt (stops x).mp last
      have smaller : -(128 ^ k * 64) ≤ (x.sshiftRight 7).toInt ∧
          (x.sshiftRight 7).toInt < 128 ^ k * 64 := by
        rw [Int.pow_succ, Int.mul_right_comm _ 128 64] at fits
        rw [shifted]
        omega
      simp only [ite_eq_right more, ite_eq_right last, continued]
      rw [ih _ _ smaller, shifted, List.append_assoc, List.singleton_append]

/-- Every input bit pattern terminates. The old output is a prefix and the
    exact appended bytes decode back to the signed value and original bits,
    consuming none of the arbitrary following stream. -/
theorem write_read (x : BitVec 32) (prior tail : Bytes) :
    ∃ out, write 5 prior x = some out ∧
      out = prior ++ KernelStack.signed 5 x.toInt ∧
      Bounded 5 (out.drop prior.length) ∧
      signedConst false (out.drop prior.length ++ tail) = some (x.toInt, tail) ∧
      BitVec.ofInt 32 x.toInt = x := by
  have range : -2147483648 ≤ x.toInt ∧ x.toInt < 2147483648 :=
    ⟨BitVec.le_toInt x, BitVec.toInt_lt⟩
  have fits : -17179869184 ≤ x.toInt ∧ x.toInt < 17179869184 := by omega
  refine ⟨_, emits 4 prior x fits, rfl, ?_, ?_, BitVec.ofInt_toInt⟩
  · rw [List.drop_left]
    exact signedBounds 4 x.toInt
  · rw [List.drop_left]
    exact read32 x.toInt tail range

#print axioms write_read
end CoreBytes.Codec.RustI32
