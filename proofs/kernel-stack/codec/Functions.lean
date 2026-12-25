namespace CoreBytes.Codec

def sigOf (f : Func) : Sig := (f.params, some f.ret)

-- Match the profile's two kinds of body on the original operations.
-- The wrapper resets the global and invokes an internal zero-argument
-- function. All other bodies protect their result slot and stack frame.
private def staticBody (targets : List Sig) (wrapper : Bool) (f : Func) (size : Nat) :
    Option Unit := do
  if wrapper then
    guard (sigOf f == mainSig && f.locals.isEmpty)
    let [.c32 0, .globalSet, .call dest] := f.code | none
    guard (7 ≤ dest && targets[dest]? == some mainSig)
  else
    guard (f.locals.head? == some f.ret)
    let (ops, checks) ← payload f.params.length f.code
    let final ← stackTypes 1 targets f.params.length (f.params ++ f.locals) size ops []
    guard (final == [f.ret])
    let after ← stackTypes 2 targets f.params.length (f.params ++ f.locals) size checks []
    guard (after == [])

-- Subtract exactly the encoded local vector. The remaining byte count
-- includes the end marker and is the decoder's stack-checking fuel.
private def typedBody (fuel : Nat) (targets : List Sig) (wrapper : Bool) (f : Func) :
    Option Bytes := do
  let body ← writeBody fuel f
  let header := KernelStack.count f.locals.length ++ f.locals.flatMap localBytes
  staticBody targets wrapper f (body.length - header.length)
  return body

private def writeFrom (fuel : Nat) (targets : List Sig) (entry : Nat) :
    Nat → List Func → Option (List Bytes)
  | _, [] => some []
  | i, f :: fs => do
    let body ← typedBody fuel targets (7 + i == entry) f
    let rest ← writeFrom fuel targets entry (i+1) fs
    return body :: rest

def typedBodies (fuel : Nat) (targets : List Sig) (entry : Nat) (fs : List Func) :
    Option (List Bytes) := writeFrom fuel targets entry 0 fs

private theorem typedOne {fuel targets wrapper f body}
    (h : typedBody fuel targets wrapper f = some body) :
    body.length < 4294967296 ∧ functionBody targets wrapper (sigOf f) body = some f := by
  simp only [typedBody, Option.bind_eq_bind, Option.bind_eq_some_iff, pure, Option.some.injEq] at h
  obtain ⟨b, wrote, u, ok, rfl⟩ := h
  refine ⟨(framed wrote).1, ?_⟩
  simp [writeBody, guard, Option.bind_eq_some_iff] at wrote
  obtain ⟨⟨size, valid⟩, ops, enc, _, rfl⟩ := wrote
  have run := roundTrip enc (ops ++ [11]).length 11 [] (by simp) (.inr rfl)
  have locals := localRound _ (ops ++ [11]) size (List.all_eq_true.mpr valid)
  have done : complete (instructions (ops ++ [11]).length 11) (ops ++ [11]) = some f.code := by
    simp only [complete, run, Option.bind_eq_bind, Option.bind_some]
    rfl
  rw [← List.append_assoc, List.length_append, Nat.add_sub_cancel_left] at ok
  rw [List.append_assoc] at locals
  simp only [sigOf, functionBody, locals, done, Option.bind_eq_bind, Option.bind_some]
  cases wrapper <;> simp [staticBody, sigOf, guard, Option.bind_eq_some_iff] at ok ⊢
  · exact ok
  · cases f
    split at ok <;> simp_all

private theorem readFrom {fuel targets entry i fs bodies}
    (h : writeFrom fuel targets entry i fs = some bodies) :
    bodies.length = fs.length ∧ (∀ b ∈ bodies, b.length < 4294967296) ∧
      (((fs.map sigOf).zip bodies).zipIdx i).mapM
        (fun ((sig, body), j) => functionBody targets (7 + j == entry) sig body) = some fs := by
  induction fs generalizing bodies i with
  | nil =>
    cases Option.some.inj h
    exact ⟨rfl, by simp, rfl⟩
  | cons f fs ih =>
    simp [writeFrom, Option.bind_eq_some_iff] at h
    obtain ⟨b, hb, bs, rest, rfl⟩ := h
    obtain ⟨bound, read⟩ := typedOne hb
    obtain ⟨len, bounds, reads⟩ := ih rest
    refine ⟨by simp [len], by simpa [bound] using bounds, ?_⟩
    simp [List.zipIdx_cons, List.mapM_cons, read, reads]

theorem typedRead {fuel targets entry fs bodies}
    (h : typedBodies fuel targets entry fs = some bodies) :
    bodies.length = fs.length ∧ (∀ b ∈ bodies, b.length < 4294967296) ∧
      (((fs.map sigOf).zip bodies).zipIdx.mapM fun ((sig, body), i) =>
        functionBody targets (7 + i == entry) sig body) = some fs :=
  readFrom h

-- A byte-encodable stream can still violate the ABI or stack discipline.
private def sampleFunc (body : List Op) (slot : Nat := 0) : Func :=
  ⟨[],126,[126],
    [.globalGet, .c32 1, .simple 106, .globalSet, .globalGet, .c32 256,
     .simple 75, .branch none [.c32 18, .call 6, .simple 0] []] ++ body ++
    [.setLocal slot, .globalGet, .c32 1, .simple 107, .globalSet, .get 0]⟩

-- The clauses of `ensures` can read the result slot and report clause 2 only.
private def sampleCheck (clause : Int) (body : List Op := [.c64 7]) : Func :=
  let f := sampleFunc body
  { f with code := f.code.take (f.code.length - 5) ++
      [.get 0, .c64 7, .simple 81, .simple 69, .branch none [.c32 clause, .call 6, .simple 0] []] ++
      f.code.drop (f.code.length - 5) }

private def resetFunc (dest : Nat) : Func := ⟨[],126,[],[.c32 0, .globalSet, .call dest]⟩

example : (typedBodies 22 (hostSigs ++ [mainSig]) 8
    [sampleFunc [.c64 7], resetFunc 7]).isSome = true := by decide
example : typedBodies 22 (hostSigs ++ [mainSig]) 8
    [sampleFunc [.c32 1], resetFunc 7] = none := by decide
example : typedBodies 22 (hostSigs ++ [mainSig]) 8
    [sampleFunc [.c64 7] 1, resetFunc 7] = none := by decide
example : typedBodies 22 (hostSigs ++ [mainSig]) 8
    [sampleFunc [.get 0], resetFunc 7] = none := by decide
example : typedBodies 22 (hostSigs ++ [mainSig]) 8
    [sampleFunc [.c64 7], resetFunc 8] = none := by decide
example : (typedBodies 26 (hostSigs ++ [mainSig]) 8
    [sampleCheck 2, resetFunc 7]).isSome = true := by decide
example : typedBodies 26 (hostSigs ++ [mainSig]) 8
    [sampleCheck 1, resetFunc 7] = none := by decide
example : typedBodies 26 (hostSigs ++ [mainSig]) 8
    [sampleCheck 18, resetFunc 7] = none := by decide
-- Isolate the target lower bound from the target signature check.
example : typedBodies 5 (List.replicate 7 mainSig) 7 [resetFunc 6] = none := by decide
example : typedBodies 5 (hostSigs ++ [([126], some 126)]) 7 [resetFunc 7] = none := by decide
example : typedBodies 5 (hostSigs ++ [mainSig]) 7
    [{ resetFunc 7 with locals := [126] }] = none := by decide
example : typedBodies 5 (hostSigs ++ [mainSig]) 7
    [{ resetFunc 7 with ret := 127 }] = none := by decide
example : typedBodies 5 (hostSigs ++ [mainSig]) 8 [resetFunc 7] = none := by decide
example : typedBodies 5 (hostSigs ++ [mainSig]) 7
    [⟨[],126,[],[.c32 1, .globalSet, .call 7]⟩] = none := by decide

end CoreBytes.Codec
