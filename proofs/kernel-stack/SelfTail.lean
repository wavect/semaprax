/- Append after Kernel0, wasm-arithmetic/Host and Eval. A direct self call in
   tail position restarts the function in the same frame. This file proves that
   the restart loop has exactly the evaluations of the ordinary call. -/
namespace KernelStack
open Kernel0

/-- How one pass over the body ends: with the function's result, or with the
    evaluated arguments of a self tail call. -/
inductive Pass where
  | done (r : Result)
  | again (vs : List Val)

/-- The call that the compiler turns into a jump (`hir::self_tail::sites`). -/
def Restarts (f arity : Nat) : Expr → Prop
  | .call g args => g = f ∧ args.length = arity
  | _ => False

/-- An expression that passes no tail position on to a part of it. -/
def Closed : Expr → Prop
  | .ite .. | .and .. | .or .. | .letIn .. => False
  | _ => True

/-- One pass over an expression in tail position. The condition of `if`, the
    left operand of a lazy operator, the bound value of `let` and all arguments
    are not in tail position. A self tail call has only the `jump` rules. -/
inductive Tail (P : Prog) (f arity : Nat) : Env → Expr → Pass → Prop where
  | value {ρ e r} (closed : Closed e) (keeps : ¬ Restarts f arity e) (h : Eval P ρ e r) :
      Tail P f arity ρ e (.done r)
  | jump {ρ args vs} (count : args.length = arity) (argv : Args P ρ args (.ok vs)) :
      Tail P f arity ρ (.call f args) (.again vs)
  | jumpErr {ρ args c} (count : args.length = arity) (argv : Args P ρ args (.error c)) :
      Tail P f arity ρ (.call f args) (.done (.error c))
  | yes {ρ a b p} (d : Expr) (l : Eval P ρ a (.ok (.b true))) (t : Tail P f arity ρ b p) :
      Tail P f arity ρ (.ite a b d) p
  | no {ρ a d p} (b : Expr) (l : Eval P ρ a (.ok (.b false))) (t : Tail P f arity ρ d p) :
      Tail P f arity ρ (.ite a b d) p
  | condErr {ρ a c} (b d : Expr) (l : Eval P ρ a (.error c)) :
      Tail P f arity ρ (.ite a b d) (.done (.error c))
  | andT {ρ a b p} (l : Eval P ρ a (.ok (.b true))) (t : Tail P f arity ρ b p) :
      Tail P f arity ρ (.and a b) p
  | andF {ρ a} (b : Expr) (l : Eval P ρ a (.ok (.b false))) :
      Tail P f arity ρ (.and a b) (.done (.ok (.b false)))
  | andErr {ρ a c} (b : Expr) (l : Eval P ρ a (.error c)) :
      Tail P f arity ρ (.and a b) (.done (.error c))
  | orT {ρ a} (b : Expr) (l : Eval P ρ a (.ok (.b true))) :
      Tail P f arity ρ (.or a b) (.done (.ok (.b true)))
  | orF {ρ a b p} (l : Eval P ρ a (.ok (.b false))) (t : Tail P f arity ρ b p) :
      Tail P f arity ρ (.or a b) p
  | orErr {ρ a c} (b : Expr) (l : Eval P ρ a (.error c)) :
      Tail P f arity ρ (.or a b) (.done (.error c))
  | bind {ρ a b v p} (l : Eval P ρ a (.ok v)) (t : Tail P f arity (v :: ρ) b p) :
      Tail P f arity ρ (.letIn a b) p
  | bindErr {ρ a c} (b : Expr) (l : Eval P ρ a (.error c)) :
      Tail P f arity ρ (.letIn a b) (.done (.error c))

/-- The restart loop. Every iteration has only the parameters, so nothing of an
    earlier iteration survives; `n` counts the restarts. -/
inductive Loop (P : Prog) (f : Nat) (fd : Fun) : Nat → List Val → Result → Prop where
  | leave {vs r} (pass : Tail P f fd.params.length vs fd.body (.done r)) : Loop P f fd 0 vs r
  | next {n vs ws r} (pass : Tail P f fd.params.length vs fd.body (.again ws))
      (rest : Loop P f fd n ws r) : Loop P f fd (n + 1) vs r

/-- The loop replaces the body only. A clause of the contract would run again in
    every pass, so the function itself must have none. Other functions can. -/
def Bare (fd : Fun) : Prop := fd.requires = [] ∧ fd.ensures = []

theorem Bare.enter {P vs fd r} (bare : Bare fd) (h : Eval P vs fd.body r) : Enter P vs fd r := by
  have pre : Checks P 1 vs fd.requires (.ok ()) := by rw [bare.1]; exact .done
  cases r with
  | error c => exact .failed pre h
  | ok v => exact .value pre h (by rw [bare.2]; exact .done)

theorem Bare.body {P vs fd r} (bare : Bare fd) (h : Enter P vs fd r) : Eval P vs fd.body r := by
  obtain ⟨no, none⟩ := bare
  cases h with
  | value _ body _ => exact body
  | failed _ body => exact body
  | refused pre => rw [no] at pre; cases pre
  | broke _ _ post => rw [none] at post; cases post

theorem args_length {P ρ args vs} (h : Args P ρ args (.ok vs)) : vs.length = args.length := by
  induction args generalizing vs with
  | nil => cases h; rfl
  | cons a es ih => cases h with | cons _ t => simp [ih t]

/-- What the enclosing expression evaluates to once its pass has ended. A jump
    stands for the call that it replaces. -/
def Finishes (P : Prog) (fd : Fun) : Pass → Result → Prop
  | .done r, out => out = r
  | .again vs, out => vs.length = fd.params.length ∧ Eval P vs fd.body out

/-- Soundness of one pass. -/
theorem tail_sound {P f fd ρ e p out} (lookup : P[f]? = some fd) (bare : Bare fd)
    (h : Tail P f fd.params.length ρ e p) (rest : Finishes P fd p out) : Eval P ρ e out := by
  induction h with
  | value _ _ h => cases rest; exact h
  | jump _ argv => exact .invoke lookup rest.1 argv (bare.enter rest.2)
  | jumpErr _ argv => cases rest; exact .argErr f argv
  | yes d l _ ih => exact .yes d l (ih rest)
  | no b l _ ih => exact .no b l (ih rest)
  | condErr b d l => cases rest; exact .condErr b d l
  | andT l _ ih => exact .andT l (ih rest)
  | andF b l => cases rest; exact .andF b l
  | andErr b l => cases rest; exact .andErr b l
  | orT b l => cases rest; exact .orT b l
  | orF l _ ih => exact .orF l (ih rest)
  | orErr b l => cases rest; exact .orErr b l
  | bind l _ ih => exact .bind l (ih rest)
  | bindErr b l => cases rest; exact .bindErr b l

/-- A jump always supplies one value for each parameter. -/
theorem again_length {P f arity ρ e p} (h : Tail P f arity ρ e p) :
    ∀ vs, p = .again vs → vs.length = arity := by
  induction h with
  | jump count argv => intro vs same; cases same; exact (args_length argv).trans count
  | yes _ _ _ ih | no _ _ _ ih | andT _ _ ih | orF _ _ ih | bind _ _ ih => exact ih
  | _ => intro vs same; cases same

theorem loop_sound {P f fd n vs r} (lookup : P[f]? = some fd) (bare : Bare fd) (h : Loop P f fd n vs r) :
    Eval P vs fd.body r := by
  induction h with
  | leave pass => exact tail_sound lookup bare pass rfl
  | next pass _ ih => exact tail_sound lookup bare pass ⟨again_length pass _ rfl, ih⟩

/-- The number of calls of a finite evaluation, a measure for restarts. -/
inductive Calls (P : Prog) : Nat → Env → Expr → Result → Prop where
  | tree {n ρ e r} (h : Eval P ρ e r) (closed : Closed e) (plain : ∀ f args, e ≠ .call f args) :
      Calls P n ρ e r
  | argErr {n ρ args c} (f : Nat) (argv : Args P ρ args (.error c)) :
      Calls P n ρ (.call f args) (.error c)
  | invoke {n ρ f args fd vs r} (lookup : P[f]? = some fd) (arity : vs.length = fd.params.length)
      (argv : Args P ρ args (.ok vs)) (bare : Bare fd) (body : Calls P n vs fd.body r) :
      Calls P (n + 1) ρ (.call f args) r
  | guarded {n ρ f args fd vs r} (lookup : P[f]? = some fd) (arity : vs.length = fd.params.length)
      (argv : Args P ρ args (.ok vs)) (clauses : ¬ Bare fd) (enter : Enter P vs fd r) :
      Calls P n ρ (.call f args) r
  | yes {n ρ a b r} (d : Expr) (l : Eval P ρ a (.ok (.b true))) (t : Calls P n ρ b r) :
      Calls P n ρ (.ite a b d) r
  | no {n ρ a d r} (b : Expr) (l : Eval P ρ a (.ok (.b false))) (t : Calls P n ρ d r) :
      Calls P n ρ (.ite a b d) r
  | condErr {n ρ a c} (b d : Expr) (l : Eval P ρ a (.error c)) :
      Calls P n ρ (.ite a b d) (.error c)
  | andT {n ρ a b r} (l : Eval P ρ a (.ok (.b true))) (t : Calls P n ρ b r) :
      Calls P n ρ (.and a b) r
  | andF {n ρ a} (b : Expr) (l : Eval P ρ a (.ok (.b false))) :
      Calls P n ρ (.and a b) (.ok (.b false))
  | andErr {n ρ a c} (b : Expr) (l : Eval P ρ a (.error c)) : Calls P n ρ (.and a b) (.error c)
  | orT {n ρ a} (b : Expr) (l : Eval P ρ a (.ok (.b true))) :
      Calls P n ρ (.or a b) (.ok (.b true))
  | orF {n ρ a b r} (l : Eval P ρ a (.ok (.b false))) (t : Calls P n ρ b r) :
      Calls P n ρ (.or a b) r
  | orErr {n ρ a c} (b : Expr) (l : Eval P ρ a (.error c)) : Calls P n ρ (.or a b) (.error c)
  | bind {n ρ a b v r} (l : Eval P ρ a (.ok v)) (t : Calls P n (v :: ρ) b r) :
      Calls P n ρ (.letIn a b) r
  | bindErr {n ρ a c} (b : Expr) (l : Eval P ρ a (.error c)) : Calls P n ρ (.letIn a b) (.error c)

mutual
/-- Every finite evaluation has a finite chain of calls in tail position. -/
theorem calls_exist {P ρ e r} : Eval P ρ e r → ∃ n, Calls P n ρ e r
  | .yes d l t => let ⟨n, h⟩ := calls_exist t; ⟨n, .yes d l h⟩
  | .no b l t => let ⟨n, h⟩ := calls_exist t; ⟨n, .no b l h⟩
  | .condErr b d l => ⟨0, .condErr b d l⟩
  | .andT l t => let ⟨n, h⟩ := calls_exist t; ⟨n, .andT l h⟩
  | .andF b l => ⟨0, .andF b l⟩
  | .andErr b l => ⟨0, .andErr b l⟩
  | .orT b l => ⟨0, .orT b l⟩
  | .orF l t => let ⟨n, h⟩ := calls_exist t; ⟨n, .orF l h⟩
  | .orErr b l => ⟨0, .orErr b l⟩
  | .bind l t => let ⟨n, h⟩ := calls_exist t; ⟨n, .bind l h⟩
  | .bindErr b l => ⟨0, .bindErr b l⟩
  | .invoke k a v e => by
    obtain ⟨n, h⟩ := body_exists e
    exact (Classical.em (Bare _)).elim (fun bare => ⟨n + 1, .invoke k a v bare (h bare)⟩)
      fun clauses => ⟨0, .guarded k a v clauses e⟩
  | .argErr f v => ⟨0, .argErr f v⟩
  | .int n h => ⟨0, .tree (.int n h) trivial (by simp)⟩
  | .bool b => ⟨0, .tree (.bool b) trivial (by simp)⟩
  | .var h => ⟨0, .tree (.var h) trivial (by simp)⟩
  | .bin o l r x y => ⟨0, .tree (.bin o l r x y) trivial (by simp)⟩
  | .binL o b l => ⟨0, .tree (.binL o b l) trivial (by simp)⟩
  | .binR o l r => ⟨0, .tree (.binR o l r) trivial (by simp)⟩
  | .cmpI o l r => ⟨0, .tree (.cmpI o l r) trivial (by simp)⟩
  | .cmpB o k l r => ⟨0, .tree (.cmpB o k l r) trivial (by simp)⟩
  | .cmpL o b l => ⟨0, .tree (.cmpL o b l) trivial (by simp)⟩
  | .cmpR o l r => ⟨0, .tree (.cmpR o l r) trivial (by simp)⟩
  | .neg v h => ⟨0, .tree (.neg v h) trivial (by simp)⟩
  | .negErr v => ⟨0, .tree (.negErr v) trivial (by simp)⟩
  | .flip v => ⟨0, .tree (.flip v) trivial (by simp)⟩
  | .flipErr v => ⟨0, .tree (.flipErr v) trivial (by simp)⟩

theorem body_exists {P vs fd r} : Enter P vs fd r → ∃ n, Bare fd → Calls P n vs fd.body r
  | .value _ t _ => let ⟨n, h⟩ := calls_exist t; ⟨n, fun _ => h⟩
  | .failed _ t => let ⟨n, h⟩ := calls_exist t; ⟨n, fun _ => h⟩
  | .refused pre => ⟨0, fun bare => by rw [bare.1] at pre; cases pre⟩
  | .broke _ _ post => ⟨0, fun bare => by rw [bare.2] at post; cases post⟩
end

theorem calls_eval {P n ρ e r} (h : Calls P n ρ e r) : Eval P ρ e r := by
  induction h with
  | tree h => exact h
  | argErr f v => exact .argErr f v
  | invoke k a v bare _ ih => exact .invoke k a v (bare.enter ih)
  | guarded k a v _ enter => exact .invoke k a v enter
  | yes d l _ ih => exact .yes d l ih
  | no b l _ ih => exact .no b l ih
  | condErr b d l => exact .condErr b d l
  | andT l _ ih => exact .andT l ih
  | andF b l => exact .andF b l
  | andErr b l => exact .andErr b l
  | orT b l => exact .orT b l
  | orF l _ ih => exact .orF l ih
  | orErr b l => exact .orErr b l
  | bind l _ ih => exact .bind l ih
  | bindErr b l => exact .bindErr b l

/-- Completeness of one pass: it ends with the same result, or it jumps and
    fewer calls remain. -/
theorem tail_complete {P f fd n ρ e r} (lookup : P[f]? = some fd) (bare : Bare fd) (h : Calls P n ρ e r) :
    Tail P f fd.params.length ρ e (.done r) ∨
      ∃ m vs, m < n ∧ Tail P f fd.params.length ρ e (.again vs) ∧ Calls P m vs fd.body r := by
  induction h with
  | tree h closed plain =>
    refine .inl (.value closed ?_ h)
    intro again
    cases h <;> first | exact again | exact plain _ _ rfl
  | @argErr _ _ args _ g argv =>
    by_cases self : g = f ∧ args.length = fd.params.length
    · obtain ⟨rfl, count⟩ := self; exact .inl (.jumpErr count argv)
    · exact .inl (.value trivial self (.argErr g argv))
  | @invoke m _ g args _ vs _ k a argv other body _ =>
    by_cases self : g = f ∧ args.length = fd.params.length
    · obtain ⟨rfl, count⟩ := self
      cases lookup.symm.trans k
      exact .inr ⟨m, vs, Nat.lt_succ_self m, .jump count argv, body⟩
    · exact .inl (.value trivial self (.invoke k a argv (other.enter (calls_eval body))))
  | @guarded _ _ g args _ _ _ k a argv clauses enter =>
    by_cases self : g = f ∧ args.length = fd.params.length
    · obtain ⟨rfl, _⟩ := self
      cases lookup.symm.trans k
      exact absurd bare clauses
    · exact .inl (.value trivial self (.invoke k a argv enter))
  | yes d l _ ih =>
    exact ih.imp (.yes d l) fun ⟨m, vs, lt, t, b⟩ => ⟨m, vs, lt, .yes d l t, b⟩
  | no b l _ ih =>
    exact ih.imp (.no b l) fun ⟨m, vs, lt, t, c⟩ => ⟨m, vs, lt, .no b l t, c⟩
  | condErr b d l => exact .inl (.condErr b d l)
  | andT l _ ih => exact ih.imp (.andT l) fun ⟨m, vs, lt, t, b⟩ => ⟨m, vs, lt, .andT l t, b⟩
  | andF b l => exact .inl (.andF b l)
  | andErr b l => exact .inl (.andErr b l)
  | orT b l => exact .inl (.orT b l)
  | orF l _ ih => exact ih.imp (.orF l) fun ⟨m, vs, lt, t, b⟩ => ⟨m, vs, lt, .orF l t, b⟩
  | orErr b l => exact .inl (.orErr b l)
  | bind l _ ih => exact ih.imp (.bind l) fun ⟨m, vs, lt, t, b⟩ => ⟨m, vs, lt, .bind l t, b⟩
  | bindErr b l => exact .inl (.bindErr b l)

theorem loop_complete {P f fd} (lookup : P[f]? = some fd) (bare : Bare fd) (n : Nat) :
    ∀ {vs r}, Calls P n vs fd.body r → ∃ k, Loop P f fd k vs r := by
  induction n using Nat.strongRecOn with
  | ind n ih =>
    intro vs r h
    rcases tail_complete lookup bare h with pass | ⟨m, ws, lt, pass, rest⟩
    · exact ⟨0, .leave pass⟩
    · obtain ⟨k, loop⟩ := ih m lt rest
      exact ⟨k + 1, .next pass loop⟩

/-- For every program, function without a contract, arguments and outcome (value or arithmetic
    fault): the restart loop has the outcome exactly when the body has it. -/
theorem selfTail {P f fd vs r} (lookup : P[f]? = some fd) (bare : Bare fd) :
    (∃ n, Loop P f fd n vs r) ↔ Eval P vs fd.body r :=
  ⟨fun ⟨_, h⟩ => loop_sound lookup bare h, fun h =>
    let ⟨n, c⟩ := calls_exist h
    loop_complete lookup bare n c⟩

/-- The same for a call expression: replacing the callee's body by its loop
    changes no call anywhere in the program. -/
theorem selfTailCall {P : Prog} {f : Nat} {fd : Fun} {ρ : Env} {args : List Expr}
    {vs : List Val} {r : Result} (lookup : P[f]? = some fd) (bare : Bare fd)
    (arity : vs.length = fd.params.length) (argv : Args P ρ args (.ok vs)) (n : Nat)
    (loop : Loop P f fd n vs r) : Eval P ρ (.call f args) r :=
  .invoke lookup arity argv (bare.enter (loop_sound lookup bare loop))

/-- The emitted jump pops the arguments into the parameters, last one first. -/
def assign : List Val → Nat → Env → Env
  | v :: stack, i + 1, ρ => assign stack i (ρ.set i v)
  | _, _, ρ => ρ

theorem assign_prefix (stack : List Val) : ∀ (ρ : Env), stack.length ≤ ρ.length →
    assign stack stack.length ρ = stack.reverse ++ ρ.drop stack.length := by
  induction stack with
  | nil => intro ρ _; simp [assign]
  | cons v stack ih =>
    intro ρ fits
    simp only [List.length_cons] at fits
    simp only [List.length_cons, assign]
    rw [ih _ (by simp; omega), List.drop_eq_getElem_cons (by simp; omega)]
    simp [List.drop_set]

/-- After all arguments are on the stack, the jump sets every parameter at
    once. No argument can read a parameter that was already replaced. -/
theorem assign_simultaneous {old vs : List Val} (count : vs.length = old.length) :
    assign vs.reverse vs.length old = vs := by
  have h := assign_prefix vs.reverse old (by simp; omega)
  simpa [count] using h

#print axioms selfTail
#print axioms selfTailCall
#print axioms assign_simultaneous
end KernelStack
