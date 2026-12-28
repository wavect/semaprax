import RangeBinding

namespace RangeWrites
open RangeExpression RangeBinding

/- One integer type and one fixed inventory. IDs are assumed to identify
   the intended bindings. Each successful RHS reads a single store snapshot.
   Unknown leaves and external inputs can supply any value of the type.
   The history records all changes to that store, including repeated writes
   at one site. It does not model effects inside an RHS, control flow,
   counter recognition or the extraction of the inventory from HIR. -/

abbrev Store := Nat → Option Int

def assign (s : Store) (i : Nat) (x : Int) : Store :=
  fun j => if i = j then some x else s j

inductive Eval (t : Span) (s : Store) : Query → Int → Prop where
  | unknown {x} : inside t x → Eval t s .unknown x
  | literal {x} : inside t x → Eval t s (.literal x) x
  | binding {i x} : s i = some x → Eval t s (.binding i) x
  | expr {q x} : Eval t s q x → Eval t s (.expr q) x
  | binary {op a b x y z} : Eval t s a x → Eval t s b y →
      checked t op x y = some z → Eval t s (.binary op a b) z

/-- The current store and all earlier snapshots, newest first. An
    initializer may run again on re-entry. An update needs a live value. -/
inductive History (t : Span) (defs : Inventory) : Store → List Store → Prop where
  | empty : History t defs (fun _ => none) []
  | input {s past i x} : History t defs s past → defs i = none → inside t x →
      History t defs (assign s i x) (s :: past)
  | initial {s past i first updates x} : History t defs s past →
      defs i = some (writes first updates) → Eval t s first x →
      History t defs (assign s i x) (s :: past)
  | update {s past i first updates q old x} : History t defs s past →
      defs i = some (writes first updates) → s i = some old →
      q ∈ updates → Eval t s q x →
      History t defs (assign s i x) (s :: past)

  | beginLoop {s past i first limit x} : History t defs s past →
      defs i = some (.counter first limit) → Eval t s first x →
      History t defs (assign s i x) (s :: past)
  | advance {s past i first limit x u} : History t defs s past →
      defs i = some (.counter first limit) → s i = some x →
      Eval t s limit u → x < u →
      History t defs (assign s i (x+1)) (s :: past)
  | capture {s past i j first limit x u} : History t defs s past →
      defs i = some (.counter first limit) → defs j = some (.copy i) →
      s i = some x → Eval t s limit u → x < u →
      History t defs (assign s j x) (s :: past)

variable {t : Span} {defs : Inventory} {s : Store} {past : List Store}
    {i : Nat} {q : Query} {x : Int}

def Reads (t : Span) (defs : Inventory) (s : Store) :=
  ∀ i x, s i = some x → Reach t defs (.binding i) x

theorem eval_reach (reads : Reads t defs s) (h : Eval t s q x) :
    Reach t defs q x := by
  induction h with
  | unknown ok => exact .unknown ok
  | literal ok => exact .literal ok
  | binding found => exact reads _ _ found
  | expr _ ih => exact .expr ih
  | binary _ _ ok left right => exact .binary left right ok

def Snapshots (t : Span) (defs : Inventory) (s : Store) (past : List Store) :=
  Reads t defs s ∧ ∀ r ∈ past, Reads t defs r

private theorem extendReads (prior : Snapshots t defs s past)
    (value : Reach t defs (.binding i) x) :
    Snapshots t defs (assign s i x) (s :: past) := by
  constructor
  · intro j y found
    unfold assign at found
    split at found
    · rename_i eq
      cases eq
      cases found
      exact value
    · exact prior.1 j y found
  · intro r hr
    rcases List.mem_cons.mp hr with rfl | earlier
    · exact prior.1
    · exact prior.2 r earlier

private theorem binding_origin (h : Reach t defs (.binding i) x)
    (site : defs i = some q) : Reach t defs q x := by
  cases h with
  | unbound absent _ => rw [site] at absent; contradiction
  | read origin value =>
    rw [site] at origin
    cases origin
    exact value

theorem reads_reach (h : History t defs s past) : Snapshots t defs s past := by
  induction h with
  | empty =>
    constructor
    · intro i x found
      contradiction
    · intro r hr
      simp at hr
  | input _ absent ok ih => exact extendReads ih (.unbound absent ok)
  | initial _ inventory rhs ih =>
    exact extendReads ih (.read inventory (RangeBinding.member _ _ (.inl rfl) (eval_reach ih.1 rhs)))
  | update _ inventory _ site rhs ih =>
    exact extendReads ih (.read inventory (RangeBinding.member _ _ (.inr site) (eval_reach ih.1 rhs)))
  | beginLoop _ site rhs ih => exact extendReads ih (.read site (.start (eval_reach ih.1 rhs)))
  | advance _ site old limit guard ih =>
    have prior := binding_origin (ih.1 _ _ old) site
    exact extendReads ih (.read site (.step prior (eval_reach ih.1 limit) guard))
  | capture _ site target old limit guard ih =>
    have prior := binding_origin (ih.1 _ _ old) site
    exact extendReads ih (.read target (.copy site prior (eval_reach ih.1 limit) guard))

theorem successful (h : History t defs s past) {r : Store} (atRead : r ∈ s :: past)
    (rhs : Eval t r q x) : Reach t defs q x := by
  have all := reads_reach h
  refine eval_reach ?_ rhs
  rcases List.mem_cons.mp atRead with rfl | earlier
  · exact all.1
  · exact all.2 r earlier

-- A cyclic inventory has a concrete finite derivation. Load an input,
-- initialize the local from it, then read the old local in its own update.
private def inc : Query := .expr (.binary .add (.binding 1) (.literal 1))
private def locals : Inventory :=
  fun i => if i = 1 then some (writes (.binding 0) [inc]) else none

example : Reach (0, 10) locals (.binding 1) 4 := by
  let s := assign (fun _ => none) 0 3
  let r := assign s 1 3
  have input : History (0, 10) locals s [fun _ => none] :=
    .input (i := 0) (x := 3) .empty rfl (by decide)
  have init : History (0, 10) locals r [s, fun _ => none] :=
    .initial (i := 1) (x := 3) (first := .binding 0) (updates := [inc]) input rfl (.binding rfl)
  have rhs : Eval (0, 10) r inc 4 :=
    .expr (.binary (op := .add) (a := .binding 1) (b := .literal 1) (x := 3) (y := 1)
       (.binding rfl) (.literal (by decide)) rfl)
  have updated : History (0, 10) locals (assign r 1 4) [r, s, fun _ => none] :=
    .update (first := .binding 0) (updates := [inc]) (q := inc) (old := 3)
      init rfl rfl (by simp) rhs
  exact (reads_reach updated).1 1 4 rfl

#print axioms eval_reach
#print axioms reads_reach
#print axioms successful

end RangeWrites
