namespace Bridge
open Kernel0 KernelStack CoreBytes

private theorem invokeBody {m : Image} {slots Γ ρ s args} {vs : Env}
    {f : Nat} {fd : FunDef} {locals : List Ty} {ops : List Op} {r : Result}
    (argv : Gives m args s (Packed slots Γ ρ s fd.params) (.ok vs))
    (code : m.funcs[f]? = some ⟨fd.params.map tag, tag fd.ret, (fd.ret :: locals).map tag,
        framedCode fd.params.length ops⟩)
    (ih : ∀ t, Frame ((fd.params ++ fd.ret :: locals).map tag) (paramCtx fd.params) vs t →
      Gives m ops t (Post ((fd.params ++ fd.ret :: locals).map tag) (paramCtx fd.params) vs t fd.ret) r) :
    Gives m (args ++ [.call (7+f)]) s (Post slots Γ ρ s fd.ret) r := by
  refine seqOK argv ?_
  rintro t ⟨good, st, d, frame⟩
  have rest := fromPush (s := {t with stack := s.stack}) frame
    (callFrame _ frame.2.2 code good ih)
  change Gives m _ {t with stack := (vs.map word).reverse ++ s.stack} _ _ at rest
  rw [← st] at rest
  refine maps rest ?_
  rintro v u ⟨g, stk, dep, fr⟩
  exact ⟨g, stk, dep.trans d, fr⟩

-- The induction follows the finite evaluation, including calls back into
-- the same table. No acyclicity or bound on syntactic nesting is required.
theorem simulation {P : Program} {m : Image} {ρ : Env} {e : Expr} {r : Result}
    (linked : Linked P m) (ev : Eval P ρ e r) : Sim P m ρ e r := by
  induction ev using Eval.rec (motive_2 := fun env es out _ => ArgSim P m env es out) with
  | int n hn =>
    intro slots Γ ty ops layout s h
    cases layout
    exact fromPush h (pushI m s n hn)
  | bool b =>
    intro slots Γ ty ops layout s h
    cases layout
    exact fromPush h (pushB m s b)
  | var read =>
    intro slots Γ ty ops layout s h
    cases layout with
    | read atSlot => exact localRead h atSlot read
  | bin op _ _ _ _ l r =>
    intro slots Γ ty ops layout s h
    cases layout with
    | bin _ _ room a b =>
      exact pair (l a s h) (r b) fun _ fr gx gy => arithRun op _ _ gx gy fr room
  | binL _ _ _ l =>
    intro slots Γ ty ops layout s h
    cases layout with
    | bin _ _ _ a _ => exact seqErr (l a s h)
  | binR _ _ _ l r =>
    intro slots Γ ty ops layout s h
    cases layout with
    | bin _ _ _ a b => exact rightErr (l a s h) (r b)
  | cmpI op _ _ l r =>
    intro slots Γ ty ops layout s h
    cases layout with
    | @cmp _ _ _ t _ _ _ _ a b =>
      refine two (l a s h) (r b) ?_
      intro u gx gy
      cases t
      · exact compareI m u op _ _ gx gy
      · contradiction
  | cmpB op hop _ _ l r =>
    intro slots Γ ty ops layout s h
    cases layout with
    | @cmp _ _ _ t _ _ _ _ a b =>
      refine two (l a s h) (r b) ?_
      intro u gx _
      cases t
      · contradiction
      · exact compareB m u op _ _ hop
  | cmpL _ _ _ l =>
    intro slots Γ ty ops layout s h
    cases layout with
    | cmp _ _ a _ => exact seqErr (l a s h)
  | cmpR _ _ _ l r =>
    intro slots Γ ty ops layout s h
    cases layout with
    | cmp _ _ a b => exact rightErr (l a s h) (r b)
  | neg _ _ l =>
    intro slots Γ ty ops layout s h
    cases layout with
    | neg _ room a => exact one (l a s h) fun _ fr gx => negRun _ gx fr room
  | negErr _ l =>
    intro slots Γ ty ops layout s h
    cases layout with
    | neg _ _ a => exact seqErr (l a s h)
  | flip _ l =>
    intro slots Γ ty ops layout s h
    cases layout with
    | flip a => exact one (l a s h) fun u fr _ => fromPush fr (invert m u _)
  | flipErr _ l =>
    intro slots Γ ty ops layout s h
    cases layout with
    | flip a => exact seqErr (l a s h)
  | andT _ _ l rhs =>
    intro slots Γ ty ops layout s h
    cases layout with
    | conj a b => exact one (l a s h) fun _ fr _ => selectArm true fr (rhs b)
  | andF _ _ l =>
    intro slots Γ ty ops layout s h
    cases layout with
    | conj a _ => exact one (l a s h) fun _ fr _ => selectArm false fr (fun t ft => fromPush ft (pushB m t false))
  | andErr _ _ l =>
    intro slots Γ ty ops layout s h
    cases layout with
    | conj a _ => exact seqErr (l a s h)
  | orT _ _ l =>
    intro slots Γ ty ops layout s h
    cases layout with
    | disj a _ => exact one (l a s h) fun _ fr _ => selectArm true fr (fun t ft => fromPush ft (pushB m t true))
  | orF _ _ l rhs =>
    intro slots Γ ty ops layout s h
    cases layout with
    | disj a b => exact one (l a s h) fun _ fr _ => selectArm false fr (rhs b)
  | orErr _ _ l =>
    intro slots Γ ty ops layout s h
    cases layout with
    | disj a _ => exact seqErr (l a s h)
  | yes _ _ _ l rhs =>
    intro slots Γ ty ops layout s h
    cases layout with
    | cond a b _ => exact one (l a s h) fun _ fr _ => selectArm true fr (rhs b)
  | no _ _ _ l rhs =>
    intro slots Γ ty ops layout s h
    cases layout with
    | cond a _ c => exact one (l a s h) fun _ fr _ => selectArm false fr (rhs c)
  | condErr _ _ _ l =>
    intro slots Γ ty ops layout s h
    cases layout with
    | cond a _ _ => exact seqErr (l a s h)
  | bind _ _ l body =>
    intro slots Γ ty ops layout s h
    cases layout with
    | bind _ slot fresh a b => exact one (l a s h) fun _ fr gx => localBind fr gx slot fresh (body b)
  | bindErr _ _ l =>
    intro slots Γ ty ops layout s h
    cases layout with
    | bind _ _ _ a _ => exact seqErr (l a s h)
  | invoke lookup _ _ _ args body =>
    intro slots Γ ty ops layout s h
    cases layout with
    | call found pack =>
      rw [lookup] at found
      cases found
      obtain ⟨_, code, locals, payload, rfl, lowered⟩ := linked _ _ lookup
      exact invokeBody (args pack s h) code (body lowered)
  | argErr _ _ args =>
    intro slots Γ ty ops layout s h
    cases layout with
    | call _ pack => exact seqErr (args pack s h)
  | nil =>
    intro slots Γ ts ops pack s h
    cases pack
    refine .done (t := s) ?_ ⟨.nil, rfl, rfl, h⟩
    refine ⟨1, ?_⟩
    rintro (_|n) hn
    · contradiction
    · rfl
  | cons _ _ head tail =>
    intro slots Γ ts ops pack s h
    cases pack with
    | cons a b =>
      refine seqOK (head a s h) ?_
      rintro u ⟨g, st, d, fr⟩
      cases tail b u fr with
      | limit run hit => exact .limit run hit
      | done run post =>
        obtain ⟨gs, stk, dep, frame⟩ := post
        refine .done run ⟨.cons g gs, ?_, dep.trans d, frame⟩
        simp only [stk, st, List.map_cons, List.reverse_cons, List.append_assoc, List.singleton_append]
  | headErr _ _ head =>
    intro slots Γ ts ops pack s h
    cases pack with
    | cons a _ => exact seqErr (head a s h)
  | tailErr _ _ head tail =>
    intro slots Γ ts ops pack s h
    cases pack with
    | cons a b =>
      refine seqOK (head a s h) ?_
      intro u hu
      cases tail b u hu.2.2.2 with
      | fail run st => exact .fail run st
      | limit run hit => exact .limit run hit

end Bridge
