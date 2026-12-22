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

def Admitted (P : Program) : Prop :=
  WellFormedProgram P ∧ ∀ (i : Nat) (fd : FunDef), P[i]? = some fd → Sized fd.body

def Entry (P : Program) (main : Nat) : Prop :=
  ∃ fd, P[main]? = some fd ∧ fd.params = [] ∧ fd.ret = .int

end Bridge
