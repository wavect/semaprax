namespace Bridge
open Kernel0 KernelStack CoreBytes

-- Kernel0.HasType treats mathematical integer literals as integers.
-- This additional requirement holds even in an unselected branch.
mutual
def Sized : Expr → Prop
  | .intLit x => fits x
  | .boolLit _ | .var _ => True
  | .arith _ a b | .cmp _ a b | .and a b | .or a b | .letIn a b => Sized a ∧ Sized b
  | .not a | .neg a => Sized a
  | .ite a b c => Sized a ∧ Sized b ∧ Sized c
  | .call _ args => SizedArgs args
def SizedArgs : List Expr → Prop
  | [] => True
  | a :: rest => Sized a ∧ SizedArgs rest
end

def Typed (P : Prog) (Γ : List Ty) (e : Expr) (t : Ty) : Prop :=
  HasType (kernel P) Γ e t ∧ Sized e

structure Accepted (P : Prog) (fd : Fun) : Prop where
  requires : ∀ q ∈ fd.requires, Typed P fd.params q .bool
  body : Typed P fd.params fd.body fd.ret
  ensures : ∀ q ∈ fd.ensures, Typed P (fd.ret :: fd.params) q .bool

def Admitted (P : Prog) : Prop :=
  ∀ (i : Nat) (fd : Fun), P[i]? = some fd → Accepted P fd

private theorem haltTyped (P : Program) (Γ : List Ty) (t : Ty) : HasType P Γ (halt t) t := by
  cases t
  · exact .arith .intLit .intLit
  · exact .cmpInt (.arith .intLit .intLit) .intLit

private theorem assumeTyped {P : Program} {Γ t qs e}
    (clauses : ∀ q ∈ qs, HasType P Γ q .bool) (rest : HasType P Γ e t) :
    HasType P Γ (assume t qs e) t := by
  induction qs with
  | nil => exact rest
  | cons q qs ih =>
    exact .ite (clauses q List.mem_cons_self)
      (ih fun x mem => clauses x (List.mem_cons_of_mem _ mem)) (haltTyped P Γ t)

-- The translation is a well-formed Kernel-0 program, so its progress and
-- preservation theorems apply to programs with contracts.
theorem kernelFormed {P : Prog} (ok : Admitted P) : WellFormedProgram (kernel P) := by
  intro i f found
  obtain ⟨fd, atIndex, rfl⟩ := kernelFrom found
  obtain ⟨pre, body, post⟩ := ok i fd atIndex
  refine assumeTyped (fun q mem => (pre q mem).1) ?_
  cases eq : fd.ensures with
  | nil => exact body.1
  | cons q qs =>
    rw [eq] at post
    exact .letIn body.1 (assumeTyped (fun q mem => (post q mem).1) (.var rfl))

def Entry (P : Prog) (main : Nat) : Prop :=
  ∃ fd, P[main]? = some fd ∧ fd.params = [] ∧ fd.ret = .int

end Bridge
