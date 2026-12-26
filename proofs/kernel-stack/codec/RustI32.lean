namespace CoreBytes.Codec.RustI32

abbrev write := @RustSigned.write 32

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
  refine ⟨_, RustSigned.emits (Or.inl rfl) 4 prior x fits, rfl, ?_, ?_, BitVec.ofInt_toInt⟩
  · rw [List.drop_left]
    exact signedBounds 4 x.toInt
  · rw [List.drop_left]
    exact read32 x.toInt tail range

#print axioms write_read
end CoreBytes.Codec.RustI32
