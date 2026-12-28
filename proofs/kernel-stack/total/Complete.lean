namespace CoreBytes.StackProof
open Kernel0 KernelStack Bridge Bridge.Build CoreBytes.Codec

variable {inline : Bool}

def sufficient (fuel : Nat) (m : Image) : Bool :=
  7 + m.funcs.length < 4294967296 &&
    (m.funcs.map fun f => f.params.length).sum ≤ 1048576 &&
    m.funcs.all (fun f => f.params.length + f.locals.length < 4294967296) &&
    m.funcs.all (fun f => weight f.code < fuel) &&
    (projected m).length ≤ 1048576

theorem sufficient_iff {fuel m} : sufficient fuel m = true ↔ Capacity fuel m := by
  simp only [sufficient, Bool.and_eq_true, decide_eq_true_eq, List.all_eq_true]
  constructor
  · rintro ⟨⟨⟨⟨n,p⟩,s⟩,d⟩,b⟩
    exact ⟨n,p,s,d,b⟩
  · rintro ⟨n,p,s,d,b⟩
    exact ⟨⟨⟨⟨n,p⟩,s⟩,d⟩,b⟩

theorem emits {P main fuel} (ok : admit P main = true)
    (room : sufficient fuel (image P main inline) = true) :
    compileFile fuel P main inline = some (projected (image P main inline)) := by
  simp [compileFile, buildImage, ok, completeImage ok (sufficient_iff.mp room)]

-- There is no success, evaluation, layout, byte or execution premise.
theorem completeProgram {P main fuel ranks} (ok : admit P main = true)
    (room : sufficient fuel (image P main inline) = true)
    (ranked : Budgeted P main ranks = true) :
    ∃ bytes r o, compileFile fuel P main inline = some bytes ∧ decode bytes = some (image P main inline) ∧
      Eval P [] (.call main []) r ∧ Reaches P (.call main []) r ∧ MatchesResult r o ∧
      ∃ k, ∀ n ≥ k, ∀ d, runFile bytes n d = some o := by
  have file := emits ok room
  obtain ⟨r,o,answer⟩ := compiled file ranked
  exact ⟨_,r,o,file,(compileRead file).2,answer⟩

#print axioms Typed.prefixCheck
#print axioms Typed.check
#print axioms weight_le
#print axioms bodyLength
#print axioms Above.append
#print axioms aboveLower
#print axioms aboveArgs
#print axioms initialAccess
#print axioms payloadTyped
#print axioms unframe
#print axioms ordinary
#print axioms resetReady
#print axioms staticAcceptance
#print axioms Capacity.body
#print axioms supportedImage
#print axioms allAllowed
#print axioms streamTotal
#print axioms bodyTotal
#print axioms headerTotal
#print axioms completeImage
#print axioms sufficient_iff
#print axioms emits
#print axioms completeProgram
end CoreBytes.StackProof
