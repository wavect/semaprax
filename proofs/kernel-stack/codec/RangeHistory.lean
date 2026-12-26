import RangeExpression

namespace RangeHistory
open RangeExpression

/-- Possible counter values over finite prefixes. Each step may use a
    different limit. Only guarded increments may write the counter after
    initialization. No limit needs to be attained. -/
inductive Counter (init limit : Int → Prop) : Int → Prop where
  | start {v : Int} : init v → Counter init limit v
  | step {v u : Int} : Counter init limit v → limit u → v < u → Counter init limit (v + 1)

/-- Include zero iterations, even when the initializer exceeds every limit. -/
theorem cover {init limit : Int → Prop} {a b : Span}
    (first : ∀ x, init x → inside a x) (last : ∀ x, limit x → inside b x)
    (x : Int) (h : Counter init limit x) : inside (a.1, max a.2 b.2) x := by
  induction h with
  | start hv =>
    have hv' := first _ hv
    exact ⟨hv'.1, Int.le_trans hv'.2 (Int.le_max_left _ _)⟩
  | step prior hu guarded ih =>
    have lower := ih.1
    have upper := (last _ hu).2
    refine ⟨?_, Int.le_trans ?_ (Int.le_max_right _ _)⟩ <;> omega

/-- Any enclosure, including a provisional full type interval, also
    encloses the possible successor. The copy sees the guarded value
    even if control leaves the loop before the increment executes. -/
theorem copy {init limit : Int → Prop} {s : Span}
    (all : ∀ x, Counter init limit x → inside s x)
    {x u : Int} (h : Counter init limit x) (hu : limit u) (guarded : x < u) :
    inside (s.1, max (s.2 - 1) s.1) x := by
  have upper := (all _ (.step h hu guarded)).2
  refine ⟨(all _ h).1, Int.le_trans ?_ (Int.le_max_left _ _)⟩
  omega

/-- Starting at zero and stopping at two gives copies in [0, 1].
    An extra assignment of −1 before the guard defeats that inference
    even though the next guard still succeeds. -/
example :
    (∀ x, Counter (fun v => v = 0) (fun u => u = 2) x → inside (0, 2) x) ∧
    ((-1 : Int) < 2 ∧ ¬inside (0, 1) (-1)) := by
  refine ⟨?_, by decide⟩
  exact cover (a := (0, 0)) (b := (2, 2))
    (fun x hx => by change x = 0 at hx; subst x; decide)
    (fun x hx => by change x = 2 at hx; subst x; decide)

#print axioms cover
#print axioms copy

end RangeHistory
