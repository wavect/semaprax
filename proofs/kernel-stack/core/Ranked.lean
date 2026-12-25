namespace Bridge
open Kernel0 KernelStack CoreBytes

private def Ready (P : Prog) (m : Image) (room : Nat) (calls : List Nat) : Prop :=
  ∀ i, i ∈ calls → ∀ fd, P[i]? = some fd → Stable m [.call (7+i)] room

private theorem both {P m room a b} (h : Ready P m room (a ++ b)) :
    Ready P m room a ∧ Ready P m room b :=
  ⟨fun i x => h i (List.mem_append_left _ x), fun i x => h i (List.mem_append_right _ x)⟩

private theorem stableExpr {P slots Γ e ty ops m room}
    (layout : Layout P slots Γ e ty ops) :
    Ready P m room (callTargets e) → Stable m ops room := by
  induction layout using Layout.rec
      (motive_2 := fun _ es _ code _ => Ready P m room (argsCallTargets es) → Stable m code room) with
  | num | flag | read => exact fun _ => stableBasic m room _ trivial
  | bin op way _ _ _ l r =>
    intro h
    obtain ⟨x, y⟩ := both h
    exact (l x).append ((r y).append (stableArith _ _ way op))
  | cmp _ _ _ _ l r =>
    intro h
    obtain ⟨x, y⟩ := both h
    exact (l x).append ((r y).append (stableBasic _ _ _ trivial))
  | neg way _ _ ih => exact fun h => (ih h).append (stableNeg _ _ way)
  | flip _ ih => exact fun h => (ih h).append (stableBasic _ _ _ trivial)
  | conj _ _ l r =>
    intro h
    obtain ⟨x, y⟩ := both h
    exact (l x).append (stableBranch _ (r y) (stableBasic _ _ _ trivial))
  | disj _ _ l r =>
    intro h
    obtain ⟨x, y⟩ := both h
    exact (l x).append (stableBranch _ (stableBasic _ _ _ trivial) (r y))
  | cond _ _ _ test l r =>
    intro h
    obtain ⟨bothArms, z⟩ := both h
    obtain ⟨x,y⟩ := both bothArms
    exact (test x).append (stableBranch _ (l y) (r z))
  | bind i _ _ _ _ l r =>
    intro h
    obtain ⟨x,y⟩ := both h
    exact (l x).append ((stableBasic m room (.setLocal i) trivial).append (r y))
  | call found _ args =>
    intro h
    rw [callTargets] at h
    exact (args (fun i inside => h i (List.mem_cons_of_mem _ inside))).append
      (h _ List.mem_cons_self _ found)
  | nil => exact stableNil _ _
  | cons _ _ head tail h =>
    obtain ⟨x,y⟩ := both h
    exact (head x).append (tail y)

private theorem stableDemands {P slots Γ clause qs ops m room} (known : clause = 1 ∨ clause = 2)
    (demands : Demands P slots Γ clause qs ops) :
    Ready P m room (argsCallTargets qs) → Stable m ops room := by
  induction demands with
  | nil => exact fun _ => stableNil _ _
  | cons x _ ih =>
    intro h
    rw [argsCallTargets] at h
    obtain ⟨now, rest⟩ := both h
    exact (stableExpr x now).append ((stableDemand m room known).append (ih rest))

theorem rankedCall {P m rank} (linked : Linked P m) (ranked : CallGraphRanked (kernel P) rank)
    (i : Nat) (fd : Fun) (found : P[i]? = some fd) :
    Stable m [.call (7+i)] (rank i + 1) := by
  suffices aux : ∀ (n j : Nat) (f : Fun), P[j]? = some f → rank j < n →
      Stable m [.call (7+j)] (rank j + 1) from aux _ _ _ found (Nat.lt_succ_self _)
  intro n
  induction n with
  | zero => intro j f _ h; omega
  | succ n ih =>
    intro j f lookup lt
    obtain ⟨_, code, locals, pre, body, post, rfl, parts⟩ := linked j f lookup
    have ready : Ready P m (rank j) (callTargets f.kernel.body) := by
      intro k edge callee atIndex
      have smaller := ranked j k ⟨_, kernelAt lookup, edge⟩
      exact (ih k callee atIndex (by omega)).tighten smaller
    rw [kernelTargets] at ready
    obtain ⟨first, rest⟩ := both ready
    obtain ⟨middle, last⟩ := both rest
    exact stableCall code
      (((stableDemands (.inl rfl) parts.requires first).append (stableExpr parts.body middle)).append
        ((stableBasic m _ (.setLocal f.params.length) trivial).append
          (stableDemands (.inr rfl) parts.ensures last)))

-- A decreasing source rank smaller than the ABI limit excludes the
-- resource alternative, without using a measured run.
theorem rankedImage {P main m r ranks}
    (linked : Linked P m)
    (wrapper : entryCode m = some [.c32 0,.globalSet,.call (7+main)])
    (entry : ∃ fd, P[main]? = some fd ∧ fd.params = [] ∧ fd.ret = .int)
    (budget : Budgeted P main ranks = true)
    (ev : Eval P [] (.call main []) r) :
    ∃ o, MatchesResult r o ∧ ∃ k, ∀ n ≥ k, ∀ d, runExport m n d = some o := by
  obtain ⟨o, answer, k, hk⟩ := exportedImage wrapper entry (simulation linked ev)
  refine ⟨o, ?_, k, hk⟩
  rcases answer with good | limit
  · exact good
  obtain ⟨fd, lookup, _⟩ := entry
  obtain ⟨ranked, small⟩ := graphBudget budget
  obtain ⟨j, guard⟩ := rankedCall linked ranked _ _ lookup
  let n := max j k
  have safe := guard (n+1) (by unfold n; omega) ⟨[], [], 0, []⟩ (by
    change 0 + (height ranks main + 1) ≤ 256
    omega)
  have run := hk (n+1) (by unfold n; omega) 0
  simp only [runExport, wrapper, Option.bind_eq_bind, Option.bind_some,
    reset] at run
  generalize he : CoreBytes.execute m (n+1) [.call (7+main)] ⟨[],[],0,[]⟩ = result at safe run
  cases result with
  | none => contradiction
  | some flow =>
    change publish flow = some o at run
    cases flow with
    | stop obs =>
      have eq : obs = o := Option.some.inj run
      subst obs
      exact False.elim (safe limit.1)
    | next t =>
      simp only [publish] at run
      split at run
      · cases Option.some.inj run
        have impossible := limit.1
        contradiction
      · contradiction

theorem ranked_sound {P main raw r ranks}
    (bound : Bound P main raw)
    (entry : ∃ fd, P[main]? = some fd ∧ fd.params = [] ∧ fd.ret = .int)
    (budget : Budgeted P main ranks = true)
    (ev : Eval P [] (.call main []) r) :
    ∃ o, MatchesResult r o ∧ ∃ k, ∀ n ≥ k, ∀ d, runFile raw n d = some o := by
  obtain ⟨m, decoded, linked, wrapper⟩ := bound
  obtain ⟨o, answer, run⟩ := rankedImage linked wrapper entry budget ev
  exact ⟨o, answer, ofImage decoded wrapper run⟩

#print axioms graphBudget
#print axioms stableCall
#print axioms rankedCall
#print axioms ranked_sound
end Bridge
