/- Append after Kernel0.lean. Render a closed scalar module from Kernel-0
   syntax and display names. Only the initial let chain of each body has
   binding names. All other expressions must render without new bindings. -/
namespace KernelStack
open Kernel0

structure Names where
  id : String
  name : String
  params : List String
  locals : List String

-- This restricted spelling profile keeps all rendered characters ASCII.
private def reserved : List String :=
  ["agent", "always", "as", "at", "bool", "borrow", "break", "canonical_json",
   "capability", "class", "cleanup", "consumes", "continue", "drop",
   "effect", "effects", "elif", "else", "elseif", "endpoint", "ensures", "failure",
   "false", "fn", "follows", "for", "from", "function", "i64", "if", "impl",
   "import", "in", "infallible", "initial", "interface", "let", "match", "model",
   "module", "mut", "on", "operations", "own", "permit", "permits", "protocol",
   "record", "requires", "resource", "result", "return", "rust", "selected", "session",
   "shared", "states", "status", "terminal", "trivial", "true", "type", "types",
   "unit", "unsafe", "use", "uses", "variant", "vec_of", "via", "while", "with",
   "yield", "yields"]

private def identifier (s : String) : Bool :=
  match s.toList with
  | [] => false
  | first :: rest =>
    first.isAlpha && rest.all (fun c => c.isAlphanum || c == '_') && !reserved.contains s

private def dotted (s : String) : Bool := (s.toList.splitOn '.').all fun piece => identifier (String.ofList piece)

private def distinctNames (xs : List String) : Bool := xs.eraseDups.length == xs.length

private def tyText : Ty → String
  | .int => "i64"
  | .bool => "bool"

private def arithText : ArithOp → String × Nat
  | .add => ("+", 5)
  | .sub => ("-", 5)
  | .mul => ("*", 6)
  | .div => ("/", 6)
  | .mod => ("%", 6)

private def cmpText : CmpOp → String × Nat
  | .eq => ("==", 3)
  | .ne => ("!=", 3)
  | .lt => ("<", 4)
  | .le => ("<=", 4)
  | .gt => (">", 4)
  | .ge => (">=", 4)

-- The kernel appends lists of characters in linear time. It encodes a `String`
-- again at each append.
private abbrev Text := List Char
private abbrev Spelling := Text × Ty
private abbrev Declarations := List (Names × Fun)

-- Binary syntax is left associative. The right operand needs parentheses
-- at equal precedence to preserve the original tree and checked failures.
private def infixText (child : Nat → Expr → Option Spelling) (parent : Nat)
    (op : String × Nat) (a b : Expr) (types : List Ty) (result : Ty) : Option Spelling := do
  let (x, tx) ← child op.2 a
  let (y, ty) ← child (op.2 + 1) b
  guard (tx == ty && types.contains tx)
  let text := x ++ ' ' :: op.1.toList ++ ' ' :: y
  return (if op.2 < parent then '(' :: text ++ [')'] else text, result)

private def expressionText (decls : Declarations) (env : List Spelling) :
    Nat → Nat → Expr → Option Spelling
  | 0, _, _ => none
  | fuel + 1, parent, e => do
    let child := expressionText decls env fuel
    match e with
    | .intLit n =>
      -- All other negative spellings represent unary negations.
      guard (n = i64Min ∨ (0 ≤ n ∧ n ≤ i64Max))
      return ((toString n).toList, .int)
    | .boolLit b => return ((toString b).toList, .bool)
    | .var j => env[j]?
    | .arith op a b => infixText child parent (arithText op) a b [.int] .int
    | .cmp op a b =>
      let types := if op == .eq || op == .ne then [Ty.int, .bool] else [.int]
      infixText child parent (cmpText op) a b types .bool
    | .neg a =>
      -- A consecutive minus before the special signed-minimum token
      -- cannot faithfully represent the outer negation in this profile.
      if let .intLit n := a then guard (n ≠ i64Min)
      let (x, t) ← child 7 a
      guard (t == .int)
      return ('-' :: x, .int)
    | .not a =>
      let (x, t) ← child 7 a
      guard (t == .bool)
      return ('!' :: x, .bool)
    | .and a b => infixText child parent ("&&", 2) a b [.bool] .bool
    | .or a b => infixText child parent ("||", 1) a b [.bool] .bool
    | .ite c a b =>
      let (test, tc) ← child 0 c
      let (yes, ta) ← child 0 a
      let (no, tb) ← child 0 b
      guard (tc == .bool && ta == tb)
      return ("if ".toList ++ test ++ " { ".toList ++ yes ++ " } else { ".toList ++ no ++ " }".toList, ta)
    | .letIn .. => none
    | .call f args =>
      let (target, sig) ← decls[f]?
      let actual ← args.mapM (child 0)
      guard (actual.map Prod.snd == sig.params)
      return (target.name.toList ++ '(' :: ", ".toList.intercalate (actual.map Prod.fst) ++ [')'], sig.ret)

private def bodyText (decls : Declarations) (ret : Ty) :
    Nat → List Spelling → List String → Expr → Option Text
  | 0, _, _, _ => none
  | fuel + 1, env, localName :: rest, .letIn value body => do
    let (rhs, ty) ← expressionText decls env fuel 0 value
    let tail ← bodyText decls ret fuel ((localName.toList, ty) :: env) rest body
    return "    let ".toList ++ (localName.toList ++ (" = ".toList ++ (rhs ++ (";\n".toList ++ tail))))
  | fuel + 1, env, [], e => do
    let (text, ty) ← expressionText decls env (fuel + 1) 0 e
    guard (ty == ret)
    return "    ".toList ++ (text ++ ['\n'])
  | _, _, _, _ => none

private def clauseText (decls : Declarations) (env : List Spelling) (fuel : Nat)
    (keyword : String) (e : Expr) : Option Text := do
  let (text, ty) ← expressionText decls env fuel 0 e
  guard (ty == .bool)
  return "    ".toList ++ (keyword.toList ++ ' ' :: (text ++ ['\n']))

-- A function without `@id` gets this identity. The source has no line for it.
private def automatic (moduleName name : String) : Text :=
  "auto:".toList ++ (moduleName.toList ++ '.' :: name.toList)

private def declarationText (moduleName : String) (decls : Declarations) (fuel : Nat)
    (item : Names × Fun) : Option Text := do
  let (info, fn) := item
  let derived := info.id.toList == automatic moduleName info.name
  guard ((derived || dotted info.id) && identifier info.name)
  if info.name == "main" then guard (fn.params.isEmpty && fn.ret == .int)
  let vars := info.params ++ info.locals
  guard (vars.all identifier && distinctNames vars)
  guard (info.params.length == fn.params.length)
  let env := (info.params.map String.toList).zip fn.params
  let params := env.map fun p => p.1 ++ ": ".toList ++ (tyText p.2).toList
  let pre ← fn.requires.mapM (clauseText decls env fuel "requires")
  let post ← fn.ensures.mapM (clauseText decls (("result".toList, fn.ret) :: env) fuel "ensures")
  let body ← bodyText decls fn.ret fuel env info.locals fn.body
  let identity := if derived then [] else "@id(\"".toList ++ (info.id.toList ++ "\")\n".toList)
  return identity ++ ("fn ".toList ++ (info.name.toList ++
    '(' :: (", ".toList.intercalate params ++ (") -> ".toList ++ ((tyText fn.ret).toList ++
    '\n' :: (pre.flatten ++ (post.flatten ++ ("{\n".toList ++ (body ++ "}\n".toList)))))))))

/-- Fuel bounds syntax depth, including the leading let chain. Recursive
    calls resolve by index without unfolding their targets. -/
def render (fuel : Nat) (moduleName : String) (names : List Names) (P : Prog) :
    Option (List Nat) := do
  guard (dotted moduleName && names.length == P.length)
  let ids := names.map Names.id
  let displays := names.map Names.name
  guard (displays.contains "main" && distinctNames ids && distinctNames displays)
  let decls := names.zip P
  let functions ← decls.mapM (declarationText moduleName decls fuel)
  let text := "module ".toList ++ (moduleName.toList ++ (";\n\n".toList ++
    ['\n'].intercalate functions))
  return text.map Char.toNat

private def mainNames : Names := ⟨"app.main", "main", [], []⟩

example : render 4 "app.test" [mainNames]
    [⟨[], .int, .arith .sub (.intLit 8) (.arith .sub (.intLit 4) (.intLit 1)), [], []⟩] =
    some ("module app.test;\n\n@id(\"app.main\")\nfn main() -> i64\n{\n    8 - (4 - 1)\n}\n".toList.map
      Char.toNat) := by decide
example : render 2 "app" [mainNames] [⟨[], .int, .intLit (-1), [], []⟩] = none := by decide
example : render 2 "app" [mainNames] [⟨[], .int, .var 0, [], []⟩] = none := by decide
example : render 2 "app" [mainNames] [⟨[], .int, .call 1 [], [], []⟩] = none := by decide
example : render 3 "app" [{ mainNames with locals := ["x", "x"] }]
    [⟨[], .int, .letIn (.intLit 1) (.letIn (.intLit 2) (.var 0)), [], []⟩] = none := by decide
set_option maxRecDepth 4096 in
example : render 4 "app" [mainNames, ⟨"app.half", "half", ["n"], []⟩]
    [⟨[], .int, .call 1 [.intLit 4], [], []⟩,
     ⟨[.int], .int, .arith .div (.var 0) (.intLit 2), [.cmp .ge (.var 0) (.intLit 0)],
      [.cmp .le (.var 0) (.var 1)]⟩] =
    some (("module app;\n\n@id(\"app.main\")\nfn main() -> i64\n{\n    half(4)\n}\n\n" ++
      "@id(\"app.half\")\nfn half(n: i64) -> i64\n    requires n >= 0\n" ++
      "    ensures result <= n\n{\n    n / 2\n}\n").toList.map Char.toNat) := by decide
example : render 3 "app" [mainNames] [⟨[], .int, .intLit 1, [.intLit 1], []⟩] = none := by decide
example : render 3 "app" [mainNames] [⟨[], .int, .intLit 1, [.var 0], []⟩] = none := by decide
example : render 2 "app" [⟨"auto:app.main", "main", [], []⟩] [⟨[], .int, .intLit 1, [], []⟩] =
    some ("module app;\n\nfn main() -> i64\n{\n    1\n}\n".toList.map Char.toNat) := by decide
example : render 2 "app" [⟨"auto:lib.main", "main", [], []⟩] [⟨[], .int, .intLit 1, [], []⟩] =
    none := by decide
example : render 2 "app" [⟨"auto:app.start", "main", [], []⟩] [⟨[], .int, .intLit 1, [], []⟩] =
    none := by decide
example : render 2 "app.if" [mainNames] [⟨[], .int, .intLit 1, [], []⟩] = none := by decide

end KernelStack
