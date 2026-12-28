import RangeExpression

/- An elided operation executes on words. A retained check has the
   specified arithmetic status semantics. Trace the operands visited,
   including a failed operand, and stop at its first error. -/
namespace RangeStatus
open RangeExpression

abbrev Raw := Op → Int → Int → Int
abbrev Faithful (t : Span) (raw : Raw) :=
  ∀ (op : Op) (x y : Int), inside t x → inside t y →
    valid t op x y = true → inside t (value op x y) → raw op x y = value op x y

-- The arithmetic codes of src/wasm/aggregate.rs. A failed opaque
-- operand may carry any other status and its parent must preserve it.
def code (op : Op) (y : Int) : Nat :=
  match op with
  | .add => 1
  | .sub => 2
  | .mul => 3
  | .div => if y = 0 then 4 else 5
  | .rem => if y = 0 then 6 else 7

abbrev Result := Except Nat Int
abbrev Observation := List Nat × Result

def safe (t : Span) (op : Op) (x y : Int) : Result :=
  if valid t op x y ∧ inside t (value op x y) then .ok (value op x y)
  else .error (code op y)

inductive Expr (t : Span) where
  | operand (tag : Nat) (span : Span) (r : Result)
      (sound : ∀ x, r = .ok x → inside t x ∧ inside span x)
  | binary (op : Op) (a b : Expr t)

variable {t : Span}

def interval : Expr t → Span
  | .operand _ s _ _ => s
  | .binary op a b => clip t (transfer op (interval a) (interval b))

def ordered (first : Observation) (next : Unit → Observation)
    (combine : Int → Int → Result) : Observation :=
  match first.2 with
  | .error c => (first.1, .error c)
  | .ok x =>
    let second := next ()
    (first.1 ++ second.1, match second.2 with
      | .error c => .error c
      | .ok y => combine x y)

theorem left_failure (logs : List Nat) (c : Nat) (next : Unit → Observation)
    (combine : Int → Int → Result) :
    ordered (logs, .error c) next combine = (logs, .error c) := rfl

theorem right_failure (l r : List Nat) (x : Int) (c : Nat)
    (combine : Int → Int → Result) :
    ordered (l, .ok x) (fun _ => (r, .error c)) combine = (l ++ r, .error c) := rfl

def observe (raw : Raw) (fast : Bool) : Expr t → Observation
  | .operand tag _ r _ => ([tag], r)
  | .binary op a b =>
    ordered (observe raw fast a) (fun _ => observe raw fast b) fun x y =>
      if fast && skip t (interval a) (interval b) op then .ok (raw op x y)
      else safe t op x y

theorem sound (ht : narrow t) (raw : Raw) (e : Expr t) :
    ∀ z, (observe raw false e).2 = .ok z → inside t z ∧ inside (interval e) z := by
  induction e with
  | operand tag s r h => exact h
  | binary op a b left right =>
    intro z h
    obtain ⟨l, u, hl⟩ : ∃ l u, observe raw false a = (l, u) := ⟨_, _, rfl⟩
    obtain ⟨r, v, hr⟩ : ∃ r v, observe raw false b = (r, v) := ⟨_, _, rfl⟩
    simp only [observe, hl, hr, Bool.false_and, Bool.false_eq_true, ite_false] at h
    cases u with
    | error => contradiction
    | ok x =>
      cases v with
      | error => contradiction
      | ok y =>
        change safe t op x y = .ok z at h
        have hx := left x (by rw [hl])
        have hy := right y (by rw [hr])
        unfold safe at h
        split at h
        · rename_i ok
          cases h
          exact ⟨ok.2, clip_sound ht hx.2 hy.2 (by unfold checked; rw [ite_eq_left ok])⟩
        · contradiction

theorem same_trace_and_status {raw : Raw} (ht : narrow t) (words : Faithful t raw)
    (e : Expr t) : observe raw true e = observe raw false e := by
  induction e with
  | operand => rfl
  | binary op a b left right =>
    simp only [observe, left, right, Bool.true_and, Bool.false_and, Bool.false_eq_true, ite_false]
    cases ha : observe raw false a with
    | mk l u =>
      cases u with
      | error => rfl
      | ok x =>
        cases hb : observe raw false b with
        | mk r v =>
          cases v with
          | error => rfl
          | ok y =>
            have hx := sound ht raw a x (by rw [ha])
            have hy := sound ht raw b y (by rw [hb])
            by_cases h : skip t (interval a) (interval b) op = true
            · have ok := elision ht hx.2 hy.2 h
              have eq := words op x y hx.1 hy.1 ok.1 ok.2
              simp only [ordered, h, ite_true, eq, safe, ite_eq_left ok]
            · simp only [ordered, ite_eq_right h]

#print axioms left_failure
#print axioms right_failure
#print axioms sound
#print axioms same_trace_and_status
end RangeStatus
