namespace CoreBytes.StackProof
open Kernel0 KernelStack Bridge Bridge.Build CoreBytes.Codec

variable {inline : Bool}

private theorem split (a : Nat) {ops : List Op} (above : Above a ops) (checks : List Op) :
    splitResult a (ops ++ (.setLocal a :: checks)) = some (ops, checks) := by
  induction ops with
  | nil => simp [splitResult]
  | cons op ops ih =>
    cases op with
    | setLocal i =>
      rw [Above] at above
      have ne : i ≠ a := by omega
      simp [splitResult, ne, ih above.2]
    | _ =>
      simp only [Above] at above
      simp [splitResult, ih (by first | exact above | exact above.2 | exact above.2.2)]

theorem unframe (a : Nat) {ops : List Op} (above : Above a ops) (checks : List Op) :
    payload a (framedCode a ops checks) = some (ops, checks) := by
  simpa [payload, framedCode, enclosed, enter, leave, List.reverse_append, guard] using
    split a above checks

def Ready (targets : List Sig) (wrapper : Bool) (f : Func) : Prop :=
  ∀ n, weight f.code ≤ n → staticBody targets wrapper f n = some ()

theorem ordinary {P : Prog} (ok : Admitted P) (i : Nat) (fd : Fun)
    (index : P[i]? = some fd) : Ready (calls P) false (function P fd inline) := by
  let ops := (body P fd inline).requires ++ (body P fd inline).body
  let checks := (body P fd inline).ensures
  let extra := (body P fd inline).extra
  let a := fd.params.length
  have parts := bodyLayout (inline := inline) ok index
  obtain ⟨above, later⟩ := aboveParts P fd inline
  have low := Above.append.mp above
  have access := initialAccess 1 fd.params (fd.ret :: extra)
  have typed : Typed 1 (calls P) a ((fd.params ++ fd.ret :: extra).map tag) ops [] [tag fd.ret] :=
    .join (demandsTyped parts.requires a access low.1 [])
      (payloadTyped parts.body 1 a access low.2 [])
  have after := demandsTyped parts.ensures a (resultAccess fd extra) later []
  intro n enough
  change weight (framedCode a ops checks) ≤ n at enough
  simp only [framedCode, enclosed, weight_append, weight] at enough
  have checked := typed.check n (by simp only [ops, weight_append]; simp only [ops, weight_append] at enough; omega)
  have finished := after.check n (show weight checks ≤ n by omega)
  rw [List.map_append] at checked finished
  change stackTypes 1 (calls P) a (fd.params.map tag ++ (fd.ret :: extra).map tag)
    n ops [] = some [tag fd.ret] at checked
  change stackTypes 2 (calls P) a (fd.params.map tag ++ (fd.ret :: extra).map tag)
    n checks [] = some [] at finished
  change staticBody (calls P) false
    ⟨fd.params.map tag, tag fd.ret, (fd.ret::extra).map tag, framedCode a ops checks⟩ n = some ()
  have opened := unframe a above checks
  simp [staticBody, a, guard, tag] at checked finished opened ⊢
  simp [ops, opened, checked, finished]

def lastFunc (main : Nat) : Func := ⟨[],126,[],[.c32 0, .globalSet, .call (7+main)]⟩

theorem resetReady {P main} (entry : Entry P main) :
    Ready (calls P) true (lastFunc main) := by
  obtain ⟨fd, index, args, ret⟩ := entry
  have dest : (calls P)[7+main]? = some mainSig := by
    rw [resolve index, args, ret]
    rfl
  intro n _
  have ge : 7 ≤ 7 + main := by omega
  simp [staticBody, lastFunc, sigOf, dest, ge, mainSig, guard] at *

theorem writeReady {targets wrapper f} (ok : Ready targets wrapper f) (fuel : Nat) :
    typedBody fuel targets wrapper f = writeBody fuel f := by
  unfold typedBody
  cases h : writeBody fuel f with
  | none => rfl
  | some bytes =>
    simp only [Option.bind_eq_bind, Option.bind_some, ok _ (bodyLength h)]
    rfl

end CoreBytes.StackProof
