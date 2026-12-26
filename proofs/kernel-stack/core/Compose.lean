namespace Bridge
open Kernel0 KernelStack CoreBytes

variable {m : Image} {slots : Slots} {Γ : Context} {ρ : Env} {s : State}
  {a b c : List Op} {ty ret : Ty} {x y : Val} {r : Result}

theorem maps {p q : α → State → Prop} {out : Except Fault α}
    (h : Gives m a s p out) (convert : ∀ v t, p v t → q v t) : Gives m a s q out := by
  cases h with
  | done run post => exact .done run (convert _ _ post)
  | fail run st => exact .fail run st
  | limit run hit => exact .limit run hit

theorem Gives.value {α β : Type} {p : α → State → Prop} {q : β → State → Prop} {v w}
    (h : Gives m a s p (.ok v)) (convert : ∀ t, p v t → q w t) : Gives m a s q (.ok w) := by
  cases h with
  | done run post => exact .done run (convert _ post)
  | limit run hit => exact .limit run hit

theorem Gives.error {α β : Type} {p : α → State → Prop} {q : β → State → Prop} {code : Fault}
    (h : Gives m a s p (.error code)) : Gives m a s q (.error code) := by
  cases h with
  | fail run st => exact .fail run st
  | limit run hit => exact .limit run hit

theorem seqOK {p : α → State → Prop} {q : β → State → Prop} {v} {out : Except Fault β}
    (h : Gives m a s p (.ok v)) (next : ∀ t, p v t → Gives m b t q out) :
    Gives m (a ++ b) s q out := by
  cases h with
  | done run post =>
    cases next _ post with
    | done run' post' => exact .done (run.chain run') post'
    | fail run' st => exact .fail (run.chain run') st
    | limit run' hit => exact .limit (run.chain run') hit
  | limit run hit => exact .limit (run.sticky b) hit

theorem seqErr {p : α → State → Prop} {q : β → State → Prop} {code : Fault}
    (h : Gives m a s p (.error code)) : Gives m (a ++ b) s q (.error code) := by
  cases h with
  | fail run st => exact .fail (run.sticky b) st
  | limit run hit => exact .limit (run.sticky b) hit

theorem fromPush {t : State} (frame : Frame slots Γ ρ s)
    (h : Gives m a t (Pushed s ty) r) : Gives m a t (Post slots Γ ρ s ty) r := by
  refine maps h ?_
  rintro v u ⟨good, st, d, loc⟩
  refine ⟨good, st, d, ?_⟩
  unfold Frame
  rw [loc, d]
  exact frame

-- Reconstruct the unconsumed stack after each subexpression. The frame
-- at that point can have new scratch values and additional import events.
theorem one (arg : Gives m a s (Post slots Γ ρ s ty) (.ok x))
    (next : ∀ u, Frame slots Γ ρ u → Good ty x →
      Gives m b {u with stack := word x :: u.stack} (Post slots Γ ρ u ret) r) :
    Gives m (a ++ b) s (Post slots Γ ρ s ret) r := by
  refine seqOK arg ?_
  rintro t ⟨good, st, d, frame⟩
  have rest := next {t with stack := s.stack} frame good
  change Gives m b {t with stack := word x :: s.stack} _ _ at rest
  rw [← st] at rest
  refine maps rest ?_
  rintro v z ⟨g, stk, dep, fr⟩
  exact ⟨g, stk, dep.trans d, fr⟩

theorem pair (left : Gives m a s (Post slots Γ ρ s ty) (.ok x))
    (right : ∀ t, Frame slots Γ ρ t → Gives m b t (Post slots Γ ρ t ty) (.ok y))
    (next : ∀ u, Frame slots Γ ρ u → Good ty x → Good ty y →
      Gives m c {u with stack := word y :: word x :: u.stack} (Post slots Γ ρ u ret) r) :
    Gives m (a ++ (b ++ c)) s (Post slots Γ ρ s ret) r := by
  refine one left ?_
  intro t frame gx
  refine seqOK (right {t with stack := word x :: t.stack} frame) ?_
  rintro z ⟨gy, st, d, fr⟩
  have rest := next {z with stack := t.stack} fr gx gy
  change z.stack = word y :: word x :: t.stack at st
  change Gives m c {z with stack := word y :: word x :: t.stack} _ _ at rest
  rw [← st] at rest
  refine maps rest ?_
  rintro v u ⟨g, stk, dep, f⟩
  exact ⟨g, stk, dep.trans d, f⟩

theorem two (left : Gives m a s (Post slots Γ ρ s ty) (.ok x))
    (right : ∀ t, Frame slots Γ ρ t → Gives m b t (Post slots Γ ρ t ty) (.ok y))
    (next : ∀ u, Good ty x → Good ty y →
      Gives m c {u with stack := word y :: word x :: u.stack} (Pushed u ret) r) :
    Gives m (a ++ (b ++ c)) s (Post slots Γ ρ s ret) r :=
  pair left right fun u frame gx gy => fromPush frame (next u gx gy)

theorem rightErr {code : Fault} {ty' : Ty} {q : β → State → Prop}
    (left : Gives m a s (Post slots Γ ρ s ty) (.ok x))
    (right : ∀ t, Frame slots Γ ρ t → Gives m b t (Post slots Γ ρ t ty') (.error code)) :
    Gives m (a ++ (b ++ c)) s q (.error code) :=
  seqOK left fun t h => seqErr (right t h.2.2.2)

end Bridge
