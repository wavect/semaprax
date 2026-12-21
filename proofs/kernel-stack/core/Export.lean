/- Lift the simulation for the nullary integer entry to the actual reset
   export. The same observation works for every larger fuel and initial
   depth. A depth refusal stays distinguishable from any arithmetic fault. -/
namespace Bridge
open Kernel0 KernelStack CoreBytes

def MatchesResult (r : Result) (o : Observation) : Prop :=
  match r with
  | .ok (.i x) => o.status = .returned x ∧ o.depth = 0
  | .ok (.b _) => False
  | .error c => o.status = .arithmetic c

private theorem published {raw : CoreBytes.Bytes} {m : Image} {main : Nat}
    {f : Flow} {o : Observation} (decoded : decode raw = some m)
    (wrapper : entryCode m = some [.c32 0, .globalSet, .call (7+main)])
    (run : Runs m [.call (7+main)] ⟨[], [], 0, []⟩ f) (result : publish f = some o) :
    ∃ k, ∀ n ≥ k, ∀ d, runFile raw n d = some o := by
  obtain ⟨k, hk⟩ := run
  have clear : resets m = true := by simp [resets, wrapper]
  refine ⟨k+1, ?_⟩
  rintro (_|n) h d
  · omega
  rw [file_reset, runFile, decoded]
  have code : execute m (n+1) [.c32 0, .globalSet, .call (7+main)] ⟨[], [], 0, []⟩ = some f :=
    (reset m n _ _).trans (hk (n+1) (by omega))
  simp only [clear, ↓reduceIte, runExport, wrapper, Option.bind_eq_bind,
    Option.bind_some, code, result]

theorem exported {P : Program} {main : Nat} {raw : CoreBytes.Bytes} {r : Result}
    (bound : Bound P main raw)
    (entry : ∃ fd, P[main]? = some fd ∧ fd.params = [] ∧ fd.ret = .int)
    (sim : ∀ {m}, Linked P m → Sim P m [] (.call main []) r) :
    ∃ o, (MatchesResult r o ∨ Limit o) ∧ ∃ k, ∀ n ≥ k, ∀ d, runFile raw n d = some o := by
  obtain ⟨m, decoded, linked, wrapper⟩ := bound
  obtain ⟨fd, lookup, params, ret⟩ := entry
  have layout : Layout P [] [] (.call main []) .int [.call (7+main)] := by
    rw [← ret]
    exact .call lookup (ops := []) (by rw [params]; exact .nil)
  cases sim linked layout ⟨[], [], 0, []⟩ ⟨rfl, .nil, by decide⟩ with
  | fail run status => exact ⟨_, .inl status, published decoded wrapper run rfl⟩
  | limit run hit => exact ⟨_, .inr hit, published decoded wrapper run rfl⟩
  | @done v t run post =>
    obtain ⟨good, stack, depth, _⟩ := post
    cases v with
    | b _ => contradiction
    | i x =>
      have back : (BitVec.ofInt 64 x).toInt = x :=
        BitVec.toInt_ofInt_eq_self (by decide : 0 < 64) good.1 (Int.lt_of_le_sub_one good.2)
      refine ⟨finish t (.returned x), .inl ⟨rfl, ?_⟩, published decoded wrapper run ?_⟩
      · change t.depth.toNat = 0
        rw [depth]
        rfl
      · simp [publish, stack, word, back]
end Bridge
