/- Construct a finite source derivation using the source call rank.
   Function bodies depend on smaller ranks only, including calls buried in
   operands, argument lists, and the arms of conditionals. -/
namespace Bridge
open Kernel0 KernelStack CoreBytes

namespace Termination

-- A returned value must be usable by the inductive step for the parent.
-- In particular, successful checked arithmetic must still fit in i64.
inductive Ends (P : Program) (ρ : Env) (e : Expr) : Ty → Prop where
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
    (ev : Eval P ρ e (res.map Val.i)) : Ends P ρ e .int := by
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

def Functions (P : Program) (targets : List Nat) : Prop :=
  ∀ i, i ∈ targets → ∀ fd, P[i]? = some fd →
    ∀ vs, Aligned Good fd.params vs → Ends P vs fd.body fd.ret

private theorem separate {P xs ys} (calls : Functions P (xs ++ ys)) :
    Functions P xs ∧ Functions P ys :=
  ⟨fun i hi => calls i (List.mem_append_left _ hi),
   fun i hi => calls i (List.mem_append_right _ hi)⟩

private def Complete (P : Program) (Γ : List Ty) (e : Expr) (t : Ty) : Prop :=
  Sized e → Functions P (callTargets e) → ∀ ρ, Aligned Good Γ ρ → Ends P ρ e t

private def CompleteArgs (P : Program) (Γ : List Ty) (es : List Expr) (ts : List Ty) : Prop :=
  SizedArgs es → Functions P (argsCallTargets es) → ∀ ρ, Aligned Good Γ ρ →
    (∃ vs, Args P ρ es (.ok vs) ∧ Aligned Good ts vs) ∨ (∃ c, Args P ρ es (.error c))

private theorem run {P Γ e t} (h : HasType P Γ e t) : Complete P Γ e t := by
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
    · exact liftEval (calls _ List.mem_cons_self _ lookup vs typed)
        (.invoke lookup (count typed) ev ·)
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

theorem finite_function {P rank} (ok : Admitted P) (ranked : CallGraphRanked P rank)
    (i : Nat) (fd : FunDef) (found : P[i]? = some fd) (vs : Env)
    (env : Aligned Good fd.params vs) : Ends P vs fd.body fd.ret := by
  suffices all : ∀ n j f, P[j]? = some f → rank j < n →
      ∀ args, Aligned Good f.params args → Ends P args f.body f.ret from
    all _ _ _ found (Nat.lt_succ_self _) vs env
  intro n
  induction n with
  | zero => intro j f _ h; omega
  | succ n ih =>
    intro j f lookup lt args typed
    refine run (ok.1 _ _ lookup) (ok.2 _ _ lookup) ?_ args typed
    intro k edge callee atIndex
    have smaller := ranked j k ⟨f, lookup, edge⟩
    exact ih k callee atIndex (by omega)
end Termination

theorem finite_entry {P main rank} (ok : Admitted P) (entry : Entry P main)
    (ranked : CallGraphRanked P rank) : ∃ r, Eval P [] (.call main []) r := by
  obtain ⟨fd, found, params, ret⟩ := entry
  have empty : Aligned Good fd.params [] := by rw [params]; exact .nil
  have arity : ([] : Env).length = fd.params.length := by simp [params]
  have got := Termination.finite_function ok ranked main fd found [] empty
  rw [ret] at got
  cases got with
  | num _ _ ev => exact ⟨_, .invoke found arity .nil ev⟩
  | fault ev => exact ⟨_, .invoke found arity .nil ev⟩
end Bridge
