namespace CoreBytes.Codec

theorem vectorRead (xs : List Bytes) (tail : Bytes)
    (bound : xs.length < 4294967296) (sizes : ∀ x ∈ xs, x.length < 4294967296) :
    items vector (KernelStack.count xs.length ++ xs.flatMap KernelStack.vec ++ tail) =
      some (xs, tail) := readVectors readU32 xs tail bound sizes

def contents (f : Func) := (f.locals, f.code)

private theorem bodiesRead {fuel fs bodies} (h : writeBodies fuel fs = some bodies) :
    (∀ x ∈ bodies, x.length < 4294967296) ∧ bodies.mapM readBody = some (fs.map contents) := by
  induction fs generalizing bodies with
  | nil =>
    cases Option.some.inj h
    exact ⟨by simp, rfl⟩
  | cons f fs ih =>
    simp [writeBodies, Option.bind_eq_some_iff] at h
    obtain ⟨b, hb, bs, rest, rfl⟩ := h
    obtain ⟨bound, read⟩ := framed hb
    obtain ⟨bounds, reads⟩ := ih rest
    exact ⟨by simpa [bound] using bounds, by simp [List.mapM_cons, read, reads, contents]⟩

-- Syntactic round trip. Code sections do not carry function signatures.
-- The decoder separately checks section order, stack types and exports.
theorem sectionRead {fuel m bytes} (h : codeSection fuel m = some bytes) (tail : Bytes) :
    ∃ payload bodies, readSection 10 (bytes ++ tail) = some (payload, tail) ∧
      complete (items vector) payload = some bodies ∧
      bodies.mapM readBody = some (m.funcs.map contents) := by
  simp [codeSection, guard, Option.bind_eq_some_iff] at h
  obtain ⟨bodies, wrote, countBound, size, rfl⟩ := h
  obtain ⟨bounds, decoded⟩ := bodiesRead wrote
  refine ⟨_, bodies, readFramedSection readU32 10 _ tail (by simpa using size), ?_, decoded⟩
  have v := vectorRead bodies [] countBound bounds
  rw [List.append_nil] at v
  simp [complete, v]

example : stream 8 [.c32 2147483648] = none := by decide
example : stream 8 [.c64 (-9223372036854775809)] = none := by decide
example : stream 8 [.get 4294967296] = none := by decide
example : stream 8 [.setLocal 4294967296] = none := by decide
example : stream 8 [.call 4294967296] = none := by decide
example : stream 8 [.simple 11] = none := by decide
example : stream 8 [.branch none [] [.simple 0]] = none := by decide
example : stream 8 [.branch (some 64) [] []] = none := by decide
example : stream 9 [.branch (some 126) [.c64 64] [.branch none [.globalGet] []]] =
    some [4,126,66,192,0,5,4,64,35,0,11,11] := by decide
example : writeBody 2 ⟨[],126,[0],[]⟩ = none := by decide
example : codeSection 4 ⟨[⟨[],126,[126],[.c64 1]⟩],7⟩ =
    some [10,8,1,6,1,1,126,66,1,11] := by decide

#print axioms readU32
#print axioms read32
#print axioms read64
#print axioms unsignedBounds
#print axioms signedBounds
#print axioms edgeEncodings
#print axioms rejectedImmediates
#print axioms readCountItems
#print axioms readItems
#print axioms readFramedSection
#print axioms readAtom
#print axioms roundTrip
#print axioms framed
#print axioms vectorRead
#print axioms sectionRead
end CoreBytes.Codec
