namespace Bridge.Build
open Kernel0 KernelStack CoreBytes

def Selects (way : Way) (P : Prog) (types : List Ty) (e : Expr) (ty : Ty) : Prop :=
  Sized e → ∀ {Γ n}, Live Γ types n →
    (lower way P Γ n e).ty = ty ∧
    ∀ {slots}, Fits way slots n (lower way P Γ n e).extra →
      Layout P slots Γ e ty (lower way P Γ n e).ops

def SelectsArgs (way : Way) (P : Prog) (types : List Ty) (es : List Expr) (ts : List Ty) : Prop :=
  SizedArgs es → ∀ {Γ n}, Live Γ types n →
    (lowerArgs way P Γ n es).ty = ts ∧
    ∀ {slots}, Fits way slots n (lowerArgs way P Γ n es).extra →
      Pack P slots Γ es ts (lowerArgs way P Γ n es).ops

-- Sibling cursors advance by the total storage of the preceding subtree,
-- even when evaluation will skip part of that subtree.
theorem selection {way P types e ty} (typed : HasType (kernel P) types e ty) : Selects way P types e ty := by
  induction typed using HasType.rec
      (motive_2 := fun ctx args ts _ => SelectsArgs way P ctx args ts) with
  | intLit =>
    intro safe Γ n _
    exact ⟨rfl, fun _ => .num _ safe⟩
  | boolLit =>
    intro _ Γ n _
    exact ⟨rfl, fun _ => .flag _⟩
  | var found =>
    intro _ Γ n live
    obtain ⟨i, loc⟩ := live.lookup found
    simp only [lower, loc, Option.getD_some]
    exact ⟨trivial, fun _ => .read loc⟩
  | arith _ _ l r =>
    intro safe Γ n live
    rw [Sized] at safe
    simp only [lower]
    refine ⟨trivial, ?_⟩
    intro slots mem
    exact .bin _ _ (mem.room live) ((l safe.1 live).2 mem.cut.1) ((r safe.2 (live.shift _)).2 mem.cut.2)
  | cmpInt _ _ l r =>
    intro safe Γ n live
    rw [Sized] at safe
    simp only [lower, (l safe.1 live).1]
    refine ⟨trivial, ?_⟩
    intro slots mem
    exact .cmp _ (by intro h; cases h) ((l safe.1 live).2 mem.cut.1)
      ((r safe.2 (live.shift _)).2 mem.cut.2)
  | cmpBool eq _ _ l r =>
    intro safe Γ n live
    rw [Sized] at safe
    simp only [lower, (l safe.1 live).1]
    refine ⟨trivial, ?_⟩
    intro slots mem
    exact .cmp _ (fun _ => eq) ((l safe.1 live).2 mem.cut.1) ((r safe.2 (live.shift _)).2 mem.cut.2)
  | neg _ ih =>
    intro safe Γ n live
    exact ⟨rfl, fun mem => .neg _ (mem.room live) ((ih safe live).2 mem)⟩
  | not _ ih =>
    intro safe Γ n live
    exact ⟨rfl, fun mem => .flip ((ih safe live).2 mem)⟩
  | and _ _ l r =>
    intro safe Γ n live
    rw [Sized] at safe
    simp only [lower]
    refine ⟨trivial, ?_⟩
    intro slots mem
    exact .conj ((l safe.1 live).2 mem.cut.1) ((r safe.2 (live.shift _)).2 mem.cut.2)
  | or _ _ l r =>
    intro safe Γ n live
    rw [Sized] at safe
    simp only [lower]
    refine ⟨trivial, ?_⟩
    intro slots mem
    exact .disj ((l safe.1 live).2 mem.cut.1) ((r safe.2 (live.shift _)).2 mem.cut.2)
  | @ite ctx c a b t _ _ _ test l r =>
    intro safe Γ n live
    rw [Sized] at safe
    have branch := live.shift (lower way P Γ n c).extra.length
    simp only [lower, (l safe.2.1 branch).1]
    refine ⟨trivial, ?_⟩
    intro slots mem
    obtain ⟨first, rest⟩ := mem.cut
    exact .cond ((test safe.1 live).2 first) ((l safe.2.1 branch).2 rest.cut.1)
      ((r safe.2.2 (branch.shift _)).2 rest.cut.2)
  | @letIn ctx a b t u _ _ l r =>
    intro safe Γ n live
    rw [Sized] at safe
    have next := live.shift (lower way P Γ n a).extra.length
    have tail := r safe.2 (next.bind t)
    simp only [lower, (l safe.1 live).1]
    refine ⟨tail.1, ?_⟩
    intro slots mem
    obtain ⟨first, rest⟩ := mem.cut
    exact .bind _ rest.bind.1 next.fresh ((l safe.1 live).2 first) (tail.2 rest.bind.2)
  | call inKernel _ args =>
    intro safe Γ n live
    obtain ⟨fd, found, rfl⟩ := kernelFrom inKernel
    simp only [lower, found, Option.map_some, Option.getD_some]
    exact ⟨rfl, fun mem => .call found ((args safe live).2 mem)⟩
  | nil =>
    intro _ Γ n _
    exact ⟨rfl, fun _ => .nil⟩
  | @cons ctx a es t ts _ _ l r =>
    intro safe Γ n live
    rw [SizedArgs] at safe
    have next := live.shift (lower way P Γ n a).extra.length
    simp only [lowerArgs, (l safe.1 live).1, (r safe.2 next).1]
    refine ⟨trivial, ?_⟩
    intro slots mem
    exact .cons ((l safe.1 live).2 mem.cut.1) ((r safe.2 next).2 mem.cut.2)

theorem demandSelection {way P types clause qs} (typed : ∀ q ∈ qs, Typed P types q .bool) :
    ∀ {Γ n}, Live Γ types n → ∀ {slots}, Fits way slots n (lowerDemands way P Γ n clause qs).extra →
      Demands P slots Γ clause qs (lowerDemands way P Γ n clause qs).ops := by
  induction qs with
  | nil => exact fun _ _ _ => .nil
  | cons q qs ih =>
    intro Γ n live slots mem
    have first := typed q List.mem_cons_self
    exact .cons ((selection first.1 first.2 live).2 mem.cut.1)
      (ih (fun q member => typed q (List.mem_cons_of_mem _ member)) (live.shift _) mem.cut.2)

end Bridge.Build
