import PrintCommon
namespace BranchChecks
open Kernel0 KernelStack
set_option maxRecDepth 8192
set_option maxHeartbeats 5000000

private def one : Talk := .set 0 (.intLit 1) .close
private def two : Talk := .set 0 (.intLit 2) .close
private def three (rest : Talk) : Talk := .set 1 (.intLit 3) rest
private def last : Talk := .done (.var 1)
private def chain (inside outside : Talk) : List TalkFun :=
  [⟨[], .int, .bind (.intLit 0) (.when (.boolLit true) one inside outside), [], []⟩]
private def normal := chain (.fork (.boolLit false) two .close) (three last)
private def swallowed := chain (.when (.boolLit false) two .close (three .close)) last

private def accepts (p : List TalkFun) (branch : String) : Bool :=
  spells 8 "app" [] [⟨"app.main", "main", []⟩] p
    (("module app; @id(\"app.main\") fn main() -> i64 { let mut x = 0; " ++
      "if true { x = 1; } else " ++ branch ++ " x }").toList.map Char.toNat)

private def line := "if false { x = 2; } x = 3;"
private def grouped := "{ if false { x = 2; } x = 3; }"
-- Moving the write changes the answer. Both lowerings succeed.
theorem distinct :
    (say normal 32 [] (.call 0 [])) = some (.ok (.i 3), []) ∧
    (say swallowed 32 [] (.call 0 [])) = some (.ok (.i 1), []) ∧
    (Bridge.Speak.image normal 0 false true true).isSome = true ∧
    (Bridge.Speak.image swallowed 0 false true true).isSome = true := by decide +kernel

theorem statements :
    accepts normal line = true ∧ accepts swallowed line = false ∧
    accepts normal grouped = false ∧ accepts swallowed grouped = true := by decide +kernel

-- Early return guards may absorb the rest of their own block only.
private def early (other : Talk) : Talk := .fork (.boolLit false) (.give (.intLit 2)) other
private def guarded := chain (early .close) (three last)
private def moved := chain (early (.set 0 (.intLit 3) .close)) last

private def guards : Talk :=
  .fork (.boolLit false) (.done (.intLit 1))
    (.fork (.boolLit false) (.done (.intLit 2)) (.done (.intLit 3)))

theorem returns :
    spells 8 "app" [] [⟨"auto:app.main", "main", []⟩] [⟨[], .int, guards, [], []⟩]
      ("module app; fn main() -> i64 { if false { return 1; } else if false { return 2; } 3 }".toList.map
        Char.toNat) = true ∧
    accepts guarded "if false { return 2; } x = 3;" = true ∧
    accepts moved "if false { return 2; } x = 3;" = false ∧
    accepts moved "{ if false { return 2; } x = 3; }" = true := by decide +kernel

private def value (other : Expr) (source : String) : Bool :=
  spells 8 "app" [] [⟨"auto:app.main", "main", []⟩]
    [⟨[], .int, .bind (.ite (.boolLit true) (.intLit 1) other) (.done (.var 0)), [], []⟩]
    (("module app; fn main() -> i64 { let x = if true { 1 } else " ++
       source ++ "; x }").toList.map Char.toNat)

private def inner : Expr := .ite (.boolLit false) (.intLit 2) (.intLit 3)
private def wrong : Expr := .arith .add inner (.intLit 5)

theorem operators :
    value inner "if false { 2 } else { 3 }" = true ∧
    value wrong "if false { 2 } else { 3 } + 5" = false ∧
    value wrong "{ if false { 2 } else { 3 } + 5 }" = true := by decide +kernel

#print axioms distinct
#print axioms statements
#print axioms returns
#print axioms operators
end BranchChecks
