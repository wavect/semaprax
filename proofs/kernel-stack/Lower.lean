/- Append after Kernel0, Host and Eval. Symbolic instruction semantics,
   before assigning local indices, function indices or binary encodings. -/
namespace KernelStack
open Kernel0

inductive Instr where
  | push (v : Val)
  | get (j : Nat)
  | arith (op : ArithOp)
  | cmp (op : CmpOp)
  | neg
  | flip
  | branch (yes no : List Instr)
  | bind (body : List Instr)
  | call (f arity : Nat)
  -- Stop with the given clause unless the top value is true.
  | demand (clause : Nat)
  -- Keep the result while the clauses of `ensures` run on an empty stack.
  | result (checks : List Instr)
  deriving Repr

mutual
def compile : Expr → List Instr
  | .intLit n => [.push (.i n)]
  | .boolLit b => [.push (.b b)]
  | .var j => [.get j]
  | .arith op a b => compile a ++ (compile b ++ [.arith op])
  | .cmp op a b => compile a ++ (compile b ++ [.cmp op])
  | .neg a => compile a ++ [.neg]
  | .not a => compile a ++ [.flip]
  | .and a b => compile a ++ [.branch (compile b) [.push (.b false)]]
  | .or a b => compile a ++ [.branch [.push (.b true)] (compile b)]
  | .ite a b d => compile a ++ [.branch (compile b) (compile d)]
  | .letIn a b => compile a ++ [.bind (compile b)]
  | .call f args => compileArgs args ++ [.call f args.length]

def compileArgs : List Expr → List Instr
  | [] => []
  | a :: es => compile a ++ compileArgs es
end

abbrev Table := List (Nat × List Instr)

def compileChecks (clause : Nat) : List Expr → List Instr
  | [] => []
  | q :: qs => compile q ++ ([.demand clause] ++ compileChecks clause qs)

def compileFun (fd : Fun) : List Instr :=
  compileChecks 1 fd.requires ++ (compile fd.body ++ [.result (compileChecks 2 fd.ensures)])

def compileProgram (P : Prog) : Table :=
  P.map fun fd => (fd.params.length, compileFun fd)

def place (r : Result) (s : List Val) : Results := r.map fun v => v :: s

def keep (r : Except Fault Unit) (s : List Val) : Results := r.map fun _ => s

-- The first argument is evaluated first and ends up deepest on the stack.
def placeArgs (r : Results) (s : List Val) : Results := r.map fun vs => vs.reverse ++ s

/-- Finite execution of instruction sequences, with the top of stack at
    the head. Sequencing resumes in the caller's environment only on success.
    The table contains only arities and instruction bodies. -/
inductive Run (T : Table) : Env → List Instr → List Val → Results → Prop where
  | empty {ρ s} : Run T ρ [] s (.ok s)
  | seq {ρ code tail s mid out} (first : Run T ρ code s (.ok mid))
      (next : Run T ρ tail mid out) : Run T ρ (code ++ tail) s out
  | stop {ρ code tail s c} (first : Run T ρ code s (.error c)) :
      Run T ρ (code ++ tail) s (.error c)
  | push {ρ s v} : Run T ρ [.push v] s (.ok (v :: s))
  | get {ρ s j v} (read : ρ[j]? = some v) : Run T ρ [.get j] s (.ok (v :: s))
  | arith {ρ s op x y} :
      Run T ρ [.arith op] (.i y :: .i x :: s) (place (KernelStack.arith op x y) s)
  | cmpI {ρ s op x y} :
      Run T ρ [.cmp op] (.i y :: .i x :: s) (.ok (.b (evalCmp op x y) :: s))
  | cmpB {ρ s op x y} (hop : BoolEquality op) :
      Run T ρ [.cmp op] (.b y :: .b x :: s) (.ok (.b (evalBoolCmp op x y) :: s))
  | neg {ρ s x} : Run T ρ [.neg] (.i x :: s) (place (negate x) s)
  | flip {ρ s x} : Run T ρ [.flip] (.b x :: s) (.ok (.b (!x) :: s))
  | yes {ρ s yes no out} (branch : Run T ρ yes s out) :
      Run T ρ [.branch yes no] (.b true :: s) out
  | no {ρ s yes no out} (branch : Run T ρ no s out) :
      Run T ρ [.branch yes no] (.b false :: s) out
  | bind {ρ s v body out} (inner : Run T (v :: ρ) body s out) :
      Run T ρ [.bind body] (v :: s) out
  | call {ρ s f vs body r} (lookup : T[f]? = some (vs.length, body))
      (inner : Run T vs body [] (place r [])) :
      Run T ρ [.call f vs.length] (vs.reverse ++ s) (place r s)
  | demand {ρ s k} : Run T ρ [.demand k] (.b true :: s) (.ok s)
  | broken {ρ s k} : Run T ρ [.demand k] (.b false :: s) (.error (.contract k))
  | result {ρ s v checks r} (inner : Run T (v :: ρ) checks [] (keep r [])) :
      Run T ρ [.result checks] (v :: s) (keep r (v :: s))

private theorem arg_count {P ρ es vs} (h : Args P ρ es (.ok vs)) : es.length = vs.length := by
  induction es generalizing vs with
  | nil => cases h; rfl
  | cons _ _ ih => cases h with | cons _ t => simp [ih t]

/-- Every finite evaluation runs on any caller stack. Success pushes one
    value above the unchanged stack. Failure preserves the selected code. -/
theorem simulate {P : Prog} {ρ : Env} {e : Expr} {r : Result}
    (h : Eval P ρ e r) (s : List Val) :
    Run (compileProgram P) ρ (compile e) s (place r s) := by
  induction h using Eval.rec
      (motive_2 := fun ρ es r _ => ∀ s, Run (compileProgram P) ρ (compileArgs es) s (placeArgs r s))
      (motive_3 := fun k ρ qs r _ => ∀ s, Run (compileProgram P) ρ (compileChecks k qs) s (keep r s))
      (motive_4 := fun vs fd r _ => ∀ s, Run (compileProgram P) vs (compileFun fd) s (place r s))
      generalizing s with
  | int n hn => exact .push
  | bool b => exact .push
  | var read => exact .get read
  | bin _ _ _ _ _ l r => exact .seq (l s) (.seq (r _) .arith)
  | binL _ _ _ l => exact .stop (l s)
  | binR _ _ _ l r => exact .seq (l s) (.stop (r _))
  | cmpI _ _ _ l r => exact .seq (l s) (.seq (r _) .cmpI)
  | cmpB _ hop _ _ l r => exact .seq (l s) (.seq (r _) (.cmpB hop))
  | cmpL _ _ _ l => exact .stop (l s)
  | cmpR _ _ _ l r => exact .seq (l s) (.stop (r _))
  | neg _ _ v => exact .seq (v s) .neg
  | negErr _ v => exact .stop (v s)
  | flip _ v => exact .seq (v s) .flip
  | flipErr _ v => exact .stop (v s)
  | andT _ _ l rhs => exact .seq (l s) (.yes (rhs s))
  | andF _ _ l => exact .seq (l s) (.no .push)
  | andErr _ _ l => exact .stop (l s)
  | orT _ _ l => exact .seq (l s) (.yes .push)
  | orF _ _ l rhs => exact .seq (l s) (.no (rhs s))
  | orErr _ _ l => exact .stop (l s)
  | yes _ _ _ l rhs => exact .seq (l s) (.yes (rhs s))
  | no _ _ _ l rhs => exact .seq (l s) (.no (rhs s))
  | condErr _ _ _ l => exact .stop (l s)
  | bind _ _ l body => exact .seq (l s) (.bind (body s))
  | bindErr _ _ l => exact .stop (l s)
  | invoke lookup arity argv _ args body =>
    rw [compile, arg_count argv]
    exact .seq (args s) (.call (by simp [compileProgram, lookup, arity]) (body []))
  | argErr _ _ args => exact .stop (args s)
  | nil => exact .empty
  | cons _ _ head tail =>
    simp only [compileArgs, placeArgs, Except.map, List.reverse_cons, List.append_assoc,
      List.singleton_append]
    exact .seq (head _) (tail _)
  | headErr _ _ head => exact .stop (head _)
  | tailErr _ _ head tail => exact .seq (head _) (tail _)
  | done => exact .empty
  | holds _ _ now rest => exact .seq (now _) (.seq .demand (rest _))
  | broken _ _ now => exact .seq (now _) (.stop .broken)
  | stop _ _ now => exact .stop (now _)
  | value _ _ _ pre body post => exact .seq (pre _) (.seq (body _) (.result (post [])))
  | refused _ pre => exact .stop (pre _)
  | failed _ _ pre body => exact .seq (pre _) (.stop (body _))
  | broke _ _ _ pre body post => exact .seq (pre _) (.seq (body _) (.result (post [])))

theorem simulateArgs {P : Prog} {ρ : Env} {es : List Expr} {r : Results}
    (h : Args P ρ es r) (s : List Val) :
    Run (compileProgram P) ρ (compileArgs es) s (placeArgs r s) := by
  induction es generalizing r s with
  | nil => cases h; exact .empty
  | cons _ _ ih =>
    cases h with
    | cons h t =>
      simp only [compileArgs, placeArgs, Except.map, List.reverse_cons, List.append_assoc,
        List.singleton_append]
      exact .seq (simulate h s) (ih t _)
    | headErr _ h => exact .stop (simulate h s)
    | tailErr h t => exact .seq (simulate h s) (ih t _)

#print axioms simulate
#print axioms simulateArgs
end KernelStack
