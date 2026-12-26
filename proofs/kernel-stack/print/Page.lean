/- Append after Say and Render. The source text of a program with statements.
   `Spells` compares tokens: a token is a word, an operator or a text literal,
   and white space and comments separate them. So the layout is not part of the
   claim. Expressions, clauses and names are those of the renderer of the other
   programs. Text literals have printable ASCII, tab, newline and carriage return. -/
namespace KernelStack
open Kernel0

/-- The effects are in the order of the `uses` line. -/
structure Label where
  id : String
  name : String
  uses : List String

private abbrev Tokens := List Text

private def word (c : Char) : Bool := c.isAlphanum || c == '_'

private def operators : List Text :=
  ["->", "==", "!=", "<=", ">=", "&&", "||", "+=", "-=", "*=", "/=", "%=", ".."].map
    String.toList

-- The declaration scan also sees character literals in unquoted code.
private def quoted (delimiter : Char) : Text → Option (Text × Text)
  | [] => none
  | '\\' :: c :: rest => do
    let (text, rest) ← quoted delimiter rest
    return ('\\' :: c :: text, rest)
  | c :: rest => do
    if c == delimiter then return ([c], rest)
    let (text, rest) ← quoted delimiter rest
    return (c :: text, rest)

private def tokens : Nat → Text → Option Tokens
  | _, [] => some []
  | 0, _ => none
  | fuel + 1, c :: rest =>
    if c == ' ' || c == '\n' then tokens fuel rest
    else if c == '/' && rest.head? == some '/' then tokens fuel (rest.dropWhile (· != '\n'))
    else if c == '"' || c == '\'' then do
      let (text, rest) ← quoted c rest
      return (c :: text) :: (← tokens fuel rest)
    else if word c then do
      let tail ← tokens fuel (rest.dropWhile word)
      return (c :: rest.takeWhile word) :: tail
    else if operators.contains (c :: rest.take 1) then do
      return (c :: rest.take 1) :: (← tokens fuel (rest.drop 1))
    else do
      return [c] :: (← tokens fuel rest)

private def lexed (text : Text) : Option Tokens := tokens text.length text

private def printWords : Tokens :=
  ["print", "println", "eprint", "eprintln", "string_format", "string_from_i64"].map String.toList

-- Mirror the file-wide bindings of parser/captured.rs. Keep at most one
-- entry per spelling. Quoted tokens and comments cannot declare anything.
private def bindings (fileWide : Bool) : Tokens → Tokens → Tokens
  | [], found => found
  | key :: rest, found =>
    let name := if fileWide then rest.head?.getD [] else key
    let binds := if fileWide then
        key == "fn".toList || key == "law".toList || key == "as".toList || key == "const".toList
      else rest.head? != some ['(']
    let found := if binds && printWords.contains name && !found.contains name then name :: found
      else found
    bindings fileWide rest found

/-- Even declarations outside a certified passage can change what a print
    means. Rust identifiers are ASCII. Outside literals and comments any
    accepted non-ASCII trivia separates tokens. Keep LF for line comments. -/
def printGlobals (source : List Nat) : List (List Char) :=
  let text := source.map fun n => if n == 10 || (32 ≤ n && n < 127) then Char.ofNat n else ' '
  match lexed text with
  | some ts => bindings true ts []
  | none => printWords

private def messageFree (bound : Tokens) : Message → Bool
  | .text _ => true
  | .number _ => !bound.contains "string_from_i64".toList
  | .format _ => !bound.contains "string_format".toList
  | .join a b => messageFree bound a && messageFree bound b

private def printWord (err line : Bool) : String :=
  (if err then "e" else "") ++ (if line then "println" else "print")

/-- Check only primitives used by this tree. Ordinary calls to user
    functions retain their usual declaration and signature checks. -/
def printsFree (bound : List (List Char)) : Talk → Bool
  | .print err line msg rest =>
    !bound.contains (printWord err line).toList && messageFree bound msg && printsFree bound rest
  | .fork _ a b => printsFree bound a && printsFree bound b
  | .when _ a b rest => printsFree bound a && printsFree bound b && printsFree bound rest
  | .bind _ rest | .act _ rest | .set _ _ rest => printsFree bound rest
  | .loop _ body rest | .count _ _ body rest | .turn body rest =>
    printsFree bound body && printsFree bound rest
  | _ => true

private def expect : Tokens → Tokens → Option Tokens
  | [], rest => some rest
  | t :: ts, u :: rest => if t == u then expect ts rest else none
  | _ :: _, [] => none

private def eat (keys : List String) : Tokens → Option Tokens := expect (keys.map String.toList)

private def eatText (text : Text) (ts : Tokens) : Option Tokens := do expect (← lexed text) ts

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

private def typed (decls : Declarations) (env : List Spelling) (fuel : Nat) (want : Ty)
    (e : Expr) : Option Text := do
  let (text, ty) ← expressionText decls env fuel 0 e
  guard (ty == want)
  return text

private def formatText (decls : Declarations) (env : List Spelling) (fuel : Nat) :
    List (Sum (List Nat) Expr) → Option (Text × List Text)
  | [] => some ([], [])
  | .inl bytes :: rest => do
    let text ← escaped true bytes
    let (tail, args) ← formatText decls env fuel rest
    return (text ++ tail, args)
  | .inr e :: rest => do
    let text ← typed decls env fuel .int e
    let (tail, args) ← formatText decls env fuel rest
    return ('{' :: '}' :: tail, text :: args)

private def messageText (decls : Declarations) (env : List Spelling) (fuel : Nat) :
    Message → Option Text
  | .text bytes => do return '"' :: ((← escaped false bytes) ++ ['"'])
  | .number e => do
    return "string_from_i64(".toList ++ ((← typed decls env fuel .int e) ++ [')'])
  | .join a b => do
    let left ← messageText decls env fuel a
    let right ← messageText decls env fuel b
    let right := match b with | .join .. => '(' :: right ++ [')'] | _ => right
    return left ++ (" + ".toList ++ right)
  | .format parts => do
    let (template, args) ← formatText decls env fuel parts
    return "string_format(\"".toList ++ (template ++ ('"' ::
      ((args.map fun a => ", ".toList ++ a).flatten ++ [')'])))

private def strip : Text → Text → Option Text
  | [], text => some text
  | c :: cs, d :: text => if c == d then strip cs text else none
  | _ :: _, [] => none

-- The template of `println("{n} of {}", e)`, without its first quote: the arguments that
-- follow it. A field with a name is that binding.
private def template (decls : Declarations) (env : List Spelling) (fuel : Nat) :
    List (Sum (List Nat) Expr) → Text → Option (List Text)
  | [], text => if text == ['"'] then some [] else none
  | .inl bytes :: rest, text => do
    template decls env fuel rest (← strip (← escaped true bytes) text)
  | .inr e :: rest, text => do
    let text ← strip ['{'] text
    let named : Option Text := match e with
      | .var j => do
        let (name, ty) ← env[j]?
        guard (ty == .int)
        strip (name ++ ['}']) text
      | _ => none
    match named with
    | some text => template decls env fuel rest text
    | none => do
      let args ← template decls env fuel rest (← strip ['}'] text)
      return (← typed decls env fuel .int e) :: args

-- A standalone quoted print can capture expressions before parsing
-- (parser/captured.rs). Admit only openings known not to start a value:
-- empty braces, digits alone, a leading space, or a key followed by
-- ": " as in {n: 1} and {"a": 1}. Check *every* opening so {{n}} cannot
-- pass as literal bytes either. It lowers to a string-valued argument.
private def inertOpening (rest : Text) : Bool :=
  match rest with
  | [] | '{' :: _ | '}' :: _ | ' ' :: _ => true
  | '"' :: tail =>
    match tail.dropWhile word with
    | '"' :: ':' :: ' ' :: _ => true
    | _ => false
  | _ =>
    match rest.dropWhile word with
    | ':' :: ' ' :: _ => true
    | '}' :: _ => (rest.takeWhile word).all Char.isDigit
    | _ => false

private def plainLine : Text → Bool
  | [] => true
  | '{' :: rest => inertOpening rest && plainLine rest
  | _ :: rest => plainLine rest

/-- Only the whole argument can be a shorthand template. Joined literals
    stay literal and explicit string_format uses its own doubled braces. -/
private def printedTokens (decls : Declarations) (env : List Spelling) (fuel : Nat)
    (message : Message) (ts : Tokens) : Option Tokens :=
  (do
    let text ← messageText decls env fuel message
    if let .text bytes := message then guard (plainLine (bytes.map Char.ofNat))
    eatText text ts) <|>
    match message, ts with
    | .format parts, ('"' :: text) :: rest => do
      -- Without values, e.g. println("{{}}"), no braces are collapsed.
      guard (parts.any fun part => match part with | .inr _ => true | .inl _ => false)
      let args ← template decls env fuel parts text
      args.foldlM (fun rest arg => do eatText arg (← eat [","] rest)) rest
    | _, _ => none

-- No token has the character 0, so nothing can read or set such a binding.
private def unread : Spelling := ([Char.ofNat 0], .int)

private def fresh (env : List Spelling) (name : Text) : Bool :=
  identifier (String.ofList name) && env.all fun s => s.1 != name

/-- `let name = `, and the name. A type may be written after it. -/
private def named (env : List Spelling) (ts : Tokens) : Option (Text × Bool × Option Text × Tokens) := do
  let ts ← eat ["let"] ts
  let writable := ts.head? == some "mut".toList
  let name :: ts := if writable then ts.drop 1 else ts | none
  guard (fresh env name)
  let (said, ts) := match ts with
    | [':'] :: ty :: rest => (some ty, rest)
    | ts => (none, ts)
  return (name, writable, said, ← eat ["="] ts)

-- An unbraced else-if cannot include an operator after its final brace.
-- For example, in "else if b { 2 } else { 3 } + 5", the addition is outside.
private def conditionalArm : Expr → Bool
  | .ite .. => true
  | _ => false

/-- An expression that is all of a value, or with `block` a block of an `if` there, which
    can have a `let`. -/
private def valueTokens (decls : Declarations) (fuel : Nat) :
    Expr → Bool → List Spelling → Tokens → Option (Ty × Tokens)
  | .letIn a b, block, env, ts => do
    guard block
    let (name, _, said, ts) ← named env ts
    let (ty, ts) ← valueTokens decls fuel a false env ts
    guard (said.all (· == (tyText ty).toList))
    valueTokens decls fuel b true ((name, ty) :: env) (← eat [";"] ts)
  | .ite c yes no, _, env, ts => (do
      let (text, ty) ← expressionText decls env fuel 0 (.ite c yes no)
      return (ty, ← eatText text ts)) <|> do
    let test ← typed decls env fuel .bool c
    let ts ← eat ["{"] (← eatText test (← eat ["if"] ts))
    let (ty, ts) ← valueTokens decls fuel yes true env ts
    let ts ← eat ["}", "else"] ts
    let (other, ts) ← (do
        let (other, ts) ← valueTokens decls fuel no true env (← eat ["{"] ts)
        return (other, ← eat ["}"] ts)) <|> (do
      guard (conditionalArm no && ts.head? == some "if".toList)
      valueTokens decls fuel no false env ts)
    guard (ty == other)
    return (ty, ts)
  | e, _, env, ts => do
    let (text, ty) ← expressionText decls env fuel 0 e
    return (ty, ← eatText text ts)
termination_by structural e => e

private def wanted (decls : Declarations) (env : List Spelling) (fuel : Nat) (want : Ty) (e : Expr)
    (ts : Tokens) : Option Tokens := do
  let (ty, ts) ← valueTokens decls fuel e false env ts
  guard (ty == want)
  return ts

private def assigned (decls : Declarations) (env : List Spelling) (fuel index : Nat) (e : Expr)
    (writable : List Text) (ts : Tokens) : Option Tokens := do
  let (name, ty) ← env[index]?
  guard (writable.contains name)
  let rest ← expect [name] ts
  (do wanted decls env fuel ty e (← eat ["="] rest)) <|>
    match e with
    | .arith op (.var j) amount => do
      guard (j = index)
      let (text, _) ← expressionText decls env fuel 0 amount
      eatText text (← eat [(arithText op).1 ++ "="] rest)
    | _ => none

-- Only loop bodies may end with the legacy unused zero. In an if arm,
-- a written zero is a value and a following minus can be subtraction.
private inductive TalkSite where
  | block | chain | loopBody
  deriving BEq

-- `early` is the block of an `if` without `else` that ends with `return`. The
-- compiler takes the statements after such an `if` as its other block.
-- fresh forbids shadowing. Only a let mut adds a writable name, and only
-- for its continuation. Parameters and range variables are read-only.
-- In an unbraced else-if, read exactly one conditional. In particular,
-- neither a return guard's implicit alternative nor a statement's continuation
-- may take tokens after the chain. A braced block starts a fresh sequence.
private def talkTokens (decls : Declarations) (ret : Ty) (fuel : Nat) (writable : List Text)
    (site : TalkSite) :
    Talk → Bool → List Spelling → Tokens → Option Tokens
  | .done e, false, env, ts => do
    guard (site != .chain || conditionalArm e)
    wanted decls env fuel ret e ts
  | .done e, true, env, ts | .give e, _, env, ts => do
    eat [";"] (← wanted decls env fuel ret e (← eat ["return"] ts))
  | .close, false, _, ts =>
    some (if site == .loopBody && ts.take 2 == [['0'], ['}']] then ts.drop 1 else ts)
  | .leave again, _, _, ts => eat [if again then "continue" else "break", ";"] ts
  | .fork c yes no, early, env, ts => do
    let test ← typed decls env fuel .bool c
    let inside ← eat ["{"] (← eatText test (← eat ["if"] ts))
    (do
      guard (site != .chain)
      let rest ← eat ["}"] (← talkTokens decls ret fuel writable .block yes true env inside)
      -- If every preceding arm exits, the last guard may take the suffix
      -- as its implicit alternative (parser/return_flow.rs).
      let rest := match no with
        | .fork .. => if rest.take 2 == ["else".toList, "if".toList] then rest.drop 1 else rest
        | _ => rest
      talkTokens decls ret fuel writable site no early env rest) <|> (do
      let rest ← eat ["}"] (← talkTokens decls ret fuel writable .block yes early env inside)
      match no with
      | .close => guard (!early); (do eat ["}"] (← eat ["else", "{"] rest)) <|> some rest
      | _ =>
        let rest ← eat ["else"] rest
        (do eat ["}"] (← talkTokens decls ret fuel writable .block no early env (← eat ["{"] rest))) <|> (do
          guard (rest.head? == some "if".toList)
          talkTokens decls ret fuel writable .chain no early env rest))
  | .bind e rest, early, env, ts => do
    let (name, canWrite, said, ts) ← named env ts
    let (ty, ts) ← valueTokens decls fuel e false env ts
    guard (said.all (· == (tyText ty).toList))
    let writable := if canWrite then name :: writable else writable
    talkTokens decls ret fuel writable site rest early ((name, ty) :: env) (← eat [";"] ts)
  | .act e rest, early, env, ts => do
    guard (site != .chain)
    let (text, _) ← expressionText decls env fuel 0 e
    talkTokens decls ret fuel writable site rest early (unread :: env) (← eat [";"] (← eatText text ts))
  | .set index e rest, early, env, ts => do
    let ts ← assigned decls env fuel index e writable ts
    talkTokens decls ret fuel writable site rest early env (← eat [";"] ts)
  | .print err line message rest, early, env, ts => do
    let name := printWord err line
    let inside ← eat [name, "("] ts
    let ts ← eat [")", ";"] (← printedTokens decls env fuel message inside)
    talkTokens decls ret fuel writable site rest early (unread :: env) ts
  | .when c yes no rest, early, env, ts => do
    let test ← typed decls env fuel .bool c
    let ts ← eat ["{"] (← eatText test (← eat ["if"] ts))
    let ts ← eat ["}"] (← talkTokens decls ret fuel writable .block yes false env ts)
    let ts ← match no with
      | .close => (do eat ["}"] (← eat ["else", "{"] ts)) <|> some ts
      | _ => do
        let ts ← eat ["else"] ts
        (do eat ["}"] (← talkTokens decls ret fuel writable .block no false env (← eat ["{"] ts))) <|> (do
          guard (ts.head? == some "if".toList)
          talkTokens decls ret fuel writable .chain no false env ts)
    if site == .chain then
      guard (!early)
      match rest with
      | .close => some ts
      | _ => none
    else talkTokens decls ret fuel writable site rest early (unread :: env) ts
  | .loop c body rest, early, env, ts => do
    let test ← typed decls env fuel .bool c
    let ts ← (do eat ["{"] (← eatText test (← eat ["while"] ts))) <|> (do
      guard (test == "true".toList)
      eat ["loop", "{"] ts)
    let ts ← eat ["}"] (← talkTokens decls ret fuel writable .loopBody body false env ts)
    talkTokens decls ret fuel writable site rest early env ts
  | .count low high body rest, early, env, ts => do
    let name :: ts ← eat ["for"] ts | none
    guard (fresh env name)
    let ts ← eatText (← typed decls env fuel .int low) (← eat ["in"] ts)
    let limit := typed decls (unread :: env) fuel .int
    let ts ← (do eatText (← limit high) (← eat [".."] ts)) <|>
      -- `a..=b` is another spelling of `a..b + 1`.
      match high with
      | .arith .add last (.intLit 1) => do eatText (← limit last) (← eat ["..", "="] ts)
      | .intLit next => do eatText (← limit (.intLit (next - 1))) (← eat ["..", "="] ts)
      | _ => none
    let ts ← eat ["{"] ts
    let hidden := unread :: unread :: env
    let ts ← eat ["}"] (← talkTokens decls ret fuel writable .loopBody body false ((name, .int) :: hidden) ts)
    talkTokens decls ret fuel writable site rest early hidden ts
  | _, _, _, _ => none

private def paramTokens : List Ty → Tokens → Option (List Spelling × Tokens)
  | [], ts => some ([], ts)
  | ty :: types, ts => do
    let name :: ts := ts | none
    let ts ← eat [":", tyText ty] ts
    let ts ← if types.isEmpty then some ts else eat [","] ts
    let (names, rest) ← paramTokens types ts
    guard (fresh names name)
    return ((name, ty) :: names, rest)

private def effectTokens (keyword : String) (effects : List String) (ts : Tokens) :
    Option Tokens := do
  guard (effects.all (fun e => e == "process.stdout.write" || e == "process.stderr.write") &&
    distinctNames effects)
  -- The compiler adds a line that the source leaves out.
  if effects.isEmpty || ts.head? != some keyword.toList then return ts
  let names := ", ".toList.intercalate (effects.map String.toList)
  eat ["}"] (← eatText names (← eat [keyword, "{"] ts))

private def clauseTokens (decls : Declarations) (env : List Spelling) (fuel : Nat)
    (keyword : String) : List Expr → Tokens → Option Tokens
  | [], ts => some ts
  | e :: rest, ts => do
    let text ← typed decls env fuel .bool e
    clauseTokens decls env fuel keyword rest (← eatText text (← eat [keyword] ts))

private def functionTokens (moduleName : String) (decls : Declarations) (fuel : Nat) :
    List (Label × TalkFun) → Tokens → Option Tokens
  | [], ts => some ts
  | (label, fn) :: rest, ts => do
    let derived := label.id.toList == automatic moduleName label.name
    guard ((derived || dotted label.id) && identifier label.name)
    if label.name == "main" then guard (fn.params.isEmpty && fn.ret == .int)
    let ts ← if derived then some ts else
      eatText ("@id(\"".toList ++ (label.id.toList ++ "\")".toList)) ts
    let ts ← eat ["fn", label.name, "("] ts
    -- In this scalar profile, a non-call occurrence in a function is
    -- a parameter, a local (including a loop variable), or its use.
    let locals := bindings false (ts.takeWhile (· != "fn".toList)) []
    guard (printsFree locals fn.body)
    let (env, ts) ← paramTokens fn.params ts
    let ts ← eat [")", "->", tyText fn.ret] ts
    let ts ← effectTokens "uses" label.uses ts
    let ts ← clauseTokens decls env fuel "requires" fn.requires ts
    let ts ← clauseTokens decls (("result".toList, fn.ret) :: env) fuel "ensures" fn.ensures ts
    let ts ← eat ["{"] ts
    let ts ← eat ["}"] (← talkTokens decls fn.ret fuel [] .block fn.body false env ts)
    functionTokens moduleName decls fuel rest ts

/-- Whether the source text spells this program. -/
def spells (fuel : Nat) (moduleName : String) (permits : List String) (labels : List Label)
    (P : List TalkFun) (source : List Nat) : Bool := Option.isSome do
  guard (source.all fun c => c == 10 || (32 ≤ c && c < 127))
  guard (dotted moduleName && labels.length == P.length)
  let ids := labels.map Label.id
  let displays := labels.map Label.name
  guard (displays.contains "main" && distinctNames ids && distinctNames displays)
  -- Expressions need the name and the types of a function they call.
  let decls := labels.zipWith (fun l fn =>
    (⟨l.id, l.name, [], []⟩, ⟨fn.params, fn.ret, .intLit 0, [], []⟩)) P
  let ts ← lexed (source.map Char.ofNat)
  let globals := bindings true ts []
  guard (P.all fun f => printsFree globals f.body)
  let ts ← eat [";"] (← eatText moduleName.toList (← eat ["module"] ts))
  let ts ← effectTokens "permit" permits ts
  let [] ← functionTokens moduleName decls fuel (labels.zip P) ts | none
  some ()

private def out : List String := ["process.stdout.write"]
private def bytes (text : String) : List Nat := text.toList.map Char.toNat

set_option maxRecDepth 8192 in
example : spells 4 "app" out [⟨"app.main", "main", out⟩]
    [⟨[], .int, .print false true (.join (.text [97, 34]) (.format [.inl [123], .inr (.intLit 3)]))
      (.done (.intLit 0)), [], []⟩] (bytes "module app; permit { process.stdout.write }
@id(\"app.main\") fn main() -> i64 uses { process.stdout.write } // a comment
{ println(\"a\\\"\" + string_format(\"{{{}\", 3)); 0 }") = true := by decide
-- A field can name its binding. The braces around text are doubled.
set_option maxRecDepth 8192 in
example : [("println(\"{{{n} of {}\", n * 2)", true), ("println(\"{{{} of {}\", n, n * 2)", true),
      ("println(\"{{{m} of {}\", n * 2)", false), ("println(\"{{{n} of {}\", n)", false),
      ("println(\"{{{n} of {}\", n * 2, n)", false)].all fun (line, same) =>
    spells 4 "app" [] [⟨"auto:app.show", "show", []⟩, ⟨"auto:app.main", "main", []⟩]
      [⟨[.int], .int, .print false true (.format [.inl [123], .inr (.var 0), .inl [32, 111, 102, 32],
        .inr (.arith .mul (.var 0) (.intLit 2))]) (.done (.var 1)), [], []⟩,
       ⟨[], .int, .done (.intLit 0), [], []⟩]
      (bytes ("module app; fn show(n: i64) -> i64 { " ++ line ++ "; n } fn main() -> i64 { 0 }"))
      == same := by decide +kernel
-- The byte count of a print has no spelling.
set_option maxRecDepth 8192 in
example : spells 4 "app" out [⟨"app.main", "main", out⟩]
    [⟨[], .int, .print false true (.text []) (.done (.var 0)), [], []⟩]
    (bytes "module app; permit { process.stdout.write } @id(\"app.main\") fn main() -> i64
uses { process.stdout.write } { println(\"\"); 0 }") = false := by decide
-- An `if` without `return` does not skip what follows it.
private def skips (body : Talk) (text : String) : Bool :=
  spells 5 "app" [] [⟨"auto:app.main", "main", []⟩] [⟨[], .int, body, [], []⟩]
    (bytes ("module app; fn main() -> i64 { " ++ text ++ " }"))
set_option maxRecDepth 8192 in
example : skips (.fork (.boolLit true) (.done (.intLit 1)) (.done (.intLit 2)))
      "if true { return 1; } 2" = true ∧
    skips (.fork (.boolLit true) (.done (.intLit 1)) (.done (.intLit 2)))
      "if true { 1 } else { 2 }" = true ∧
    skips (.fork (.boolLit true) .close (.done (.intLit 2))) "if true { } 2" = false ∧
    skips (.fork (.boolLit true) (.done (.intLit 1)) (.done (.intLit 2)))
      "if true { 1 } 2" = false := by decide
-- A `let` in a block of an expression. Its name ends with the block.
private def binds (yes no : Expr) (text : String) : Bool :=
  skips (.bind (.ite (.boolLit true) yes no) (.done (.var 0))) ("let a = " ++ text ++ "; a")
set_option maxRecDepth 8192 in
example : binds (.letIn (.intLit 1) (.arith .add (.var 0) (.intLit 2))) (.intLit 3)
      "if true { let b: i64 = 1; b + 2 } else { 3 }" = true ∧
    binds (.intLit 3) (.ite (.boolLit false) (.intLit 4) (.letIn (.intLit 1) (.var 0)))
      "if true { 3 } else if false { 4 } else { let b = 1; b }" = true ∧
    binds (.letIn (.intLit 1) (.var 0)) (.intLit 3) "if true { let b = 2; b } else { 3 }" = false ∧
    binds (.letIn (.intLit 1) (.var 0)) (.intLit 3) "if true { let b = 1; b } else { b }" = false := by
  decide +kernel

-- Keep the tree and all token offsets fixed when erasing `mut` (#3185).
private def writesTotal (word : String) : Bool :=
  skips (.bind (.intLit 1) (.set 0 (.intLit 2) (.done (.var 0))))
    ("let " ++ word ++ " total = 1; total = 2; total")

private def sumsRange (word : String) : Bool :=
  skips (.bind (.intLit 1) (.count (.intLit 0) (.intLit 2)
    (.set 3 (.arith .add (.var 3) (.var 0)) .close) (.done (.var 2))))
    ("let " ++ word ++ " total = 1; for i in 0..2 { total += i; } total")

set_option maxRecDepth 8192 in
example : writesTotal "mut" = true ∧ writesTotal "   " = false ∧
    sumsRange "mut" = true ∧ sumsRange "   " = false ∧
    skips (.count (.intLit 0) (.intLit 2) (.set 0 (.intLit 1) .close) (.done (.intLit 0)))
      "for i in 0..2 { i = 1; } 0" = false ∧
    spells 5 "app" [] [⟨"auto:app.f", "f", []⟩, ⟨"auto:app.main", "main", []⟩]
      [⟨[.int], .int, .set 0 (.intLit 1) (.done (.var 0)), [], []⟩,
       ⟨[], .int, .done (.intLit 0), [], []⟩]
      (bytes "module app; fn f(n: i64) -> i64 { n = 1; n } fn main() -> i64 { 0 }") = false := by
  decide +kernel

private def writesLine (extra : String) (body : String) : Bool :=
  spells 8 "app" [] [⟨"auto:app.main", "main", []⟩, ⟨"auto:app." ++ extra, extra, []⟩]
    [⟨[], .int, .print false true (.text [120]) (.done (.intLit 0)), [], []⟩,
     ⟨[.int], .int, .done (.var 0), [], []⟩]
    (bytes ("module app; fn main() -> i64 { " ++ body ++ " } fn " ++ extra ++
      "(println: i64) -> i64 { println }"))

set_option maxRecDepth 8192 in
example : writesLine "other" "println(\"x\"); 0" = true ∧
    writesLine "println" "println(\"x\"); 0" = false ∧
    spells 8 "app" [] [⟨"auto:app.main", "main", []⟩]
      [⟨[], .int, .bind (.intLit 1) (.print false true (.text [120]) (.done (.intLit 0))),
        [], []⟩] (bytes "module app; fn main() -> i64 { let println = 1; println(\"x\"); 0 }") =
      false := by decide +kernel
end KernelStack
