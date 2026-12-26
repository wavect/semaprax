import RangeInference

namespace RangeReplay
open RangeExpression RangeBinding

/-- One operation in traversal order for a single integer type. The producer
    supplies the inventory, operand queries, order and guard recognition.
    Replay checks the raw decision, not extraction from the source or HIR. -/
structure Decision where
  guarded : Bool
  op : Op
  left : Query
  right : Query
  raw : Bool

private def addition : Op → Bool
  | .add => true
  | _ => false

private def agrees (row : Decision) (plain : Bool) : Bool :=
  (!row.guarded || addition row.op) && decide (row.raw = (row.guarded || plain))

-- The Rust loop visits both operands even for a previously marked step.
-- Reuse the two answers for the decision and the following row's cache.
def replay (fuel : Nat) (t : Span) (defs : Inventory) : Cache → List Decision → Bool
  | _, [] => true
  | cache, row :: rest =>
    let left := infer t defs fuel row.left 1 cache
    let right := infer t defs fuel row.right 1 left.2
    agrees row (skip t left.1 right.1 row.op) && replay fuel t defs right.2 rest

def verify (fuel : Nat) (t : Span) (defs : Inventory) (rows : List Decision) : Bool :=
  replay fuel t defs (fun _ => none) rows

variable {fuel : Nat} {t : Span} {defs : Inventory} {rows : List Decision}
    {row : Decision} {cache : Cache}

/-- A raw decision either marks a guarded addition or has a direct
    justification in a session reached by ordered inference. -/
theorem justification (session : Session t defs cache)
    (accepted : replay fuel t defs cache rows = true)
    (here : row ∈ rows) (raw : row.raw = true) :
    (row.guarded = true ∧ row.op = .add) ∨
    ∃ input, Session t defs input ∧ direct t defs fuel input row.op row.left row.right = true := by
  induction rows generalizing cache with
  | nil => simp at here
  | cons head rest ih =>
    let mid := (infer t defs fuel head.left 1 cache).2
    let next := (infer t defs fuel head.right 1 mid).2
    change (agrees head (direct t defs fuel cache head.op head.left head.right) &&
      replay fuel t defs next rest) = true at accepted
    simp only [Bool.and_eq_true] at accepted
    rcases List.mem_cons.mp here with eq | later
    · subst head
      have ok := accepted.1
      simp only [agrees, Bool.and_eq_true, decide_eq_true_eq] at ok
      cases g : row.guarded with
      | false =>
        right
        refine ⟨cache, session, ?_⟩
        simpa only [g, Bool.false_or, raw] using ok.2.symm
      | true =>
        left
        refine ⟨rfl, ?_⟩
        have add : addition row.op = true := by simpa [g] using ok.1
        cases e : row.op <;> simp [e, addition] at add ⊢
    · have first : Session t defs mid := .ask session fuel head.left 1
      have second : Session t defs next := .ask first fuel head.right 1
      exact ih second accepted.2 later

/-- For a marked step the *actual* operands must still be the counter
    that passed the strict comparison and the literal increment one.
    This is a per-execution assumption, not a claim that arbitrary pairs
    of separately reachable values satisfy the guard. -/
theorem verified_safe {x y : Int} (ht : narrow t)
    (accepted : verify fuel t defs rows = true) (here : row ∈ rows)
    (raw : row.raw = true) (left : Reach t defs row.left x) (right : Reach t defs row.right y)
    (step : row.guarded = true → ∃ bound, inside t bound ∧ x < bound ∧ y = 1) :
    valid t row.op x y = true ∧ inside t (value row.op x y) := by
  rcases justification (fuel := fuel) (t := t) (defs := defs) .start accepted here raw with
    ⟨guarded, op⟩ | ⟨_, session, decision⟩
  · obtain ⟨bound, fits, lt, one⟩ := step guarded
    rw [op, one]
    have lower := (typed left).1
    have upper := fits.2
    exact ⟨rfl, by change t.1 ≤ x + 1 ∧ x + 1 ≤ t.2; omega⟩
  · exact direct_safe ht session left right decision

-- Even a direct success cannot excuse a spurious non-addition guard.
example : verify 1 (0, 10) (fun _ => none)
    [⟨true, .mul, .literal 2, .literal 3, true⟩] = false := by decide

-- A guarded step can be raw when its left interval alone is too wide.
example : verify 1 (0, 10) (fun _ => none)
    [⟨true, .add, .unknown, .literal 1, true⟩,
     ⟨false, .add, .unknown, .literal 1, false⟩] = true := by decide

#print axioms justification
#print axioms verified_safe

end RangeReplay
