import RangeBinding
import RangeWords

namespace RangeBinding
open RangeExpression RangeHistory RangeWords

variable {t : Span} {defs : Inventory} {input : Cache}

theorem full (q : Query) : Covers t defs q t :=
  fun _ h => typed h

-- A cache entry describes the binding for the whole inventory. In
-- particular, it does not depend on the path to this lookup, on the
-- iteration, on the recursion fuel or on the order of previous queries.
theorem sound (ht : narrow t) (fuel : Nat) (q : Query) (depth : Nat)
    (ok : Good t defs input) :
    Covers t defs q (infer t defs fuel q depth input).1 ∧
    Good t defs (infer t defs fuel q depth input).2 := by
  induction fuel generalizing q depth input with
  | zero => exact ⟨full q, ok⟩
  | succ fuel ih =>
    cases q <;> rw [infer]
    case unknown => exact ⟨full _, ok⟩
    case literal v =>
      refine ⟨?_, ok⟩
      intro x h
      cases h
      exact ⟨Int.le_refl _, Int.le_refl _⟩
    case expr body =>
      split
      · exact ⟨full _, ok⟩
      · obtain ⟨bound, next⟩ := ih body depth ok
        refine ⟨?_, next⟩
        intro x h
        cases h with
        | expr h => exact bound x h
    case binary op a b =>
      obtain ⟨left, mid⟩ := ih a (depth + 1) ok
      obtain ⟨right, after⟩ := ih b (depth + 1) mid
      refine ⟨?_, after⟩
      intro z h
      cases h with
      | binary hx hy hz => exact clip_sound ht (left _ hx) (right _ hy) hz
    case binding i =>
      cases hit : input i with
      | some s => exact ⟨ok i s hit, ok⟩
      | none =>
        cases found : defs i with
        | none => exact ⟨full _, ok⟩
        | some rhs =>
          -- Recursive re-entry reads the full type. Only after every
          -- write has been analyzed is that provisional entry replaced.
          have provisional := put_good (i := i) ok (full _)
          obtain ⟨body, after⟩ := ih rhs (depth + 1) provisional
          have bound : Covers t defs (.binding i)
              (infer t defs fuel rhs (depth + 1) (put input i t)).1 := by
            intro x h
            cases h with
            | unbound missing _ => rw [found] at missing; contradiction
            | read origin value =>
              rw [found] at origin
              cases origin
              exact body x value
          exact ⟨bound, put_good after bound⟩
    case join a b =>
      obtain ⟨left, mid⟩ := ih a depth ok
      obtain ⟨right, after⟩ := ih b depth mid
      refine ⟨?_, after⟩
      intro x h
      cases h with
      | prior h =>
        exact ⟨Int.le_trans (Int.min_le_left _ _) (left x h).1,
          Int.le_trans (left x h).2 (Int.le_max_left _ _)⟩
      | write h =>
        exact ⟨Int.le_trans (Int.min_le_right _ _) (right x h).1,
          Int.le_trans (right x h).2 (Int.le_max_right _ _)⟩
    case counter a b =>
      obtain ⟨initial, mid⟩ := ih a depth ok
      obtain ⟨limit, after⟩ := ih b depth mid
      exact ⟨fun x h => cover initial limit x (history h), after⟩
    case copy i =>
      obtain ⟨counter, after⟩ := ih (.binding i) depth ok
      refine ⟨?_, after⟩
      intro x h
      cases h with
      | copy origin prior limit guard =>
        exact RangeHistory.copy
          (fun v trace => counter v (.read origin (from_history trace)))
          (history prior) limit guard

-- A function's operations are visited in sequence with one shared map.
-- This permits a cached interval computed at a different recursion depth.
inductive Session (t : Span) (defs : Inventory) : Cache → Prop where
  | start : Session t defs (fun _ => none)
  | ask {cache} (prior : Session t defs cache) (fuel : Nat) (q : Query) (depth : Nat) :
      Session t defs (infer t defs fuel q depth cache).2

theorem session_good (ht : narrow t) (session : Session t defs input) :
    Good t defs input := by
  induction session with
  | start => exact empty
  | ask _ fuel q depth ih => exact (sound ht fuel q depth ih).2

-- The raw decision uses the un-clipped transfer of the two operands.
def direct (t : Span) (defs : Inventory) (fuel : Nat) (input : Cache)
    (op : Op) (a b : Query) : Bool :=
  let left := infer t defs fuel a 1 input
  let right := infer t defs fuel b 1 left.2
  skip t left.1 right.1 op

theorem direct_safe {fuel : Nat} {op : Op} {a b : Query} {x y : Int}
    (ht : narrow t) (session : Session t defs input)
    (left : Reach t defs a x) (right : Reach t defs b y)
    (decision : direct t defs fuel input op a b = true) :
    valid t op x y = true ∧ inside t (value op x y) := by
  obtain ⟨l, mid⟩ := sound ht fuel a 1 (session_good ht session)
  have r := (sound ht fuel b 1 mid).1
  exact elision ht (l x left) (r y right) decision

theorem direct_result {raw : RangeStatus.Raw} {fuel : Nat} {op : Op}
    {a b : Query} {x y : Int} (ht : narrow t) (faithful : RangeStatus.Faithful t raw)
    (session : Session t defs input)
    (left : Reach t defs a x) (right : Reach t defs b y)
    (decision : direct t defs fuel input op a b = true) :
    RangeStatus.safe t op x y = .ok (raw op x y) := by
  have ok := direct_safe ht session left right decision
  unfold RangeStatus.safe
  rw [ite_eq_left ok, faithful op x y (typed left) (typed right) ok.1 ok.2]

theorem signed_result {fuel : Nat} {op : Op} {a b : Query} {x y : Int}
    (session : Session signed defs input)
    (left : Reach signed defs a x) (right : Reach signed defs b y)
    (decision : direct signed defs fuel input op a b = true) :
    RangeStatus.safe signed op x y = .ok (signedWord op x y) :=
  direct_result (by decide) signed_correct session left right decision

theorem unsigned_result {fuel : Nat} {op : Op} {a b : Query} {x y : Int}
    (session : Session unsigned defs input)
    (left : Reach unsigned defs a x) (right : Reach unsigned defs b y)
    (decision : direct unsigned defs fuel input op a b = true) :
    RangeStatus.safe unsigned op x y = .ok (unsignedWord op x y) :=
  direct_result (by decide) unsigned_correct session left right decision

#print axioms sound
#print axioms session_good
#print axioms direct_safe
#print axioms direct_result
#print axioms signed_result
#print axioms unsigned_result
end RangeBinding
