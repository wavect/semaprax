namespace CoreBytes
open Kernel0 KernelStack

def stopped : Fault → Status
  | .arithmetic code => .arithmetic code
  | .contract clause => .contract clause

def normalize : Sum Fault Val → Option Status
  | .inl c => some (stopped c)
  | .inr (.i n) => some (.returned n)
  | .inr (.b _) => none

def Verified (P : Prog) (main fuel : Nat) (moduleName : String) (names : List Names)
    (source file : CoreBytes.Bytes) (out : Sum Fault Val) (o : Observation) : Prop :=
  Agreement P main fuel moduleName names source file out ∧
  normalize out = some o.status ∧
  ∀ k ≥ fuel, ∀ d, runFile file k d = some o

theorem confirm {P : Prog} {main fuel : Nat} {moduleName : String} {names : List Names}
    {source file : CoreBytes.Bytes} {out : Sum Fault Val} {o : Observation}
    (prior : Agreement P main fuel moduleName names source file out)
    (same : normalize out = some o.status)
    (ran : runFile file fuel 0 = some o) :
    Verified P main fuel moduleName names source file out o :=
  ⟨prior, same, fun _ le d => moreFuel file d le o ((file_reset file fuel d).trans ran)⟩

#print axioms confirm
end CoreBytes
