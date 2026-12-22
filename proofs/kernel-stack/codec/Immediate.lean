/- The independent reader consumes one complete canonical LEB immediate.
   No assumption about the suffix (including its validity as bytes) is needed. -/
namespace CoreBytes.Codec

-- A continuation is canonical iff any sign-extension limb is necessary.
private theorem continuation {s : Bool} {fuel low : Nat} {rest tail : Bytes} {hi : Int}
    (read : leb s fuel rest = some (hi, tail))
    (zero : hi ≠ 0 ∨ (s = true ∧ low ≥ 64))
    (ones : hi ≠ -1 ∨ low < 64) :
    leb s (fuel + 1) ((128 + low) :: rest) = some (hi * 128 + Int.ofNat low, tail) := by
  have large : ¬ 128 + low < 128 := by omega
  simp [leb, large, read, guard, zero, ones]

private theorem readUnsigned (k n : Nat) (tail : Bytes) (h : n < 128 ^ (k + 1)) :
    leb false (k + 1) (KernelStack.unsigned (k + 1) n ++ tail) = some ((n : Int), tail) := by
  induction k generalizing n with
  | zero =>
    have small : n < 128 := h
    simp [KernelStack.unsigned, small, leb]
  | succ k ih =>
    rw [KernelStack.unsigned]
    split
    · rename_i small
      simp [leb, small]
    · rw [List.cons_append]
      rw [Nat.pow_succ] at h
      have read := ih (n / 128) (by omega)
      rw [continuation (low := n % 128) read (.inl (by omega)) (.inl (by omega))]
      simp
      omega

private theorem terminal (k : Nat) (n : Int) (tail : Bytes) (small : -64 ≤ n ∧ n < 64) :
    leb true (k + 1) ((n % 128).toNat :: tail) = some (n, tail) := by
  have lt : (n % 128).toNat < 128 := by omega
  simp [leb, lt]
  split <;> omega

private theorem readSigned (k : Nat) (n : Int) (tail : Bytes)
    (h : -(128 ^ k * 64) ≤ n ∧ n < 128 ^ k * 64) :
    leb true (k + 1) (KernelStack.signed (k + 1) n ++ tail) = some (n, tail) := by
  induction k generalizing n with
  | zero =>
    have small : -64 ≤ n ∧ n < 64 := h
    rw [KernelStack.signed]
    rw [ite_eq_left small]
    exact terminal 0 n tail small
  | succ k ih =>
    rw [KernelStack.signed]
    split
    · rename_i small
      exact terminal (k + 1) n tail small
    · rw [List.cons_append]
      rw [Int.pow_succ, Int.mul_right_comm _ 128 64] at h
      have read := ih (n / 128) (by omega)
      rw [continuation (low := (n % 128).toNat) read (by simp; omega) (by omega)]
      simp
      omega

private theorem finishWord (n : Int) (raw tail : Bytes) (limit : n < 4294967296)
    (read : leb false 5 raw = some (n, tail)) : u32 raw = some (n.toNat, tail) := by
  simp [u32, read, limit, guard]

theorem readU32 (n : Nat) (tail : Bytes) (h : n < 4294967296) :
    u32 (KernelStack.unsigned 5 n ++ tail) = some (n, tail) := by
  exact finishWord n _ tail (by omega) (readUnsigned 4 n tail (Nat.lt_trans h (by decide)))

theorem read32 (n : Int) (tail : Bytes) (h : -2147483648 ≤ n ∧ n < 2147483648) :
    signedConst false (KernelStack.signed 5 n ++ tail) = some (n, tail) := by
  have read := readSigned 4 n tail (by change -17179869184 ≤ n ∧ n < 17179869184; omega)
  simp [signedConst, read, h, guard]

theorem read64 (n : Int) (tail : Bytes) (h : -9223372036854775808 ≤ n ∧ n < 9223372036854775808) :
    signedConst true (KernelStack.signed 10 n ++ tail) = some (n, tail) := by
  have read := readSigned 9 n tail (by change -590295810358705651712 ≤ n ∧ n < 590295810358705651712; omega)
  simp [signedConst, read, h, guard]


-- Byte and length bounds hold even when the caller supplied too little
-- fuel to represent its number. Round trips above require the width bounds.
def Bounded (cap : Nat) (bs : Bytes) : Prop :=
  0 < bs.length ∧ bs.length ≤ cap ∧ ∀ b ∈ bs, b < 256

private theorem nextImmediate {k b : Nat} {bs : Bytes} (small : b < 256) (ih : Bounded k bs) :
    Bounded (k+1) (b :: bs) := by
  obtain ⟨_, len, members⟩ := ih
  refine ⟨Nat.succ_pos _, Nat.succ_le_succ len, ?_⟩
  intro a ha
  rcases List.mem_cons.mp ha with rfl | rest
  · exact small
  · exact members a rest

theorem unsignedBounds (k n : Nat) : Bounded (k+1) (KernelStack.unsigned (k+1) n) := by
  induction k generalizing n with
  | zero =>
    simp only [KernelStack.unsigned]
    split <;> simp [Bounded] <;> omega
  | succ k ih =>
    rw [KernelStack.unsigned]
    split
    · simp [Bounded]; omega
    · exact nextImmediate (by omega) (ih _)

theorem signedBounds (k : Nat) (n : Int) : Bounded (k+1) (KernelStack.signed (k+1) n) := by
  induction k generalizing n with
  | zero =>
    simp only [KernelStack.signed]
    split <;> simp [Bounded] <;> omega
  | succ k ih =>
    rw [KernelStack.signed]
    split
    · simp [Bounded]; omega
    · exact nextImmediate (by omega) (ih _)

-- Check the actual limbs at the sign transition and the three width limits.
theorem edgeEncodings :
    KernelStack.unsigned 5 4294967295 = [255,255,255,255,15] ∧
    KernelStack.signed 5 (-65) = [191,127] ∧ KernelStack.signed 5 (-64) = [64] ∧
    KernelStack.signed 5 63 = [63] ∧ KernelStack.signed 5 64 = [192,0] ∧
    KernelStack.signed 5 (-2147483648) = [128,128,128,128,120] ∧
    KernelStack.signed 5 2147483647 = [255,255,255,255,7] ∧
    KernelStack.signed 10 (-9223372036854775808) = [128,128,128,128,128,128,128,128,128,127] ∧
    KernelStack.signed 10 9223372036854775807 = [255,255,255,255,255,255,255,255,255,0] := by
  decide

theorem rejectedImmediates :
    u32 [128] = none ∧ u32 [128,0] = none ∧ signedConst false [255,127] = none ∧
    u32 (KernelStack.unsigned 5 4294967296) = none ∧
    signedConst false (KernelStack.signed 5 2147483648) = none ∧
    signedConst false (KernelStack.signed 5 (-2147483649)) = none ∧
    signedConst true (KernelStack.signed 10 9223372036854775808) = none ∧
    signedConst true (KernelStack.signed 10 (-9223372036854775809)) = none := by
  decide

end CoreBytes.Codec
