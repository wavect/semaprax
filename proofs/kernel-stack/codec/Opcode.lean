namespace CoreBytes.Codec

-- Exact operand readers for the reference integer encoders. These
-- hypotheses are discharged in the final, closed round-trip theorem.
structure Reads : Prop where
  word : ∀ (n : Nat) (tail : Bytes), n < 4294967296 →
    u32 (KernelStack.unsigned 5 n ++ tail) = some (n, tail)
  short : ∀ (n : Int) (tail : Bytes), -2147483648 ≤ n ∧ n < 2147483648 →
    signedConst false (KernelStack.signed 5 n ++ tail) = some (n,tail)
  wide : ∀ (n : Int) (tail : Bytes), -9223372036854775808 ≤ n ∧ n < 9223372036854775808 →
    signedConst true (KernelStack.signed 10 n ++ tail) = some (n,tail)

private def small := [0,69,70,71,75,81,82,83,85,87,89,106,107,
  80,88,113,114,124,125,126,127,129,131,132,133,136]

def atom : Op → Option (Nat × Bytes)
  | .c32 x =>
    if -2147483648 ≤ x ∧ x < 2147483648 then some (65, KernelStack.signed 5 x) else none
  | .c64 x =>
    if -9223372036854775808 ≤ x ∧ x < 9223372036854775808 then
      some (66, KernelStack.signed 10 x) else none
  | .get i => if i < 4294967296 then some (32, KernelStack.unsigned 5 i) else none
  | .setLocal i => if i < 4294967296 then some (33, KernelStack.unsigned 5 i) else none
  | .tee i => if i < 4294967296 then some (34, KernelStack.unsigned 5 i) else none
  | .call i => if i < 4294967296 then some (16, KernelStack.unsigned 5 i) else none
  | .globalGet => some (35, [0])
  | .globalSet => some (36, [0])
  | .simple b => if b ∈ small then some (b, []) else none
  | .branch .. => none

theorem readAtom (r : Reads) {op b bytes} (h : atom op = some (b, bytes)) :
    b ≠ 4 ∧ b ≠ 5 ∧ b ≠ 11 ∧ ∀ tail, plain b (bytes ++ tail) = some (op, tail) := by
  cases op with
  | branch => contradiction
  | globalGet | globalSet =>
    simp [atom] at h
    obtain ⟨rfl,rfl⟩ := h
    exact ⟨by decide, by decide, by decide, fun _ => rfl⟩
  | simple n =>
    simp [atom, small] at h
    obtain ⟨mem, rfl, rfl⟩ := h
    rcases mem with (rfl|rfl|rfl|rfl|rfl|rfl|rfl|rfl|rfl|rfl|rfl|rfl|rfl|rfl|rfl|rfl|rfl|rfl|rfl|rfl|rfl|rfl|rfl|rfl|rfl|rfl) <;>
      exact ⟨by decide, by decide, by decide, fun _ => rfl⟩
  | c32 n | c64 n | get n | setLocal n | tee n | call n =>
    simp [atom] at h
    obtain ⟨bound, rfl, rfl⟩ := h
    refine ⟨by decide, by decide, by decide, fun tail => ?_⟩
    first
    | simp [plain, r.word n tail bound]
    | simp [plain, r.short n tail bound]
    | simp [plain, r.wide n tail bound]
end CoreBytes.Codec
