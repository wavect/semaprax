namespace CoreBytes.Codec.RustI64

abbrev write := @RustSigned.write 64

/-- Every input bit pattern terminates. The old output is a prefix and the
    exact appended bytes decode back to the signed value and original bits,
    consuming none of the arbitrary following stream. -/
theorem write_read (x : BitVec 64) (prior tail : Bytes) :
    ∃ out, write 10 prior x = some out ∧
      out = prior ++ KernelStack.signed 10 x.toInt ∧
      Bounded 10 (out.drop prior.length) ∧
      signedConst true (out.drop prior.length ++ tail) = some (x.toInt, tail) ∧
      BitVec.ofInt 64 x.toInt = x := by
  have range : -9223372036854775808 ≤ x.toInt ∧ x.toInt < 9223372036854775808 :=
    ⟨BitVec.le_toInt x, BitVec.toInt_lt⟩
  have fits : -590295810358705651712 ≤ x.toInt ∧ x.toInt < 590295810358705651712 := by omega
  refine ⟨_, RustSigned.emits (Or.inr rfl) 9 prior x fits, rfl, ?_, ?_, BitVec.ofInt_toInt⟩
  · rw [List.drop_left]
    exact signedBounds 9 x.toInt
  · rw [List.drop_left]
    exact read64 x.toInt tail range

#print axioms write_read
end CoreBytes.Codec.RustI64
