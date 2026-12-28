namespace Bridge
open Kernel0 KernelStack CoreBytes

private theorem invokeBody {m : Image} {slots Γ ρ s args} {vs : Env}
    {f : Nat} {fd : Fun} {locals : List Ty} {inner : List Op} {r : Result}
    (argv : Gives m args s (Packed slots Γ ρ s fd.params) (.ok vs))
    (code : m.funcs[f]? = some ⟨fd.params.map tag, tag fd.ret, (fd.ret :: locals).map tag,
        enclosed fd.params.length inner⟩)
    (ih : ∀ t, Frame ((fd.params ++ fd.ret :: locals).map tag) (paramCtx fd.params) vs t →
      Gives m inner t (Held fd.params.length fd.ret t) r) :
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

private theorem demandRun (m : Image) (s : State) {clause : Nat} (known : clause = 1 ∨ clause = 2)
    (b : Bool) :
    Runs m (demandCode clause) {s with stack := word (.b b) :: s.stack}
      (if b then .next s else
        .stop (finish {s with history := ⟨6, [clause], none⟩ :: s.history} (.contract clause))) := by
  refine ⟨2, fun n hn => ?_⟩
  obtain ⟨k, rfl⟩ : ∃ k, n = k + 2 := ⟨n-2, by omega⟩
  rcases known with rfl | rfl <;> cases b <;> rfl

private def Same (slots : Slots) (Γ : Context) (ρ : Env) (s : State) (_ : Unit) (t : State) : Prop :=
  t.stack = s.stack ∧ t.depth = s.depth ∧ Frame slots Γ ρ t

private def DemandSim (P : Prog) (m : Image) (clause : Nat) (ρ : Env) (qs : List Expr)
    (r : Except Fault Unit) : Prop :=
  ∀ {slots Γ ops}, Demands P slots Γ clause qs ops → (clause = 1 ∨ clause = 2) →
    ∀ s, Frame slots Γ ρ s → Gives m ops s (Same slots Γ ρ s) r

private def EnterSim (P : Prog) (m : Image) (vs : Env) (fd : Fun) (r : Result) : Prop :=
  ∀ {locals pre body post},
    Contracted P ((fd.params ++ fd.ret :: locals).map tag) fd pre body post →
    ∀ t, Frame ((fd.params ++ fd.ret :: locals).map tag) (paramCtx fd.params) vs t →
      Gives m ((pre ++ body) ++ (.setLocal fd.params.length :: post)) t
        (Held fd.params.length fd.ret t) r

private theorem demanded {m : Image} {slots Γ ρ s l tail} {b : Bool} {clause : Nat}
    {β : Type} {q : β → State → Prop} {r : Except Fault β}
    (now : Gives m l s (Post slots Γ ρ s .bool) (.ok (.b b)))
    (next : ∀ t, Same slots Γ ρ s () t → Gives m (demandCode clause ++ tail)
      {t with stack := word (.b b) :: t.stack} q r) :
    Gives m (l ++ (demandCode clause ++ tail)) s q r := by
  refine seqOK now ?_
  rintro t ⟨_, st, d, fr⟩
  have rest := next {t with stack := s.stack} ⟨rfl, d, fr⟩
  change Gives m _ {t with stack := word (.b b) :: s.stack} _ _ at rest
  rw [← st] at rest
  exact rest

private theorem paramFresh (ts : List Ty) : ts.length ∉ (paramCtx ts).map Prod.fst := by
  intro member
  simp only [paramCtx, List.map_map, List.mem_map] at member
  obtain ⟨⟨t, i⟩, inside, eq⟩ := member
  have := (List.mem_zipIdx inside).2.1
  change i = ts.length at eq
  omega

private theorem bodyPart {P : Prog} {m : Image} {vs : Env} {fd : Fun} {pre body slots t} {r : Result}
    (a : DemandSim P m 1 vs fd.requires (.ok ())) (b : Sim P m vs fd.body r)
    (first : Demands P slots (paramCtx fd.params) 1 fd.requires pre)
    (lay : Layout P slots (paramCtx fd.params) fd.body fd.ret body)
    (h : Frame slots (paramCtx fd.params) vs t) :
    Gives m (pre ++ body) t (Post slots (paramCtx fd.params) vs t fd.ret) r := by
  refine seqOK (a first (.inl rfl) t h) ?_
  rintro u ⟨st, d, fr⟩
  refine maps (b lay u fr) ?_
  rintro v w ⟨g, stk, dep, fw⟩
  exact ⟨g, by rw [stk, st], dep.trans d, fw⟩

-- After the body its value is in the slot that `ensures` reads.
private theorem stored {P : Prog} {m : Image} {vs : Env} {fd : Fun} {v : Val} {locals pre body post t}
    {β : Type} {q : β → State → Prop} {r : Except Fault β} {out : Except Fault Unit}
    (a : DemandSim P m 1 vs fd.requires (.ok ())) (b : Sim P m vs fd.body (.ok v))
    (c : DemandSim P m 2 (v :: vs) fd.ensures out)
    (parts : Contracted P ((fd.params ++ fd.ret :: locals).map tag) fd pre body post)
    (h : Frame ((fd.params ++ fd.ret :: locals).map tag) (paramCtx fd.params) vs t)
    (convert : ∀ z, Good fd.ret v → z.stack = t.stack → z.depth = t.depth →
      Gives m post z (Same ((fd.params ++ fd.ret :: locals).map tag) (resultCtx fd) (v :: vs) z)
        out → Gives m post z q r) :
    Gives m ((pre ++ body) ++ (.setLocal fd.params.length :: post)) t q r := by
  refine seqOK (bodyPart a b parts.requires parts.body h) ?_
  rintro w ⟨g, st, d, fr⟩
  obtain ⟨z, write, live, zs, zd⟩ := store (m := m) (s := {w with stack := t.stack})
    (i := fd.params.length) fr g (by simp) (paramFresh _)
  change Runs m _ {w with stack := word v :: t.stack} _ at write
  rw [← st] at write
  exact .after (a := [.setLocal fd.params.length]) write
    (convert z g zs (zd.trans d) (c parts.ensures (.inr rfl) z live))

-- The induction follows the finite evaluation, including calls back into
-- the same table. No acyclicity or bound on syntactic nesting is required.
theorem simulation {P : Prog} {m : Image} {ρ : Env} {e : Expr} {r : Result}
    (linked : Linked P m) (ev : Eval P ρ e r) : Sim P m ρ e r := by
  induction ev using Eval.rec (motive_2 := fun env es out _ => ArgSim P m env es out)
      (motive_3 := fun k env qs out _ => DemandSim P m k env qs out)
      (motive_4 := fun vs fd out _ => EnterSim P m vs fd out) with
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
      obtain ⟨_, code, locals, pre, payload, post, rfl, lowered⟩ := linked _ _ lookup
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
  | done =>
    intro slots Γ ops demands _ s h
    cases demands
    exact .done ⟨1, by rintro (_|n) hn; · omega
                       · rfl⟩ ⟨rfl, rfl, h⟩
  | holds _ _ now rest =>
    intro slots Γ ops demands known s h
    cases demands with
    | cons x xs =>
      refine demanded (now x s h) ?_
      rintro t ⟨st, d, fr⟩
      refine .after (demandRun m t known true) (maps (rest xs known t fr) ?_)
      rintro _ u ⟨su, du, fu⟩
      exact ⟨su.trans st, du.trans d, fu⟩
  | broken _ _ now =>
    intro slots Γ ops demands known s h
    cases demands with
    | cons x xs =>
      refine demanded (now x s h) ?_
      rintro t _
      exact .fail ((demandRun m t known false).sticky _) rfl
  | stop _ _ now =>
    intro slots Γ ops demands _ s h
    cases demands with
    | cons x _ => exact seqErr (now x s h)
  | value _ _ _ pre body post =>
    intro locals _ _ _ parts t h
    refine stored pre body post parts h fun z g st d checked => checked.value ?_
    rintro u ⟨su, du, fu⟩
    obtain ⟨_, live, _⟩ := fu
    cases live with
    | cons head _ => exact ⟨g, su.trans st, du.trans d, head.2⟩
  | @refused _ fd _ _ pre =>
    intro locals _ _ _ parts t h
    exact seqErr (seqErr (q := Post [] [] [] t fd.ret) (pre parts.requires (.inl rfl) t h))
  | failed _ _ pre body =>
    intro locals _ _ _ parts t h
    exact seqErr (bodyPart pre body parts.requires parts.body h)
  | broke _ _ _ pre body post =>
    intro locals _ _ _ parts t h
    exact stored pre body post parts h fun _ _ _ _ checked => checked.error

end Bridge
