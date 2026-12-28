import PrintCommon

/- Closed source checks for the print template reader. Build PrintCommon
   from the same parts as print/replay.py before checking this file. -/
namespace TemplateChecks
open Kernel0 KernelStack

set_option maxRecDepth 8192
set_option maxHeartbeats 5000000

private def ascii (s : String) : List Nat := s.toList.map Char.toNat

private def program (msg : Message) : List TalkFun :=
  [⟨[], .int, .bind (.intLit 7) (.print false true msg (.done (.intLit 0))), [], []⟩]

private def accepts (argument : String) (msg : Message) : Bool :=
  spells 8 "app" [] [⟨"auto:app.main", "main", []⟩] (program msg)
    (ascii ("module app; fn main() -> i64 { let n = 7; println(" ++ argument ++ "); 0 }"))

private def literal (s : String) : Message := .text (ascii s)
private def field : Message := .format [.inr (.var 0)]

-- Change only the message tree on the same input. The wrong tree really
-- would write different bytes, even though both programs return zero.
theorem named :
    accepts "\"{n}\"" field = true ∧
    accepts "\"{n}\"" (literal "{n}") = false ∧
    accepts "\"{n + 1}\"" (literal "{n + 1}") = false ∧
    (say (program field) 16 [] (.call 0 [])).map Prod.snd = some [(false, ascii "7\n")] ∧
    (say (program (literal "{n}")) 16 [] (.call 0 [])).map Prod.snd =
      some [(false, ascii "{n}\n")] := by decide +kernel

-- A doubled name alone lowers to a string argument outside the integer
-- profile. Neither the unprocessed literal nor a numeric capture is sound.
theorem escaped :
    accepts "\"{{n}}\"" (literal "{{n}}") = false ∧
    accepts "\"{{n}}\"" (literal "{n}") = false ∧
    accepts "\"{{n}}\"" (.format [.inl (ascii "{n}")]) = false ∧
    accepts "\"{{n}}\"" field = false ∧
    accepts "\"{{{n}}}\"" (.format [.inl [123], .inr (.var 0), .inl [125]]) = true ∧
    accepts "string_format(\"{{n}}\")" (.format [.inl (ascii "{n}")]) = true := by
  decide +kernel

-- A literal inside a concatenation has no implicit field substitution.
theorem joined :
    accepts "\"{n}\" + \"!\"" (.join (literal "{n}") (literal "!")) = true ∧
    accepts "\"{n}\" + \"!\"" (.join field (literal "!")) = false ∧
    accepts "\"{n}\" + string_from_i64(n)" (.join (literal "{n}") (.number (.var 0))) =
      true := by decide +kernel

-- Positional fields need arguments. Empty braces alone stay literal.
theorem positional :
    accepts "\"{}\", n" field = true ∧
    accepts "\"{}\"" field = false ∧
    accepts "\"{}\"" (literal "{}") = true ∧
    accepts "\"{{}}\"" (literal "{{}}") = true ∧
    accepts "\"{{}}\"" (.format [.inl [123, 125]]) = false ∧
    accepts "\"{1}\"" (literal "{1}") = true ∧
    accepts "\"{n: 1}\"" (literal "{n: 1}") = true := by decide +kernel

#print axioms named
#print axioms escaped
#print axioms joined
#print axioms positional

end TemplateChecks
