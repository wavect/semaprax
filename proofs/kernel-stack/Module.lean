/- Append after Encoding. A reference module constructor for the
   memory-free scalar ABI including the private function table. -/
namespace KernelStack
open Kernel0

abbrev Bytes := List Nat
private def count (n : Nat) := unsigned 5 n
private def vec (xs : Bytes) := count xs.length ++ xs
private def frameSection (tag : Nat) (body : Bytes) := tag :: vec body
private def ascii (s : String) : Bytes := vec (s.toList.map Char.toNat)

private def imports : Bytes :=
  let host := fun (field : String) (index : Nat) => ascii "env" ++ ascii field ++ [0, index]
  [7] ++ host "spx_add" 0 ++ host "spx_sub" 0 ++ host "spx_mul" 0 ++
    host "spx_div" 0 ++ host "spx_rem" 0 ++ host "spx_neg" 1 ++ host "spx_contract_fail" 2

private def functionType (params results : List Ty) : Bytes :=
  [96] ++ vec (params.map lane) ++ vec (results.map lane)

private def framed (b : Body) : Bytes :=
  let decls := count b.locals.length ++ b.locals.flatMap (fun t => [1, lane t])
  let enter := [35,0,65,1,106,36,0,35,0,65,128,2,75,4,64,65,18,16,6,0,11]
  let slot := count b.params.length
  let leave := [33] ++ slot ++ b.checks ++ [35,0,65,1,107,36,0,32] ++ slot ++ [11]
  vec (decls ++ enter ++ b.code ++ leave)

private def bounded (raw : Bytes) : Option Bytes :=
  if raw.length ≤ 1048576 then some raw else none

def assemble (main : Nat) (bodies : List Body) : Option Bytes := do
  let entry ← bodies[main]?
  guard (entry.params = [] ∧ entry.ret = .int)
  let host := [functionType [.int,.int] [.int], functionType [.int] [.int],
               functionType [.bool] []]
  let declared := bodies.map (fun b => functionType b.params [b.ret]) ++ [functionType [] [.int]]
  let types := (host ++ declared).eraseDups
  let functions := count declared.length ++ declared.flatMap (fun t => count (types.idxOf t))
  let wrapper := vec ([0,65,0,36,0,16] ++ count (7 + main) ++ [11])
  let code := count declared.length ++ bodies.flatMap framed ++ wrapper
  let raw := [0,97,115,109,1,0,0,0] ++ frameSection 1 (count types.length ++ types.flatten)
    ++ frameSection 2 imports ++ frameSection 3 functions ++ frameSection 6 [1,127,1,65,0,11]
    ++ frameSection 7 ([1] ++ ascii "semaprax_main" ++ [0] ++ count (7 + bodies.length))
    ++ frameSection 10 code
  bounded raw

def moduleBytes (P : Prog) (main fuel : Nat) (table : Table) : Option Bytes :=
  (emit fuel P table).bind (assemble main)

-- A calculable equality test without deriving equality for proof objects.
def observed : Result → Sum Fault Val
  | .error c => .inl c
  | .ok v => .inr v

def evaluateMain (P : Prog) (main fuel : Nat) : Option (Sum Fault Val) :=
  (check P fuel [] (.call main [])).map (fun d => observed d.val)

def Corresponds (P : Prog) (main fuel : Nat) (file : Bytes) (out : Sum Fault Val) : Prop :=
  moduleBytes P main fuel (compileProgram P) = some file ∧
  ∃ r, observed r = out ∧ Eval P [] (.call main []) r ∧ Reaches P (.call main []) r ∧
    ∀ s, Run (compileProgram P) [] (compile (.call main [])) s (place r s)

theorem validated {P : Prog} {main fuel : Nat} {file : Bytes} {out : Sum Fault Val}
    (bytes : moduleBytes P main fuel (compileProgram P) = some file)
    (result : evaluateMain P main fuel = some out) :
    Corresponds P main fuel file out := by
  obtain ⟨⟨r, derivation⟩, _, eq⟩ := Option.map_eq_some_iff.mp result
  have source := source_steps derivation
  rw [close, substEnvAt] at source
  exact ⟨bytes, r, eq, derivation, source, simulate derivation⟩

#print axioms validated
end KernelStack
