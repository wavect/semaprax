/- Finite derivations construct reduction paths in the existing source
   semantics. The source relation records a fault without an ABI number. -/
namespace KernelStack
open Kernel0

def close (ρ : Env) := substEnvAt 0 (ρ.map lit)

def Reaches (P : Program) (e : Expr) : Result → Prop
  | .ok v => ∃ n, Steps P e (lit v) n
  | .error _ => ∃ out n, Steps P e out n ∧ FaultRedex out

private theorem isLit (v : Val) : IsValue (lit v) := by
  cases v with
  | i n => exact .intLit n
  | b b => exact .boolLit b

private theorem values (ρ : Env) : ∀ e ∈ ρ.map lit, IsValue e := by
  intro e m
  obtain ⟨v, _, rfl⟩ := List.mem_map.mp m
  exact isLit v

private theorem before {P e t r} (h : Step P e t) (endp : Reaches P t r) :
    Reaches P e r := by
  cases r with
  | ok v =>
    obtain ⟨_, q⟩ := endp
    exact ⟨_, .cons h q⟩
  | error c =>
    obtain ⟨_, _, q, f⟩ := endp
    exact ⟨_, _, .cons h q, f⟩

private theorem prefixSteps {P e t n r} (s : Steps P e t n) (k : Reaches P t r) :
    Reaches P e r := by
  induction s with
  | refl => exact k
  | cons h _ ih => exact before h (ih k)

private theorem through {P e t n} (ctx : Expr → Expr)
    (lift : ∀ {a b}, Step P a b → Step P (ctx a) (ctx b)) (s : Steps P e t n) :
    Steps P (ctx e) (ctx t) n := by
  induction s with
  | refl => exact .refl _
  | cons h _ ih => exact .cons (lift h) ih

private theorem runOk {P e v r} (h : Reaches P e (.ok v)) (ctx : Expr → Expr)
    (lift : ∀ {a b}, Step P a b → Step P (ctx a) (ctx b))
    (k : Reaches P (ctx (lit v)) r) : Reaches P (ctx e) r := by
  obtain ⟨_, s⟩ := h
  exact prefixSteps (through ctx lift s) k

private theorem runErr {P e c} (h : Reaches P e (.error c)) (ctx : Expr → Expr)
    (lift : ∀ {a b}, Step P a b → Step P (ctx a) (ctx b))
    (fault : ∀ {a}, FaultRedex a → FaultRedex (ctx a)) : Reaches P (ctx e) (.error c) := by
  obtain ⟨_, _, s, f⟩ := h
  exact ⟨_, _, through ctx lift s, fault f⟩

private theorem binaryResult (P : Program) (op : ArithOp) (x y : Int)
    (hx : fits x) (hy : fits y) :
    Reaches P (.arith op (.intLit x) (.intLit y)) (arith op x y) := by
  have same := (CheckedArith.binary_agrees op x y hx hy).symm
  unfold arith
  cases h : CheckedArith.binary op x y with
  | ok n =>
    rw [h] at same
    exact ⟨1, .cons (.arithVal same) (.refl _)⟩
  | error c =>
    rw [h] at same
    exact ⟨_, 0, .refl _, .arithBase same⟩

private theorem unaryResult (P : Program) (x : Int) (hx : fits x) :
    Reaches P (.neg (.intLit x)) (negate x) := by
  have same := (CheckedArith.unary_agrees x hx).symm
  unfold negate
  cases h : CheckedArith.unary x with
  | ok n =>
    rw [h] at same
    exact ⟨1, .cons (.negVal same) (.refl _)⟩
  | error c =>
    rw [h] at same
    exact ⟨_, 0, .refl _, .negBase same⟩

-- A continuation describes the call once its arguments have become
-- values. On an argument fault even an undefined callee is never entered.
def ArgsReach (P : Program) (ρ : Env) (es : List Expr) (out : Results) : Prop :=
  ∀ (f : Nat) (vs : List Expr), (∀ v ∈ vs, IsValue v) → ∀ r : Result,
    (match out with
     | .ok xs => Reaches P (.call f (vs ++ xs.map lit)) r
     | .error c => r = .error c) →
    Reaches P (.call f (vs ++ es.map (close ρ))) r

private theorem snocValues {vs : List Expr} (hv : ∀ v ∈ vs, IsValue v) (v : Val) :
    ∀ x ∈ vs ++ [lit v], IsValue x := by
  intro x mem
  rcases List.mem_append.mp mem with old | new
  · exact hv x old
  · rw [List.mem_singleton.mp new]
    exact isLit v

theorem source_steps {P : Program} {ρ : Env} {e : Expr} {r : Result}
    (ev : Eval P ρ e r) : Reaches P (close ρ e) r := by
  induction ev using Eval.rec (motive_2 := fun ρ es out _ => ArgsReach P ρ es out) with
  | int n =>
    rw [close, substEnvAt]
    exact ⟨0, .refl _⟩
  | bool b =>
    rw [close, substEnvAt]
    exact ⟨0, .refl _⟩
  | @var ρ j v read =>
    obtain ⟨hj, eq⟩ := List.getElem?_eq_some_iff.mp read
    subst v
    simp [close, substEnvAt, hj]
    exact ⟨0, .refl _⟩
  | @bin ρ a b x y op _ _ hx hy l r =>
    rw [close, substEnvAt]
    exact runOk l (fun z => .arith op z (close ρ b)) Step.arithStep1
      (runOk r (.arith op (.intLit x)) (.arithStep2 (.intLit x)) (binaryResult P op x y hx hy))
  | @binL ρ a c op b _ l =>
    rw [close, substEnvAt]
    exact runErr l (fun z => .arith op z (close ρ b)) Step.arithStep1 FaultRedex.arithStep1
  | @binR ρ a b v c op _ _ l r =>
    rw [close, substEnvAt]
    exact runOk l (fun z => .arith op z (close ρ b)) Step.arithStep1
      (runErr r (.arith op (lit v)) (.arithStep2 (isLit v)) (.arithStep2 (isLit v)))
  | @cmpI ρ a b x y op _ _ l r =>
    rw [close, substEnvAt]
    exact runOk (r := .ok (.b (evalCmp op x y))) l (fun z => .cmp op z (close ρ b)) Step.cmpStep1
      (runOk (r := .ok (.b (evalCmp op x y))) r (.cmp op (.intLit x)) (.cmpStep2 (.intLit x)) ⟨1, .cons .cmpVal (.refl _)⟩)
  | @cmpB ρ a b x y op hop _ _ l r =>
    rw [close, substEnvAt]
    exact runOk l (fun z => .cmp op z (close ρ b)) Step.cmpStep1
      (runOk (r := .ok (.b (evalBoolCmp op x y))) r (.cmp op (.boolLit x)) (.cmpStep2 (.boolLit x)) ⟨1, .cons (.cmpBoolVal hop) (.refl _)⟩)
  | @cmpL ρ a c op b _ l =>
    rw [close, substEnvAt]
    exact runErr l (fun z => .cmp op z (close ρ b)) Step.cmpStep1 FaultRedex.cmpStep1
  | @cmpR ρ a b v c op _ _ l r =>
    rw [close, substEnvAt]
    exact runOk l (fun z => .cmp op z (close ρ b)) Step.cmpStep1
      (runErr r (.cmp op (lit v)) (.cmpStep2 (isLit v)) (.cmpStep2 (isLit v)))
  | neg _ hx h =>
    rw [close, substEnvAt]
    exact runOk h Expr.neg Step.negStep (unaryResult P _ hx)
  | negErr _ h =>
    rw [close, substEnvAt]
    exact runErr h Expr.neg Step.negStep FaultRedex.negStep
  | flip _ h =>
    rw [close, substEnvAt]
    exact runOk h Expr.not Step.notStep ⟨1, .cons .notVal (.refl _)⟩
  | flipErr _ h =>
    rw [close, substEnvAt]
    exact runErr h Expr.not Step.notStep FaultRedex.notStep
  | @andT ρ a b r _ _ l t =>
    rw [close, substEnvAt]
    exact runOk l (fun z => .and z (close ρ b)) Step.andStep (before .andTrue t)
  | @andF ρ a b _ l =>
    rw [close, substEnvAt]
    exact runOk l (fun z => .and z (close ρ b)) Step.andStep ⟨1, .cons .andFalse (.refl _)⟩
  | @andErr ρ a c b _ l =>
    rw [close, substEnvAt]
    exact runErr l (fun z => .and z (close ρ b)) Step.andStep FaultRedex.andStep
  | @orT ρ a b _ l =>
    rw [close, substEnvAt]
    exact runOk l (fun z => .or z (close ρ b)) Step.orStep ⟨1, .cons .orTrue (.refl _)⟩
  | @orF ρ a b r _ _ l t =>
    rw [close, substEnvAt]
    exact runOk l (fun z => .or z (close ρ b)) Step.orStep (before .orFalse t)
  | @orErr ρ a c b _ l =>
    rw [close, substEnvAt]
    exact runErr l (fun z => .or z (close ρ b)) Step.orStep FaultRedex.orStep
  | @yes ρ a b r d _ _ l t =>
    rw [close, substEnvAt]
    exact runOk l (fun z => .ite z (close ρ b) (close ρ d)) Step.iteStep (before .iteTrue t)
  | @no ρ a d r b _ _ l t =>
    rw [close, substEnvAt]
    exact runOk l (fun z => .ite z (close ρ b) (close ρ d)) Step.iteStep (before .iteFalse t)
  | @condErr ρ a c b d _ l =>
    rw [close, substEnvAt]
    exact runErr l (fun z => .ite z (close ρ b) (close ρ d)) Step.iteStep FaultRedex.iteStep
  | @bind ρ a b v r _ _ l t =>
    rw [close, substEnvAt]
    have beta := subst_cons 0 (lit v) (ρ.map lit) (values ρ) b
    change Reaches P (substEnvAt 0 (lit v :: ρ.map lit) b) r at t
    rw [← beta] at t
    exact runOk l (fun z => .letIn z (substEnvAt 1 (ρ.map lit) b)) Step.letStep
      (before (.letBeta (isLit v)) t)
  | @bindErr ρ a c b _ l =>
    rw [close, substEnvAt]
    exact runErr l (fun z => .letIn z (substEnvAt 1 (ρ.map lit) b)) Step.letStep FaultRedex.letStep
  | @invoke ρ f args fd vs r lookup _ _ _ argv body =>
    rw [close, substEnvAt]
    exact argv f [] (by simp) r (before (.callBeta (values vs) lookup) body)
  | @argErr ρ args c f _ argv =>
    rw [close, substEnvAt]
    exact argv f [] (by simp) _ rfl
  | nil => intro f vs hv r k; exact k
  | @cons ρ a es v xs _ _ h t =>
    intro f vs hv r k
    obtain ⟨n, s⟩ := h
    apply prefixSteps (call_lift (f := f) (es := es.map (close ρ)) hv s)
    have next := t f (vs ++ [lit v]) (snocValues hv v) r
    simp only [List.append_assoc, List.singleton_append] at next
    exact next k
  | @headErr ρ a c es _ h =>
    intro f vs hv r k
    change r = .error c at k
    subst r
    obtain ⟨_, _, s, fault⟩ := h
    exact ⟨_, _, call_lift (f := f) (es := es.map (close ρ)) hv s, call_fault hv fault⟩
  | @tailErr ρ a es v c _ _ h t =>
    intro f vs hv r k
    obtain ⟨n, s⟩ := h
    apply prefixSteps (call_lift (f := f) (es := es.map (close ρ)) hv s)
    have next := t f (vs ++ [lit v]) (snocValues hv v) r k
    simpa only [List.append_assoc, List.singleton_append] using next

#print axioms source_steps
end KernelStack
