/- Append after codec/Immediate.lean. Model of the write_i32 and write_i64 loops.
   Assume Rust's signed to u8 truncation, arithmetic right shift and bitwise
   operations have the stated BitVec meanings. Each successful ByteOutput
   push appends one byte. This does not model allocation failure, truncation
   by a capped sink, or establish that a Rust compiler implements this model.
   No decoder or mathematical signed writer is used to choose a byte. -/
namespace CoreBytes.Codec.RustSigned

variable {w : Nat}

private def low (x : BitVec w) : BitVec 8 := x.setWidth 8 &&& 0x7f

private def done (next : BitVec w) (byte : BitVec 8) : Bool :=
  decide ((next = 0 ∧ byte &&& 0x40 = 0) ∨ (next = -1 ∧ byte &&& 0x40 ≠ 0))

/-- One unit of fuel per loop iteration, including the final push.
    Exhausting the bound without taking the break returns none. -/
def write : Nat → Bytes → BitVec w → Option Bytes
  | 0, _, _ => none
  | fuel + 1, out, value =>
    let byte := low value
    let next := value.sshiftRight 7
    let stop := done next byte
    let pushed := out ++ [(if stop then byte else byte ||| 0x80).toNat]
    if stop then some pushed else write fuel pushed next

private theorem low_value (width : w = 32 ∨ w = 64) (x : BitVec w) :
    (low x).toNat = (x.toInt % 128).toNat := by
  rw [low, BitVec.toNat_and, BitVec.toNat_setWidth]
  change ((x.toNat % 256) &&& (2 ^ 7 - 1)) = _
  rw [Nat.and_two_pow_sub_one_eq_mod, BitVec.toInt_eq_toNat_cond]
  rcases width with rfl | rfl <;> split <;> omega

private theorem shifted (x : BitVec w) :
    (x.sshiftRight 7).toInt = x.toInt / 128 := by
  exact BitVec.toInt_sshiftRight.trans (Int.shiftRight_eq_div_pow x.toInt 7)

-- Only this single-byte fact uses finite enumeration, in the kernel.
private theorem sign_bit : ∀ b : BitVec 8, (b &&& 0x40 = 0 ↔ b.toNat % 128 < 64) := by
  decide +kernel

private theorem stops (width : w = 32 ∨ w = 64) (x : BitVec w) :
    done (x.sshiftRight 7) (low x) = true ↔ -64 ≤ x.toInt ∧ x.toInt < 64 := by
  have zero : x.sshiftRight 7 = 0 ↔ x.toInt / 128 = 0 := by
    rcases width with rfl | rfl <;> rw [← BitVec.toInt_inj, shifted] <;> rfl
  have ones : x.sshiftRight 7 = -1 ↔ x.toInt / 128 = -1 := by
    rcases width with rfl | rfl <;> rw [← BitVec.toInt_inj, shifted] <;> rfl
  simp only [done, decide_eq_true_eq, zero, ones, ne_eq, sign_bit, low_value width]
  omega

private theorem continued (width : w = 32 ∨ w = 64) (x : BitVec w) :
    (low x ||| 0x80).toNat = 128 + (x.toInt % 128).toNat := by
  have small : (low x).toNat < 2 ^ 7 := by rw [low_value width]; omega
  rw [BitVec.toNat_or]
  change (low x).toNat ||| 2 ^ 7 = _
  rw [Nat.or_two_pow_eq_add_of_lt small, low_value width, Nat.add_comm] <;> rfl

-- The bound shrinks by one seven-bit limb on every continuation.
private theorem emits (width : w = 32 ∨ w = 64) (k : Nat) (out : Bytes) (x : BitVec w)
    (fits : -(128 ^ k * 64) ≤ x.toInt ∧ x.toInt < 128 ^ k * 64) :
    write (k + 1) out x = some (out ++ KernelStack.signed (k + 1) x.toInt) := by
  induction k generalizing out x with
  | zero =>
    have last : -64 ≤ x.toInt ∧ x.toInt < 64 := by simpa using fits
    rw [write, KernelStack.signed]
    simp only [ite_eq_left ((stops width x).mpr last), ite_eq_left last, low_value width]
  | succ k ih =>
    rw [write, KernelStack.signed]
    by_cases last : -64 ≤ x.toInt ∧ x.toInt < 64
    · simp only [ite_eq_left ((stops width x).mpr last), ite_eq_left last, low_value width]
    · have more : ¬ done (x.sshiftRight 7) (low x) = true := mt (stops width x).mp last
      have smaller : -(128 ^ k * 64) ≤ (x.sshiftRight 7).toInt ∧
          (x.sshiftRight 7).toInt < 128 ^ k * 64 := by
        rw [Int.pow_succ, Int.mul_right_comm _ 128 64] at fits
        rw [shifted]
        omega
      simp only [ite_eq_right more, ite_eq_right last, continued width]
      rw [ih _ _ smaller, shifted, List.append_assoc, List.singleton_append]

end CoreBytes.Codec.RustSigned
