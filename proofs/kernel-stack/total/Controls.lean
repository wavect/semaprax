namespace CoreBytes.StackProof
open Kernel0 KernelStack Bridge Bridge.Build Codec

theorem protectedSlots :
    ¬ Above 1 [.setLocal 0] ∧ ¬ Above 1 [.branch (some 126) [] [.setLocal 1]] ∧
    Above 1 [.branch (some 126) [.setLocal 2] []] := by simp [Above]

theorem checkWrites :
    stackTypes 1 [] 1 [126,126,126] 1 [.setLocal 0] [126] = none ∧
    stackTypes 1 [] 1 [126,126,126] 1 [.setLocal 1] [126] = none ∧
    stackTypes 1 [] 1 [126,126,126] 1 [.setLocal 2] [126] = some [] ∧
    stackTypes 1 [] 1 [126,126,126] 1 [.setLocal 2] [127] = none ∧
    stackTypes 1 [] 1 [126,126,126] 0 [.setLocal 2] [126] = none := by decide

private def literal : Prog := [⟨[], .int, .intLit 42, [], []⟩]

theorem smallBudget :
    fits 1 (image literal 0) = false ∧ compileFile 1 literal 0 = none ∧
    Budgeted literal 0 [] = false ∧ admit literal 1 = false := by decide

#print axioms protectedSlots
#print axioms checkWrites
#print axioms smallBudget
end CoreBytes.StackProof
