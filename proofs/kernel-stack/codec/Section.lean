namespace CoreBytes.Codec

-- Return the actual bytes of section 10, including its length prefix.
-- This locates the section. Module validity is checked by CoreBytes.decode.
def sectionOf (raw : Bytes) : Option Bytes := do
  let 0 :: 97 :: 115 :: 109 :: 1 :: 0 :: 0 :: 0 :: bs := raw | none
  let (_, bs) ← readSection 1 bs
  let (_, bs) ← readSection 2 bs
  let (_, bs) ← readSection 3 bs
  let (_, bs) ← readSection 6 bs
  let (_, bs) ← readSection 7 bs
  let (_, []) ← readSection 10 bs | none
  return bs

def localBytes (t : Nat) : Bytes := [1,t]

def writeBody (fuel : Nat) (f : Func) : Option Bytes := do
  guard (f.locals.length < 4294967296 ∧ f.locals.all lane)
  let ops ← stream fuel f.code
  let raw := KernelStack.count f.locals.length ++
    f.locals.flatMap localBytes ++ (ops ++ [11])
  guard (raw.length < 4294967296)
  return raw

def writeBodies (fuel : Nat) : List Func → Option (List Bytes)
  | [] => some []
  | f :: fs => do
    let body ← writeBody fuel f
    let rest ← writeBodies fuel fs
    return body :: rest

def codeSection (fuel : Nat) (m : Image) : Option Bytes := do
  let bodies ← writeBodies fuel m.funcs
  guard (bodies.length < 4294967296)
  let payload := KernelStack.count bodies.length ++ bodies.flatMap KernelStack.vec
  guard (payload.length < 4294967296)
  return KernelStack.frameSection 10 payload

def readBody (bytes : Bytes) : Option (List Nat × List Op) := do
  let (locals, ops) ← items localGroup bytes
  let code ← complete (instructions ops.length 11) ops
  return (locals, code)

private theorem localRound (locals tail : Bytes)
    (bound : locals.length < 4294967296) (valid : locals.all lane = true) :
    items localGroup (KernelStack.count locals.length ++ locals.flatMap localBytes ++ tail)
      = some (locals, tail) := by
  have enough : locals.length ≤ (locals.flatMap localBytes).length := by
    clear bound valid
    induction locals with
    | nil => exact Nat.le_refl _
    | cons t ts ih =>
      simp [localBytes] at ih ⊢
      omega
  have ok : ∀ t ∈ locals, ∀ rest, localGroup (localBytes t ++ rest) = some (id t, rest) := by
    intro t ht rest
    have tag := List.all_eq_true.mp valid t ht
    have one : u32 (localBytes t ++ rest) = some (1, t :: rest) := rfl
    simp [localGroup, one, tag, guard]
  simpa using readItems readU32 localGroup localBytes id locals tail bound enough ok

theorem operands : Reads := ⟨readU32, read32, read64⟩

theorem roundTrip {fuel ops code} (built : stream fuel ops = some code) :
    Decodes ops code := decodeStream operands built

theorem framed {fuel f bytes} (built : writeBody fuel f = some bytes) :
    bytes.length < 4294967296 ∧ readBody bytes = some (f.locals, f.code) := by
  simp [writeBody, guard, Option.bind_eq_some_iff] at built
  obtain ⟨⟨size, valid⟩, ops, enc, bound, rfl⟩ := built
  refine ⟨by simpa using bound, ?_⟩
  have run := roundTrip enc (ops ++ [11]).length 11 [] (by simp) (.inr rfl)
  have locals := localRound _ (ops ++ [11]) size (List.all_eq_true.mpr valid)
  rw [List.append_assoc] at locals
  simp only [readBody, locals, Option.bind_eq_bind, Option.bind_some,
    complete, run]
  rfl

end CoreBytes.Codec
