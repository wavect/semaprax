import RangeProduct
import RangeDivision
import RangeRemainder

/- The interval transfer and elision rules from src/wasm/ranges.rs.
   An expression is a tree of arithmetic operations of one type. Its
   leaves summarize evaluated bindings, constants and opaque subtrees.
   Only successful leaf evaluations must satisfy their declared bounds. -/
namespace RangeExpression

abbrev Span := Int × Int
abbrev inside (s : Span) (x : Int) := s.1 ≤ x ∧ x ≤ s.2
abbrev subset (s t : Span) := t.1 ≤ s.1 ∧ s.2 ≤ t.2
abbrev narrow (t : Span) := -(2^127 : Int) < t.1 ∧ t.2 < 2^127-1

inductive Op where
  | add | sub | mul | div | rem

def value (op : Op) (x y : Int) : Int :=
  match op with
  | .add => x + y
  | .sub => x - y
  | .mul => x * y
  | .div => x.tdiv y
  | .rem => x.tmod y

-- Zero and signed minimum / -1 both stay on the checked path.
def valid (t : Span) (op : Op) (x y : Int) : Bool :=
  match op with
  | .div | .rem => decide (y ≠ 0 ∧ ¬(x = t.1 ∧ y = -1))
  | _ => true

def transfer (op : Op) (a b : Span) : Option Span :=
  match op with
  | .add => some (a.1 + b.1, a.2 + b.2)
  | .sub => some (a.1 - b.2, a.2 - b.1)
  | .mul => some (RangeProduct.lo a.1 a.2 b.1 b.2, RangeProduct.hi a.1 a.2 b.1 b.2)
  | .div => if b.1 ≤ 0 then none else
      some ((if a.1 < 0 then a.1.tdiv b.1 else a.1.tdiv b.2),
            (if a.2 < 0 then a.2.tdiv b.2 else a.2.tdiv b.1))
  | .rem => if b.1 ≤ 0 then none else
      some (max (min a.1 0) (1 - b.2), min (max a.2 0) (b.2 - 1))

theorem transfer_sound {t a b s : Span} {x y : Int} {op : Op}
    (ht : narrow t) (hx : inside a x) (hy : inside b y)
    (h : transfer op a b = some s) :
    valid t op x y = true ∧
    (inside t (value op x y) → inside s (value op x y)) ∧
    (subset s t → inside t (value op x y)) := by
  suffices hs : valid t op x y = true ∧
      (inside t (value op x y) ∨ subset s t → inside s (value op x y)) by
    refine ⟨hs.1, fun h => hs.2 (.inl h), fun h => ?_⟩
    have hu := hs.2 (.inr h)
    exact ⟨Int.le_trans h.1 hu.1, Int.le_trans hu.2 h.2⟩
  obtain ⟨ax, xb⟩ := hx
  obtain ⟨cy, yd⟩ := hy
  cases op <;> simp only [transfer] at h
  · cases h
    exact ⟨rfl, fun _ => ⟨Int.add_le_add ax cy, Int.add_le_add xb yd⟩⟩
  · cases h
    exact ⟨rfl, fun _ => ⟨Int.sub_le_sub ax yd, Int.sub_le_sub xb cy⟩⟩
  · cases h
    refine ⟨rfl, ?_⟩
    have hp := RangeProduct.bounds ax xb cy yd
    simp only [inside, value, subset]
    intro use
    rcases use with fits | within
    · have eq : RangeProduct.sat (x*y) = x*y := by
        unfold RangeProduct.sat
        unfold narrow at ht
        omega
      rw [eq] at hp
      exact hp
    · exact RangeProduct.interior (Int.lt_of_lt_of_le ht.1 within.1)
        (Int.lt_of_le_of_lt within.2 ht.2) hp.1 hp.2
  · split at h
    · contradiction
    · cases h
      exact ⟨by simp only [valid, decide_eq_true_eq]; omega,
        fun _ => RangeDivision.bounds ax xb cy yd (by omega)⟩
  · split at h
    · contradiction
    · cases h
      exact ⟨by simp only [valid, decide_eq_true_eq]; omega,
        fun _ => RangeRemainder.bounds ax xb cy yd (by omega)⟩

def clip (t : Span) : Option Span → Span
  | some s => if s.1 ≤ t.2 ∧ t.1 ≤ s.2 then (max s.1 t.1, min s.2 t.2) else t
  | none => t

def checked (t : Span) (op : Op) (x y : Int) : Option Int :=
  if valid t op x y ∧ inside t (value op x y) then some (value op x y) else none

theorem clip_sound {t a b : Span} {x y z : Int} {op : Op}
    (ht : narrow t) (hx : inside a x) (hy : inside b y)
    (h : checked t op x y = some z) :
    inside (clip t (transfer op a b)) z := by
  unfold checked at h
  split at h
  · rename_i ok
    cases h
    cases eq : transfer op a b with
    | none => exact ok.2
    | some s =>
      have hs := (transfer_sound ht hx hy eq).2.1 ok.2
      simp only [clip]
      split
      · exact ⟨Int.max_le.mpr ⟨hs.1, ok.2.1⟩, Int.le_min.mpr ⟨hs.2, ok.2.2⟩⟩
      · exact ok.2
  · contradiction

inductive Tree where
  | leaf (s : Span) (result : Option Int) (sound : ∀ v, result = some v → inside s v)
  | binary (op : Op) (left right : Tree)

def estimate (t : Span) : Tree → Span
  | .leaf s _ _ => s
  | .binary op a b => clip t (transfer op (estimate t a) (estimate t b))

def skip (t a b : Span) (op : Op) : Bool :=
  match transfer op a b with
  | none => false
  | some s => decide (subset s t)

theorem elision {t a b : Span} {x y : Int} {op : Op}
    (ht : narrow t) (hx : inside a x) (hy : inside b y)
    (h : skip t a b op = true) :
    valid t op x y = true ∧ inside t (value op x y) := by
  unfold skip at h
  split at h
  · contradiction
  · rename_i s eq
    have sound := transfer_sound ht hx hy eq
    exact ⟨sound.1, sound.2.2 (of_decide_eq_true h)⟩

-- A failed child publishes no value. A skipped check computes the
-- mathematical operation. The elision theorem ensures it is representable.
def run (t : Span) (fast : Bool) : Tree → Option Int
  | .leaf _ r _ => r
  | .binary op a b =>
    (run t fast a).bind fun x =>
    (run t fast b).bind fun y =>
    if fast && skip t (estimate t a) (estimate t b) op then some (value op x y)
    else checked t op x y

theorem enclosure {t : Span} (ht : narrow t) (e : Tree) :
    ∀ z, run t false e = some z → inside (estimate t e) z := by
  induction e with
  | leaf s r h => exact h
  | binary op a b left right =>
    intro z h
    simp only [run, Bool.false_and, Bool.false_eq_true, ite_false] at h
    cases ha : run t false a with
    | none => simp [ha] at h
    | some x =>
      cases hb : run t false b with
      | none => simp [hb] at h
      | some y =>
        rw [ha, hb] at h
        exact clip_sound ht (left x ha) (right y hb) h

theorem agreement {t : Span} (ht : narrow t) (e : Tree) :
    run t true e = run t false e := by
  induction e with
  | leaf => rfl
  | binary op a b left right =>
    simp only [run, left, right, Bool.true_and, Bool.false_and, Bool.false_eq_true, ite_false]
    cases ha : run t false a with
    | none => rfl
    | some x =>
      cases hb : run t false b with
      | none => rfl
      | some y =>
        simp only [Option.bind_some]
        split
        · rename_i h
          have ok := elision ht (enclosure ht a x ha) (enclosure ht b y hb) h
          exact (ite_eq_left ok).symm
        · rfl

theorem i64_agreement (e : Tree) :
    run (-(2^63), 2^63-1) true e = run (-(2^63), 2^63-1) false e :=
  agreement (by decide) e

theorem usize_agreement (e : Tree) :
    run (0, 2^64-1) true e = run (0, 2^64-1) false e :=
  agreement (by decide) e

#print axioms transfer_sound
#print axioms clip_sound
#print axioms elision
#print axioms enclosure
#print axioms agreement
#print axioms i64_agreement
#print axioms usize_agreement

end RangeExpression
