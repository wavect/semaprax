namespace CoreBytes.StackProof
open CoreBytes.Codec

private theorem joinOctets {xs ys} (x : Octets xs) (y : Octets ys) : Octets (xs ++ ys) := by
  intro b mem
  exact (List.mem_append.mp mem).elim (x b) (y b)

private theorem laneOctet {t} (tag : lane t = true) : t < 256 := by
  simp [lane] at tag
  omega

private theorem atomOctets {op b bytes} (h : atom op = some (b, bytes)) :
    Octets (b :: bytes) := by
  cases op with
  | branch => contradiction
  | globalGet | globalSet =>
    simp [atom] at h
    obtain ⟨rfl,rfl⟩ := h
    simp [Octets]
  | simple n =>
    simp [atom, small] at h
    obtain ⟨mem, rfl, rfl⟩ := h
    simp [Octets]
    omega
  | c32 n | c64 n | get n | setLocal n | tee n | call n =>
    simp [atom] at h
    obtain ⟨_, rfl, rfl⟩ := h
    intro x hx
    rcases List.mem_cons.mp hx with rfl | arg
    · decide
    first
    | exact (signedBounds 4 n).2.2 x arg
    | exact (signedBounds 9 n).2.2 x arg
    | exact (unsignedBounds 4 n).2.2 x arg

-- The extra unit of fuel lets the writer terminate on the empty suffix.
-- Every nested arm and the outer suffix are strictly lighter than their parent.
theorem streamTotal {fuel ops} (allowed : Allowed ops) (budget : weight ops < fuel) :
    stream fuel ops = some (plainStream ops) ∧ Octets (plainStream ops) := by
  induction fuel generalizing ops with
  | zero => omega
  | succ k ih =>
    cases ops with
    | nil => simp [stream, plainStream, Octets]
    | cons op rest =>
      rw [stream]
      cases op with
      | branch tag yes no =>
        rw [weight] at budget
        cases tag with
        | none =>
          rw [Allowed] at allowed
          obtain ⟨rfl, a, r⟩ := allowed
          obtain ⟨left, la⟩ := ih a (by omega)
          obtain ⟨tail, tr⟩ := ih r (by omega)
          rw [plainStream]
          refine ⟨by simp [opcode, left, tail], ?_⟩
          exact joinOctets (joinOctets (joinOctets (by simp [Octets]) la) (by simp [Octets])) tr
        | some t =>
          rw [Allowed] at allowed
          obtain ⟨tag, a, b, r⟩ := allowed
          obtain ⟨left, la⟩ := ih a (by omega)
          obtain ⟨right, rb⟩ := ih b (by omega)
          obtain ⟨tail, tr⟩ := ih r (by omega)
          rw [plainStream]
          refine ⟨by simp [opcode, tag, guard, left, right, tail], ?_⟩
          have head : Octets [4,t] := by simp [Octets, laneOctet tag]
          have first := joinOctets (joinOctets head la) (show Octets [5] by simp [Octets])
          exact joinOctets (joinOctets (joinOctets first rb) (by simp [Octets])) tr
      | _ =>
        simp only [weight] at budget
        simp only [Allowed] at allowed
        obtain ⟨a, r⟩ := allowed
        obtain ⟨⟨b,args⟩, h⟩ := Option.isSome_iff_exists.mp a
        obtain ⟨tail, tr⟩ := ih r (by omega)
        simp only [plainStream]
        refine ⟨by simp [opcode, h, tail], ?_⟩
        simpa [h] using joinOctets (atomOctets h) tr

private theorem localOctets {locals : List Nat} (tags : locals.all lane = true) :
    Octets (locals.flatMap localBytes) := by
  intro b mem
  obtain ⟨t, atIndex, inGroup⟩ := List.mem_flatMap.mp mem
  have bound := laneOctet (List.all_eq_true.mp tags t atIndex)
  simp [localBytes] at inGroup
  omega

theorem bodyTotal {fuel f} (ops : Allowed f.code) (tags : f.locals.all lane = true)
    (count : f.locals.length < 4294967296) (size : (plainBody f).length < 4294967296)
    (budget : weight f.code < fuel) :
    writeBody fuel f = some (plainBody f) ∧ Octets (plainBody f) := by
  obtain ⟨written, bytes⟩ := streamTotal ops budget
  constructor
  · simp [plainBody] at size
    simp [writeBody, guard, count, tags, written, plainBody, size]
  · have prefixBytes : Octets (KernelStack.count f.locals.length) :=
      (unsignedBounds 4 _).2.2
    exact joinOctets (joinOctets prefixBytes (localOctets tags))
      (joinOctets bytes (by simp [Octets]))

-- The strict budget is needed even for a single atom. Invalid branches
-- and out-of-range operands are refused despite their projection existing.
example : writeBody 1 ⟨[],126,[],[.c64 7]⟩ = none := by decide
example : writeBody 2 ⟨[],126,[],[.c64 7]⟩ = some [0,66,7,11] := by decide
example : writeBody 4 ⟨[],126,[126],[.branch (some 126) [.c64 64] [.c64 (-65)]]⟩ =
    some [1,1,126,4,126,66,192,0,5,66,191,127,11,11] := by decide
example : writeBody 4 ⟨[],126,[],[.branch none [] [.c64 1]]⟩ = none := by decide
example : writeBody 4 ⟨[],126,[],[.branch (some 0) [] []]⟩ = none := by decide
example : writeBody 4 ⟨[],126,[],[.call 4294967296]⟩ = none := by decide
example : writeBody 4 ⟨[],126,[255],[.c64 1]⟩ = none := by decide

end CoreBytes.StackProof
