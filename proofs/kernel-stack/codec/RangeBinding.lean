import RangeHistory

/- An inventory describes one integer type in one function. A query
   models either an expression or a step of the analysis. Binding IDs
   need only be unique in the inventory, not consecutive. -/
namespace RangeBinding
open RangeExpression RangeHistory

inductive Query where
  | unknown
  | literal (v : Int)
  | expr (body : Query) -- entry to Intervals::of, where the depth check occurs
  | binary (op : Op) (a b : Query)
  | binding (i : Nat)
  | join (prior write : Query)
  | counter (first limit : Query)
  | copy (i : Nat)

abbrev Inventory := Nat → Option Query
abbrev Cache := Nat → Option Span

-- All ordinary writes are included, even on mutually exclusive paths.
def writes (first : Query) (updates : List Query) :=
  updates.foldl Query.join first

-- Finite derivations overapproximate the successful values of the
-- inventory. Reads in an initializer or assignment may use ANY value
-- admitted for that ID, regardless of iteration or execution order.
-- The relation contains no computed bounds, memo table or depth limit.
inductive Reach (t : Span) (defs : Inventory) : Query → Int → Prop where
  | unknown {x} : inside t x → Reach t defs .unknown x
  | literal {x} : inside t x → Reach t defs (.literal x) x
  | expr {q x} : Reach t defs q x → Reach t defs (.expr q) x
  | binary {op a b x y z} : Reach t defs a x → Reach t defs b y →
      checked t op x y = some z → Reach t defs (.binary op a b) z
  | unbound {i x} : defs i = none → inside t x → Reach t defs (.binding i) x
  | read {i q x} : defs i = some q → Reach t defs q x → Reach t defs (.binding i) x
  | prior {a b x} : Reach t defs a x → Reach t defs (.join a b) x
  | write {a b x} : Reach t defs b x → Reach t defs (.join a b) x
  | start {a b x} : Reach t defs a x → Reach t defs (.counter a b) x
  | step {a b x u} : Reach t defs (.counter a b) x → Reach t defs b u →
      x < u → Reach t defs (.counter a b) (x + 1)
  | copy {i a b x u} : defs i = some (.counter a b) →
      Reach t defs (.counter a b) x → Reach t defs b u →
      x < u → Reach t defs (.copy i) x

variable {t : Span} {defs : Inventory} {q a b : Query} {v : Int}

theorem typed (h : Reach t defs q v) : inside t v := by
  induction h with
  | binary _ _ ok _ _ =>
    unfold checked at ok
    split at ok
    · rename_i valid
      cases ok
      exact valid.2
    · contradiction
  | step _ _ guard hx hu =>
    unfold inside at *
    omega
  | _ => assumption

theorem member (first : Query) (updates : List Query)
    (source : q = first ∨ q ∈ updates) (h : Reach t defs q v) :
    Reach t defs (writes first updates) v := by
  induction updates generalizing first q with
  | nil =>
    simp only [List.not_mem_nil, or_false] at source
    subst q
    exact h
  | cons next rest ih =>
    simp only [List.mem_cons] at source
    change Reach t defs (writes (.join first next) rest) v
    rcases source with rfl | rfl | later
    · exact ih _ (.inl rfl) (.prior h)
    · exact ih _ (.inl rfl) (.write h)
    · exact ih _ (.inr later) h

theorem history (h : Reach t defs (.counter a b) v) :
    Counter (Reach t defs a) (Reach t defs b) v := by
  generalize eq : Query.counter a b = goal at h
  induction h with
  | start first _ => cases eq; exact .start first
  | step _ limit guard previous _ => cases eq; exact .step (previous rfl) limit guard
  | _ => contradiction

theorem from_history (h : Counter (Reach t defs a) (Reach t defs b) v) :
    Reach t defs (.counter a b) v := by
  induction h with
  | start first => exact .start first
  | step _ limit guard previous => exact .step previous limit guard

def put (cache : Cache) (i : Nat) (s : Span) : Cache :=
  fun j => if i = j then some s else cache j

def Covers (t : Span) (defs : Inventory) (q : Query) (s : Span) :=
  ∀ x, Reach t defs q x → inside s x

def Good (t : Span) (defs : Inventory) (cache : Cache) :=
  ∀ i s, cache i = some s → Covers t defs (.binding i) s

theorem put_good {cache : Cache} {i : Nat} {s : Span}
    (old : Good t defs cache) (entry : Covers t defs (.binding i) s) :
    Good t defs (put cache i s) := by
  intro j r h
  unfold put at h
  split at h
  · rename_i eq
    cases eq
    cases h
    exact entry
  · exact old j r h

theorem empty : Good t defs (fun _ => none) := by
  intro i s h
  contradiction

-- Rust uses a depth cutoff on expression entry. The separate recursion
-- fuel makes this Lean function total even for malformed inventories.
-- Exhaustion returns the full type, never a partial union of writes.
def infer (t : Span) (defs : Inventory) : Nat → Query → Nat → Cache → Span × Cache
  | 0, _, _, cache => (t, cache)
  | fuel + 1, q, depth, cache =>
    let go := infer t defs fuel
    match q with
    | .unknown => (t, cache)
    | .literal v => ((v, v), cache)
    | .expr body => if depth > 48 then (t, cache) else go body depth cache
    | .binary op a b =>
      let left := go a (depth + 1) cache
      let right := go b (depth + 1) left.2
      (clip t (transfer op left.1 right.1), right.2)
    | .binding i =>
      match cache i with
      | some s => (s, cache)
      | none =>
        match defs i with
        | none => (t, cache)
        | some rhs =>
          let answer := go rhs (depth + 1) (put cache i t)
          (answer.1, put answer.2 i answer.1)
    | .join a b =>
      let l := go a depth cache
      let r := go b depth l.2
      ((min l.1.1 r.1.1, max l.1.2 r.1.2), r.2)
    | .counter a b =>
      let start := go a depth cache
      let limit := go b depth start.2
      ((start.1.1, max start.1.2 limit.1.2), limit.2)
    | .copy i =>
      let found := go (.binding i) depth cache
      ((found.1.1, max (found.1.2 - 1) found.1.1), found.2)

#print axioms typed
#print axioms member
#print axioms history
#print axioms from_history
#print axioms put_good
end RangeBinding
