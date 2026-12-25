/- Construct a finite source derivation using the source call rank.
   Function bodies depend on smaller ranks only, including calls buried in
   operands, argument lists, and the arms of conditionals. -/
namespace Bridge
open Kernel0 KernelStack CoreBytes

namespace Termination

-- A returned value must be usable by the inductive step for the parent.
-- In particular, successful checked arithmetic must still fit in i64.
inductive Ends (P : Prog) (ρ : Env) (e : Expr) : Ty → Prop where
  | num (x : Int) (safe : fits x) (ev : Eval P ρ e (.ok (.i x))) : Ends P ρ e .int
  | flag (b : Bool) (ev : Eval P ρ e (.ok (.b b))) : Ends P ρ e .bool
  | fault {t c} (ev : Eval P ρ e (.error c)) : Ends P ρ e t

private theorem liftEval {P ρ ρ' a b t} (h : Ends P ρ a t)
    (step : ∀ {r}, Eval P ρ a r → Eval P ρ' b r) : Ends P ρ' b t := by
  cases h with
  | num x hx ev => exact .num x hx (step ev)
  | flag x ev => exact .flag x (step ev)
  | fault ev => exact .fault (step ev)

private theorem checked {P ρ e} (res : Except Nat Int)
    (range : ∀ {x}, res = .ok x → fits x)
    (ev : Eval P ρ e (ofHost res)) : Ends P ρ e .int := by
  cases res with
  | ok x => exact .num x (range rfl) ev
  | error _ => exact .fault ev

private theorem read {Γ : List Ty} {ρ : Env} {i : Nat} {t}
    (env : Aligned Good Γ ρ) (idx : Γ[i]? = some t) :
    ∃ v, ρ[i]? = some v ∧ Good t v := by
  induction env generalizing i with
  | nil => simp at idx
  | cons h _ ih =>
    cases i with
    | zero =>
      cases Option.some.inj idx
      exact ⟨_, rfl, h⟩
    | succ i => exact ih idx

private theorem count {Γ ρ} (env : Aligned Good Γ ρ) : ρ.length = Γ.length := by
  induction env with
  | nil => rfl
  | cons _ _ ih => simp [ih]

-- What a call does with typed arguments, including its contract.
def Settles (P : Prog) (vs : Env) (fd : Fun) : Prop :=
  (∃ v, Good fd.ret v ∧ Enter P vs fd (.ok v)) ∨ ∃ c, Enter P vs fd (.error c)

def Functions (P : Prog) (targets : List Nat) : Prop :=
  ∀ i, i ∈ targets → ∀ fd, P[i]? = some fd →
    ∀ vs, Aligned Good fd.params vs → Settles P vs fd

private theorem separate {P xs ys} (calls : Functions P (xs ++ ys)) :
    Functions P xs ∧ Functions P ys :=
  ⟨fun i hi => calls i (List.mem_append_left _ hi),
   fun i hi => calls i (List.mem_append_right _ hi)⟩

private def Complete (P : Prog) (Γ : List Ty) (e : Expr) (t : Ty) : Prop :=
  Sized e → Functions P (callTargets e) → ∀ ρ, Aligned Good Γ ρ → Ends P ρ e t

private def CompleteArgs (P : Prog) (Γ : List Ty) (es : List Expr) (ts : List Ty) : Prop :=
  SizedArgs es → Functions P (argsCallTargets es) → ∀ ρ, Aligned Good Γ ρ →
    (∃ vs, Args P ρ es (.ok vs) ∧ Aligned Good ts vs) ∨ (∃ c, Args P ρ es (.error c))

private theorem run {P Γ e t} (h : HasType (kernel P) Γ e t) : Complete P Γ e t := by
  induction h using HasType.rec
      (motive_2 := fun ctx args types _ => CompleteArgs P ctx args types) with
  | intLit =>
    intro safe _ ρ _
    exact .num _ safe (.int _ safe)
  | boolLit =>
    intro _ _ ρ _
    exact .flag _ (.bool _)
  | @var _ _ ty idx =>
    intro _ _ ρ env
    obtain ⟨v, atIndex, typed⟩ := read env idx
    cases v with
    | i n =>
      cases ty
      · exact .num _ typed (.var atIndex)
      · contradiction
    | b b =>
      cases ty
      · contradiction
      · exact .flag _ (.var atIndex)
  | @arith _ op _ _ _ _ l r =>
    intro safe calls ρ env
    obtain ⟨a,b⟩ := separate calls
    cases l safe.1 a ρ env with
    | fault ev => exact .fault (.binL op _ ev)
    | num x hx left =>
      cases r safe.2 b ρ env with
      | fault ev => exact .fault (.binR op left ev)
      | num y hy right =>
        exact checked (CheckedArith.binary op x y) (CheckedArith.binary_range op x y hx hy)
          (.bin op left right hx hy)
  | cmpInt _ _ l r =>
    intro safe calls ρ env
    obtain ⟨a,b⟩ := separate calls
    cases l safe.1 a ρ env with
    | fault ev => exact .fault (.cmpL _ _ ev)
    | num _ _ left =>
      cases r safe.2 b ρ env with
      | fault ev => exact .fault (.cmpR _ left ev)
      | num _ _ right => exact .flag _ (.cmpI _ left right)
  | cmpBool eq _ _ l r =>
    intro safe calls ρ env
    obtain ⟨a,b⟩ := separate calls
    cases l safe.1 a ρ env with
    | fault ev => exact .fault (.cmpL _ _ ev)
    | flag _ left =>
      cases r safe.2 b ρ env with
      | fault ev => exact .fault (.cmpR _ left ev)
      | flag _ right => exact .flag _ (.cmpB _ eq left right)
  | neg _ ih =>
    intro safe calls ρ env
    cases ih safe calls ρ env with
    | fault ev => exact .fault (.negErr ev)
    | num x hx ev =>
      exact checked (CheckedArith.unary x) (CheckedArith.unary_range x hx) (.neg ev hx)
  | not _ ih =>
    intro safe calls ρ env
    cases ih safe calls ρ env with
    | fault ev => exact .fault (.flipErr ev)
    | flag _ ev => exact .flag _ (.flip ev)
  | and _ _ l r =>
    intro safe calls ρ env
    obtain ⟨a,b⟩ := separate calls
    cases l safe.1 a ρ env with
    | fault ev => exact .fault (.andErr _ ev)
    | flag x left =>
      cases x with
      | false => exact .flag false (.andF _ left)
      | true => exact liftEval (r safe.2 b ρ env) (.andT left ·)
  | or _ _ l r =>
    intro safe calls ρ env
    obtain ⟨a,b⟩ := separate calls
    cases l safe.1 a ρ env with
    | fault ev => exact .fault (.orErr _ ev)
    | flag x left =>
      cases x with
      | false => exact liftEval (r safe.2 b ρ env) (.orF left ·)
      | true => exact .flag true (.orT _ left)
  | ite _ _ _ cond yes no =>
    intro safe calls ρ env
    obtain ⟨both,c⟩ := separate calls
    obtain ⟨a,b⟩ := separate both
    cases cond safe.1 a ρ env with
    | fault ev => exact .fault (.condErr _ _ ev)
    | flag x test =>
      cases x with
      | true => exact liftEval (yes safe.2.1 b ρ env) (.yes _ test ·)
      | false => exact liftEval (no safe.2.2 c ρ env) (.no _ test ·)
  | letIn _ _ init rest =>
    intro safe calls ρ env
    obtain ⟨a,b⟩ := separate calls
    cases init safe.1 a ρ env with
    | fault ev => exact .fault (.bindErr _ ev)
    | num x hx ev =>
      exact liftEval (rest safe.2 b (.i x :: ρ) (.cons hx env)) (.bind ev ·)
    | flag x ev =>
      exact liftEval (rest safe.2 b (.b x :: ρ) (.cons trivial env)) (.bind ev ·)
  | call lookup _ argv =>
    intro safe calls ρ env
    rw [callTargets] at calls
    have children := argv safe (fun i hi => calls i (List.mem_cons_of_mem _ hi)) ρ env
    rcases children with ⟨vs, ev, typed⟩ | ⟨_, ev⟩
    · obtain ⟨callee, found, rfl⟩ := kernelFrom lookup
      rcases calls _ List.mem_cons_self _ found vs typed with ⟨v, good, enter⟩ | ⟨c, enter⟩
      · have done := Eval.invoke found (count typed) ev enter
        change Ends P ρ _ callee.ret
        generalize callee.ret = ty at good
        cases ty <;> cases v <;> first | contradiction | exact .num _ good done | exact .flag _ done
      · exact .fault (.invoke found (count typed) ev enter)
    · exact .fault (.argErr _ ev)
  | nil =>
    intro _ _ ρ _
    exact .inl ⟨[], .nil, .nil⟩
  | cons _ _ head tail =>
    intro safe calls ρ env
    obtain ⟨a,b⟩ := separate calls
    cases head safe.1 a ρ env with
    | fault ev => exact .inr ⟨_, .headErr _ ev⟩
    | num x hx ev =>
      rcases tail safe.2 b ρ env with ⟨_, args, typed⟩ | ⟨_, args⟩
      · exact .inl ⟨_, .cons ev args, .cons hx typed⟩
      · exact .inr ⟨_, .tailErr ev args⟩
    | flag x ev =>
      rcases tail safe.2 b ρ env with ⟨_, args, typed⟩ | ⟨_, args⟩
      · exact .inl ⟨_, .cons ev args, .cons trivial typed⟩
      · exact .inr ⟨_, .tailErr ev args⟩

private theorem clauses {P Γ clause qs} (typed : ∀ q ∈ qs, Typed P Γ q .bool)
    (calls : Functions P (argsCallTargets qs)) {ρ : Env} (env : Aligned Good Γ ρ) :
    ∃ r, Checks P clause ρ qs r := by
  induction qs with
  | nil => exact ⟨_, .done⟩
  | cons q qs ih =>
    rw [argsCallTargets] at calls
    obtain ⟨a, b⟩ := separate calls
    have first := typed q List.mem_cons_self
    cases run first.1 first.2 a ρ env with
    | fault ev => exact ⟨_, .stop _ ev⟩
    | flag x ev =>
      cases x with
      | false => exact ⟨_, .broken _ ev⟩
      | true =>
        obtain ⟨r, rest⟩ := ih (fun q mem => typed q (List.mem_cons_of_mem _ mem)) b
        exact ⟨r, .holds ev rest⟩

private theorem settles {P : Prog} {fd : Fun} (ok : Accepted P fd)
    (calls : Functions P (callTargets fd.kernel.body)) (vs : Env)
    (env : Aligned Good fd.params vs) : Settles P vs fd := by
  rw [kernelTargets] at calls
  obtain ⟨first, rest⟩ := separate calls
  obtain ⟨middle, last⟩ := separate rest
  obtain ⟨before, pre⟩ := clauses (clause := 1) ok.requires first env
  cases before with
  | error c => exact .inr ⟨c, .refused pre⟩
  | ok =>
    have after : ∀ v, Good fd.ret v → Eval P vs fd.body (.ok v) → Settles P vs fd := by
      intro v good body
      obtain ⟨final, post⟩ := clauses (clause := 2) ok.ensures last (.cons good env)
      cases final with
      | error c => exact .inr ⟨c, .broke pre body post⟩
      | ok => exact .inl ⟨v, good, .value pre body post⟩
    have ends := run ok.body.1 ok.body.2 middle vs env
    generalize same : fd.ret = ty at ends after
    cases ends with
    | fault ev => exact .inr ⟨_, .failed pre ev⟩
    | num x hx ev => exact after (.i _) hx ev
    | flag b ev => exact after (.b _) trivial ev

theorem finite_function {P rank} (ok : Admitted P) (ranked : CallGraphRanked (kernel P) rank)
    (i : Nat) (fd : Fun) (found : P[i]? = some fd) (vs : Env)
    (env : Aligned Good fd.params vs) : Settles P vs fd := by
  suffices all : ∀ n j f, P[j]? = some f → rank j < n →
      ∀ args, Aligned Good f.params args → Settles P args f from
    all _ _ _ found (Nat.lt_succ_self _) vs env
  intro n
  induction n with
  | zero => intro j f _ h; omega
  | succ n ih =>
    intro j f lookup lt args typed
    refine settles (ok _ _ lookup) ?_ args typed
    intro k edge callee atIndex
    have smaller := ranked j k ⟨_, kernelAt lookup, edge⟩
    exact ih k callee atIndex (by omega)
end Termination

theorem finite_entry {P main rank} (ok : Admitted P) (entry : Entry P main)
    (ranked : CallGraphRanked (kernel P) rank) : ∃ r, Eval P [] (.call main []) r := by
  obtain ⟨fd, found, params, ret⟩ := entry
  have empty : Aligned Good fd.params [] := by rw [params]; exact .nil
  have arity : ([] : Env).length = fd.params.length := by simp [params]
  rcases Termination.finite_function ok ranked main fd found [] empty with ⟨_, _, ev⟩ | ⟨_, ev⟩
  · exact ⟨_, .invoke found arity .nil ev⟩
  · exact ⟨_, .invoke found arity .nil ev⟩
end Bridge
