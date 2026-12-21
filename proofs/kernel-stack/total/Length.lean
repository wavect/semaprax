/- Each encoded instruction contributes an opcode byte. The two arms of
   a value branch are both serialized, regardless of which one runs. -/
namespace CoreBytes.StackProof
open CoreBytes.Codec

theorem weight_le {k ops code} (h : stream k ops = some code) :
    weight ops ≤ code.length := by
  induction k generalizing ops code with
  | zero => contradiction
  | succ k ih =>
    cases ops with
    | nil => simp [weight]
    | cons op ops =>
      rw [stream] at h
      obtain ⟨front, header, body⟩ := Option.bind_eq_some_iff.mp h
      obtain ⟨more, suffix, eq⟩ := Option.bind_eq_some_iff.mp body
      cases Option.some.inj eq
      have rest := ih suffix
      rw [List.length_append]
      cases op with
      | branch tag yes no =>
        rw [weight]
        cases tag with
        | none =>
          cases no with
          | cons => contradiction
          | nil =>
            simp [opcode, Option.bind_eq_some_iff] at header
            obtain ⟨a, read, rfl⟩ := header
            have left := ih read
            simp [weight]
            omega
        | some t =>
          simp [opcode, guard, Option.bind_eq_some_iff] at header
          obtain ⟨_, a, read, b, other, rfl⟩ := header
          have left := ih read
          have right := ih other
          simp
          omega
      | globalGet | globalSet =>
        cases Option.some.inj header
        simp [weight]
        omega
      | _ =>
        obtain ⟨⟨b,args⟩, _, eq⟩ := Option.bind_eq_some_iff.mp header
        cases Option.some.inj eq
        simp [weight]
        omega

-- After local declarations there is also a final end byte, even when
-- the function has no instructions.
theorem bodyLength {fuel f body} (h : writeBody fuel f = some body) :
    weight f.code ≤ body.length -
      (KernelStack.count f.locals.length ++ f.locals.flatMap localBytes).length := by
  simp [writeBody, guard, Option.bind_eq_some_iff] at h
  obtain ⟨_, ops, enc, _, rfl⟩ := h
  have enough := weight_le enc
  simp only [List.length_append, List.length_cons, List.length_nil]
  omega

example : weight [.branch (some 126) [.branch none [.simple 0] []] [.c64 2], .globalGet] =
    5 := by simp [weight]
example : (stream 4 [.branch (some 126) [.branch none [.simple 0] []] [.c64 2], .globalGet]).map
    List.length = some 12 := by decide
example : stream 4 [.branch none [] [.simple 0]] = none := by decide
example : writeBody 1 ⟨[],126,[126],[]⟩ = some [1,1,126,11] := by decide
example : writeBody 3 ⟨[],126,[],[.simple 0,.simple 0]⟩ = some [0,0,0,11] := by decide

end CoreBytes.StackProof
