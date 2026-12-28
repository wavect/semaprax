import RangeWrites
import RangeInference

namespace RangeDecision
open RangeExpression RangeBinding RangeWrites RangeWords RangeStatus

variable {t : Span} {defs : Inventory} {input : Cache} {fuel : Nat} {op : Op}
    {a b : Query} {x y : Int} {s l r : Store} {past : List Store}

/-- The two operands can read different snapshots. In particular a write
    while evaluating the right operand cannot change the captured left.
    Completeness of the inventory, not the cache, constrains the trace. -/
theorem stored {raw : Raw} (ht : narrow t) (words : Faithful t raw)
    (cache : Session t defs input) (trace : History t defs s past)
    (left : l ∈ s :: past) (right : r ∈ s :: past)
    (hx : Eval t l a x) (hy : Eval t r b y)
    (decision : direct t defs fuel input op a b = true) :
    safe t op x y = .ok (raw op x y) :=
  direct_result ht words cache (successful trace left hx) (successful trace right hy) decision

/-- The compiler recognizes the step independently of the range proof.
    No assumption about other assignments, initialization or memoization
    is needed here. There must be no intervening change to the counter. -/
theorem step {raw : Raw} (words : Faithful t raw) (one : inside t 1)
    (bounded : inside t x) (limit : inside t y) (guarded : x < y) :
    safe t .add x 1 = .ok (raw .add x 1) := by
  have fits : inside t (value .add x 1) := by
    change inside t (x + 1)
    unfold inside at *
    omega
  have legal : valid t .add x 1 = true := rfl
  unfold safe
  rw [ite_eq_left (And.intro legal fits), words .add x 1 bounded one legal fits]

theorem signed_step (bounded : inside signed x) (limit : inside signed y) (guarded : x < y) :
    safe signed .add x 1 = .ok (signedWord .add x 1) :=
  step signed_correct (by decide) bounded limit guarded

theorem unsigned_step (bounded : inside unsigned x) (limit : inside unsigned y) (guarded : x < y) :
    safe unsigned .add x 1 = .ok (unsignedWord .add x 1) :=
  step unsigned_correct (by decide) bounded limit guarded

#print axioms stored
#print axioms step
#print axioms signed_step
#print axioms unsigned_step
end RangeDecision
