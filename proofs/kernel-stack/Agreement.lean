/- The same table indexes both the encoding and the executable stack
   machine. This proves unique symbolic outcomes, not engine conformance. -/
namespace KernelStack
open Kernel0

-- The entry is the function named `main`, with any stable identity.
def entry (names : List Names) (main : Nat) : Bool :=
  match names[main]? with
  | none => false
  | some name => name.name == "main"

-- This execution is independent of the source derivation. Only a
-- singleton value stack or a specific checked fault can pass.
def executeMain (table : Table) (main fuel : Nat) : Option (Sum Fault Val) :=
  match execute table fuel [] [.call main 0] [] with
  | some (.ok [v]) => some (.inr v)
  | some (.error c) => some (.inl c)
  | _ => none

def Agreement (P : Prog) (main fuel : Nat) (moduleName : String) (names : List Names)
    (source file : Bytes) (out : Sum Fault Val) : Prop :=
  entry names main = true ∧
  render fuel moduleName names P = some source ∧
  moduleBytes P main fuel (compileProgram P) = some file ∧
  executeMain (compileProgram P) main fuel = some out ∧
  ∃ r, observed r = out ∧ Eval P [] (.call main []) r ∧ Reaches P (.call main []) r ∧
    (∀ other, Eval P [] (.call main []) other → other = r) ∧
    ∀ s, Run (compileProgram P) [] (compile (.call main [])) s (place r s) ∧
      (∀ other, Run (compileProgram P) [] (compile (.call main [])) s other → other = place r s) ∧
      ∃ k, ∀ n ≥ k, execute (compileProgram P) n [] (compile (.call main [])) s = some (place r s)

theorem agree {P : Prog} {main fuel : Nat} {moduleName : String} {names : List Names}
    {source file : Bytes} {out : Sum Fault Val}
    (root : entry names main = true)
    (printed : render fuel moduleName names P = some source)
    (bytes : moduleBytes P main fuel (compileProgram P) = some file)
    (ran : executeMain (compileProgram P) main fuel = some out)
    (result : evaluateMain P main fuel = some out) :
    Agreement P main fuel moduleName names source file out := by
  obtain ⟨_, r, eq, derivation, path, sim⟩ := validated bytes result
  refine ⟨root, printed, bytes, ran, r, eq, derivation, path,
    fun _ other => eval_unique other derivation, ?_⟩
  intro s
  have run := sim s
  exact ⟨run, fun _ other => run_unique other run, eventual run⟩

#print axioms agree
end KernelStack
