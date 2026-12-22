namespace CoreBytes.StackProof
open Kernel0 KernelStack Bridge Bridge.Build CoreBytes.Codec

theorem unframe (a : Nat) (ops : List Op) : payload a (framedCode a ops) = some ops := by
  simp [payload, framedCode, enter, leave, List.reverse_append, guard]

def Ready (targets : List Sig) (wrapper : Bool) (f : Func) : Prop :=
  ∀ n, weight f.code ≤ n → staticBody targets wrapper f n = some ()

theorem ordinary {P : Program} (ok : Admitted P) (i : Nat) (fd : FunDef)
    (index : P[i]? = some fd) : Ready (calls P) false (function P fd) := by
  let ops := (body P fd).ops
  let extra := (body P fd).extra
  let a := fd.params.length
  have layout : Layout P ((fd.params ++ fd.ret :: extra).map tag)
      (paramCtx fd.params) fd.body fd.ret ops := by
    apply (selection (ok.1 i fd index) (ok.2 i fd index) (initial fd.params)).2
    simpa [extra, body] using Span.here (fd.params ++ [fd.ret]) extra
  have above : Above a ops :=
    aboveLower P (paramCtx fd.params) a (a+1) fd.body (by omega)
  have typed := payloadTyped layout a (initialAccess _ _) above []
  intro n enough
  change weight (framedCode a ops) ≤ n at enough
  have bound : weight ops ≤ n := by
    simp only [framedCode, weight_append] at enough
    omega
  have checked := typed.check n bound
  rw [List.map_append] at checked
  change stackTypes (calls P) a (fd.params.map tag ++ (fd.ret :: extra).map tag)
    n ops [] = some [tag fd.ret] at checked
  change staticBody (calls P) false
    ⟨fd.params.map tag, tag fd.ret, (fd.ret::extra).map tag, framedCode a ops⟩ n = some ()
  simp [staticBody, unframe, a, guard, tag] at checked ⊢
  simp [checked]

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
