namespace CoreBytes.Codec

private def opcode (nested : List Op → Option Bytes) (op : Op) : Option Bytes :=
  match op with
  | .branch none yes [] => do
    let a ← nested yes
    pure ([4,64] ++ a ++ [11])
  | .branch (some t) yes no => do
    guard (lane t)
    let a ← nested yes
    let b ← nested no
    pure ([4,t] ++ a ++ [5] ++ b ++ [11])
  | _ => do
    let (b, args) ← atom op
    pure (b :: args)

-- Fuel bounds structural descent during serialization. Reader fuel is
-- independently bounded below by the length of the resulting byte stream.
def stream : Nat → List Op → Option Bytes
  | 0, _ => none
  | _+1, [] => some []
  | k+1, op :: rest => do
    let front ← opcode (stream k) op
    let more ← stream k rest
    return front ++ more

def Decodes (ops : List Op) (code : Bytes) : Prop :=
  ∀ (fuel stop : Nat) (tail : Bytes), code.length < fuel → (stop = 5 ∨ stop = 11) →
    instructions fuel stop (code ++ stop :: tail) = some (ops, tail)

private theorem next {op b bytes ops more}
    (read : b ≠ 4 ∧ b ≠ 5 ∧ b ≠ 11 ∧ ∀ tail, plain b (bytes ++ tail) = some (op, tail))
    (rest : Decodes ops more) : Decodes (op :: ops) ((b :: bytes) ++ more) := by
  rintro (_|n) stop tail enough endTag
  · omega
  simp only [List.length_append, List.length_cons] at enough
  obtain ⟨structured, ne5, ne11, operand⟩ := read
  have diff : b ≠ stop := by omega
  simp [List.append_assoc, instructions, diff, structured, operand, rest n stop tail (by omega) endTag]

private theorem guardBranch {yes a ops more} (first : Decodes yes a)
    (rest : Decodes ops more) :
    Decodes (.branch none yes [] :: ops) (([4,64] ++ a ++ [11]) ++ more) := by
  rintro (_|n) stop tail enough endTag
  · omega
  simp at enough
  have diff : 4 ≠ stop := by omega
  have f := first n 11 (more ++ stop :: tail) (by omega) (.inr rfl)
  have g := rest n stop tail (by omega) endTag
  simp [List.append_assoc, instructions, diff, f, g]

private theorem valueBranch {t yes no a b ops more} (tag : lane t = true)
    (first : Decodes yes a) (second : Decodes no b) (rest : Decodes ops more) :
    Decodes (.branch (some t) yes no :: ops) (([4,t] ++ a ++ [5] ++ b ++ [11]) ++ more) := by
  rintro (_|n) stop tail enough endTag
  · omega
  simp at enough
  have diff : 4 ≠ stop := by omega
  have ne : t ≠ 64 := by intro h; subst t; contradiction
  have f := first n 5 (b ++ 11 :: (more ++ stop :: tail)) (by omega) (.inl rfl)
  have g := second n 11 (more ++ stop :: tail) (by omega) (.inr rfl)
  have h := rest n stop tail (by omega) endTag
  simp [List.append_assoc, instructions, diff, ne, tag, guard, f, g, h]

theorem decodeStream (r : Reads) {fuel ops code} (built : stream fuel ops = some code) :
    Decodes ops code := by
  induction fuel generalizing ops code with
  | zero => contradiction
  | succ k ih =>
    cases ops with
    | nil =>
      cases Option.some.inj built
      rintro (_|n) stop tail enough _
      · omega
      simp [instructions]
    | cons op ops =>
      rw [stream] at built
      obtain ⟨front, header, body⟩ := Option.bind_eq_some_iff.mp built
      obtain ⟨more, suffix, eq⟩ := Option.bind_eq_some_iff.mp body
      cases Option.some.inj eq
      have rest := ih suffix
      cases op with
      | branch tag yes no =>
        cases tag with
        | none =>
          cases no with
          | cons => contradiction
          | nil =>
            simp [opcode, Option.bind_eq_some_iff] at header
            obtain ⟨a, read, rfl⟩ := header
            exact guardBranch (ih read) rest
        | some t =>
          by_cases valid : lane t = true
          · simp [opcode, valid, guard, Option.bind_eq_some_iff] at header
            obtain ⟨a, read, b, other, rfl⟩ := header
            simpa [List.append_assoc] using valueBranch valid (ih read) (ih other) rest
          · simp [opcode, valid, guard, Option.bind_eq_some_iff] at header
      | globalGet =>
        cases Option.some.inj header
        exact next (readAtom r (op := .globalGet) (b := 35) (bytes := [0]) rfl) rest
      | globalSet =>
        cases Option.some.inj header
        exact next (readAtom r (op := .globalSet) (b := 36) (bytes := [0]) rfl) rest
      | _ =>
        obtain ⟨⟨b,args⟩, get, eq⟩ := Option.bind_eq_some_iff.mp header
        cases Option.some.inj eq
        exact next (readAtom r get) rest

end CoreBytes.Codec
