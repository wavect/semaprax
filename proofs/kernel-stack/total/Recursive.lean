namespace CoreBytes.StackProof
open Kernel0 KernelStack Bridge Bridge.Build Codec

variable {inline : Bool}

-- A completed source check supplies a finite evaluation derivation even
-- when the call graph contains cycles. Hardware-independent source fuel
-- and serializer fuel need not coincide. The target still checks depth.
theorem recursiveProgram {P main fuel evalFuel out}
    (ok : admit P main = true) (room : sufficient fuel (image P main inline) = true)
    (ev : evaluateMain P main evalFuel = some out) :
    ∃ bytes r o, compileFile fuel P main inline = some bytes ∧ decode bytes = some (image P main inline) ∧
      observed r = out ∧ Eval P [] (.call main []) r ∧ Reaches P (.call main []) r ∧
      (MatchesResult r o ∨ Limit o) ∧
      ∃ k, ∀ n ≥ k, ∀ d, runFile bytes n d = some o := by
  obtain ⟨⟨r, derivation⟩, _, eq⟩ := Option.map_eq_some_iff.mp ev
  obtain ⟨admitted, entry⟩ := admit_iff.mp ok
  have file := emits ok room
  have decoded := (compileRead file).2
  obtain ⟨o, answer, run⟩ :=
    exportedImage (wrapper P main inline) entry (simulation (linked admitted) derivation)
  refine ⟨_, r, o, file, decoded, eq, derivation, ?_, answer, ofImage decoded (wrapper P main inline) run⟩
  simpa [close, substEnvAt] using source_steps derivation

-- A single completed run suffices to identify the eventual observation.
-- Compare at the larger budget, then retain the measured budget itself as
-- the threshold for all later invocations, including a nonzero initial depth.
theorem recursiveMatches {P main fuel evalFuel out runFuel report}
    (ok : admit P main = true) (room : sufficient fuel (image P main inline) = true)
    (ev : evaluateMain P main evalFuel = some out)
    (seen : runFile (projected (image P main inline)) runFuel 0 = some report)
    (within : ¬ Limit report) :
    ∃ bytes r, compileFile fuel P main inline = some bytes ∧ decode bytes = some (image P main inline) ∧
      observed r = out ∧ Eval P [] (.call main []) r ∧ Reaches P (.call main []) r ∧
      MatchesResult r report ∧
      ∃ k, ∀ n ≥ k, ∀ d, runFile bytes n d = some report := by
  obtain ⟨bytes, r, o, file, decoded, eq, derivation, steps, answer, k, run⟩ :=
    recursiveProgram ok room ev
  have exactBytes := Option.some.inj (file.symm.trans (emits ok room))
  subst bytes
  have same := moreFuel _ _ (Nat.le_max_right k runFuel) report seen
  have agrees := Option.some.inj ((run _ (Nat.le_max_left k runFuel) 0).symm.trans same)
  subst o
  refine ⟨_, r, file, decoded, eq, derivation, steps, answer.resolve_right within, runFuel, ?_⟩
  intro n enough d
  rw [file_reset]
  exact moreFuel _ _ enough report seen

#print axioms recursiveProgram
#print axioms recursiveMatches
end CoreBytes.StackProof
