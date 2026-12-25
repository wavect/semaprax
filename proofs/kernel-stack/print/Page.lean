/- Append after Say and Render. The canonical text of a program with print
   statements. Expressions, clauses and names are rendered as for the other
   programs. Literals have printable ASCII, tab, newline and carriage return. -/
namespace KernelStack
open Kernel0

/-- The effects are in the order of the `uses` line. -/
structure Label where
  names : Names
  uses : List String

private def outputEffects (effects : List String) : Bool :=
  effects.all (fun e => e == "process.stdout.write" || e == "process.stderr.write") &&
    distinctNames effects

private def braces (keyword : String) (effects : List String) : Text :=
  keyword.toList ++ (" { ".toList ++ (", ".toList.intercalate (effects.map String.toList) ++
    " }".toList))

private def escaped (field : Bool) : List Nat → Option Text
  | [] => some []
  | c :: rest => do
    let tail ← escaped field rest
    if c = 10 then return '\\' :: 'n' :: tail
    if c = 9 then return '\\' :: 't' :: tail
    if c = 13 then return '\\' :: 'r' :: tail
    guard (32 ≤ c ∧ c < 127)
    if c = 34 ∨ c = 92 then return '\\' :: Char.ofNat c :: tail
    -- A brace is doubled where a single one would be a field.
    if field && (c = 123 || c = 125) then return Char.ofNat c :: Char.ofNat c :: tail
    return Char.ofNat c :: tail

private def numberText (decls : Declarations) (env : List Spelling) (fuel : Nat) (e : Expr) :
    Option Text := do
  let (text, ty) ← expressionText decls env fuel 0 e
  guard (ty == .int)
  return text

private def formatText (decls : Declarations) (env : List Spelling) (fuel : Nat) :
    List (Sum (List Nat) Expr) → Option (Text × List Text)
  | [] => some ([], [])
  | .inl bytes :: rest => do
    let text ← escaped true bytes
    let (tail, args) ← formatText decls env fuel rest
    return (text ++ tail, args)
  | .inr e :: rest => do
    let text ← numberText decls env fuel e
    let (tail, args) ← formatText decls env fuel rest
    return ('{' :: '}' :: tail, text :: args)

private def messageText (decls : Declarations) (env : List Spelling) (fuel : Nat) :
    Message → Option Text
  | .text bytes => do return '"' :: ((← escaped false bytes) ++ ['"'])
  | .number e => do
    return "string_from_i64(".toList ++ ((← numberText decls env fuel e) ++ [')'])
  | .join a b => do
    let left ← messageText decls env fuel a
    let right ← messageText decls env fuel b
    let right := match b with | .join .. => '(' :: right ++ [')'] | _ => right
    return left ++ (" + ".toList ++ right)
  | .format parts => do
    let (template, args) ← formatText decls env fuel parts
    return "string_format(\"".toList ++ (template ++ ('"' ::
      ((args.map fun a => ", ".toList ++ a).flatten ++ [')'])))

-- No source text has the character 0, so nothing can read the count of a print.
private def unread : Spelling := ([Char.ofNat 0], .int)

private def talkText (decls : Declarations) (ret : Ty) (fuel : Nat) :
    List Spelling → List String → Talk → Option Text
  | env, localName :: names, .bind value rest => do
    let (rhs, ty) ← expressionText decls env fuel 0 value
    let tail ← talkText decls ret fuel ((localName.toList, ty) :: env) names rest
    return "    let ".toList ++ (localName.toList ++ (" = ".toList ++ (rhs ++ (";\n".toList ++ tail))))
  | env, names, .print err line message rest => do
    let text ← messageText decls env fuel message
    let tail ← talkText decls ret fuel (unread :: env) names rest
    let keyword := match err, line with
      | false, false => "    print("
      | false, true => "    println("
      | true, false => "    eprint("
      | true, true => "    eprintln("
    return keyword.toList ++ (text ++ (");\n".toList ++ tail))
  | env, [], .done e => do
    let (text, ty) ← expressionText decls env fuel 0 e
    guard (ty == ret)
    return "    ".toList ++ (text ++ ['\n'])
  | _, _, _ => none

private def talkDeclaration (moduleName : String) (decls : Declarations) (fuel : Nat)
    (item : Label × TalkFun) : Option Text := do
  let (label, fn) := item
  let info := label.names
  let derived := info.id.toList == automatic moduleName info.name
  guard ((derived || dotted info.id) && identifier info.name && outputEffects label.uses)
  if info.name == "main" then guard (fn.params.isEmpty && fn.ret == .int)
  let vars := info.params ++ info.locals
  guard (vars.all identifier && distinctNames vars)
  guard (info.params.length == fn.params.length)
  let env := (info.params.map String.toList).zip fn.params
  let params := env.map fun p => p.1 ++ ": ".toList ++ (tyText p.2).toList
  let pre ← fn.requires.mapM (clauseText decls env fuel "requires")
  let post ← fn.ensures.mapM (clauseText decls (("result".toList, fn.ret) :: env) fuel "ensures")
  let body ← talkText decls fn.ret fuel env info.locals fn.body
  let identity := if derived then [] else "@id(\"".toList ++ (info.id.toList ++ "\")\n".toList)
  let uses := if label.uses.isEmpty then [] else "    ".toList ++ (braces "uses" label.uses ++ ['\n'])
  let text := identity ++ ("fn ".toList ++ (info.name.toList ++
    '(' :: (", ".toList.intercalate params ++ (") -> ".toList ++ ((tyText fn.ret).toList ++
    '\n' :: (uses ++ (pre.flatten ++ (post.flatten ++
      ("{\n".toList ++ (body ++ "}\n".toList))))))))))
  guard (!text.contains (Char.ofNat 0))
  return text

/-- Canonical source of a module with a `permit` line. -/
def renderPrinting (fuel : Nat) (moduleName : String) (permits : List String)
    (labels : List Label) (P : List TalkFun) : Option (List Nat) := do
  guard (dotted moduleName && labels.length == P.length)
  guard (outputEffects permits && !permits.isEmpty)
  let names := labels.map Label.names
  let ids := names.map Names.id
  let displays := names.map Names.name
  guard (displays.contains "main" && distinctNames ids && distinctNames displays)
  let decls := names.zip (silent P)
  let functions ← (labels.zip P).mapM (talkDeclaration moduleName decls fuel)
  let text := "module ".toList ++ (moduleName.toList ++ (";\n\n".toList ++
    (braces "permit" permits ++ ('\n' :: '\n' :: ['\n'].intercalate functions))))
  return text.map Char.toNat

private def out : List String := ["process.stdout.write"]
private def mainLabel : Label := ⟨⟨"app.main", "main", [], []⟩, out⟩

set_option maxRecDepth 8192 in
example : renderPrinting 4 "app" out [mainLabel]
    [⟨[], .int, .print false true (.join (.text [97, 34]) (.format [.inl [123], .inr (.intLit 3)]))
      (.done (.intLit 0)), [], []⟩] =
    some ("module app;\n\npermit { process.stdout.write }\n\n@id(\"app.main\")\nfn main() -> i64\n    uses { process.stdout.write }\n{\n    println(\"a\\\"\" + string_format(\"{{{}\", 3));\n    0\n}\n".toList.map
      Char.toNat) := by decide
-- The byte count of a print has no spelling.
example : renderPrinting 4 "app" out [mainLabel]
    [⟨[], .int, .print false true (.text []) (.done (.var 0)), [], []⟩] = none := by decide
end KernelStack
