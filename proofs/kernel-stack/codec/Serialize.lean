namespace CoreBytes.Codec

-- No decoder call is part of the writer. Static checks use the source
-- operations before serialization. The encoder can refuse an image.
def encode (fuel : Nat) (m : Image) : Option Bytes := do
  let declared := m.funcs.map sigOf
  let table := (hostSigs ++ declared).eraseDups
  guard (supported declared m.entry)
  let types ← typeBytes table
  let ids ← indexBytes table declared
  let exports ← exportBytes m.entry
  let bodies ← typedBodies fuel (hostSigs ++ declared.dropLast) m.entry m.funcs
  guard (bodies.length < 4294967296)
  let code := KernelStack.count bodies.length ++ bodies.flatMap KernelStack.vec
  let raw := envelope types importBytes ids exports code
  guard (inProfile raw)
  return raw

theorem encodeRead {fuel m raw} (h : encode fuel m = some raw) : decode raw = some m := by
  unfold encode at h
  dsimp only at h
  by_cases allowed : supported (m.funcs.map sigOf) m.entry = true
  · simp only [allowed, guard, ite_true, Option.bind_eq_bind, Option.bind_some, pure] at h
    obtain ⟨types, tys, rest⟩ := Option.bind_eq_some_iff.mp h
    obtain ⟨indices, idx, rest⟩ := Option.bind_eq_some_iff.mp rest
    obtain ⟨exports, ex, rest⟩ := Option.bind_eq_some_iff.mp rest
    obtain ⟨bodies, wrote, rest⟩ := Option.bind_eq_some_iff.mp rest
    obtain ⟨len, bounds, fs⟩ := typedRead wrote
    obtain ⟨ids, parsed, mapped⟩ := indexRead idx
    simp only [Option.bind_eq_some_iff, Option.some.injEq] at rest
    obtain ⟨_, hlen, _, hfit, rfl⟩ := rest
    split at hlen <;> try contradiction
    rename_i count
    split at hfit <;> try contradiction
    rename_i fit
    have read := vectorRead bodies [] count bounds
    rw [List.append_nil] at read
    exact envelopeRead fit allowed (typeRead tys) importRead parsed mapped rfl
      (exportRead ex) (by simp [complete, read]) (by simpa using len) fs
  · simp [allowed, guard] at h
    contradiction

end CoreBytes.Codec
