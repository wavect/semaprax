/- The layout proof runs on decoded instructions. Its only allowed early
   exit beyond the source fault is the ABI depth guard. -/
namespace Bridge
open Kernel0 KernelStack CoreBytes

abbrev Context := List (Nat × Ty)
abbrev Slots := List Nat

def tag : Ty → Nat
  | .int => 126
  | .bool => 127

def word : Val → Word
  | .i n => .i64 (BitVec.ofInt 64 n)
  | .b b => .i32 (if b then 1 else 0)

def Good : Ty → Val → Prop
  | .int, .i n => fits n
  | .bool, .b _ => True
  | _, _ => False

theorem goodLane {t v} (h : Good t v) : laneOf (word v) = tag t := by
  cases t <;> cases v <;> first | rfl | contradiction

inductive Aligned (R : α → β → Prop) : List α → List β → Prop where
  | nil : Aligned R [] []
  | cons {a b as bs} (h : R a b) (t : Aligned R as bs) : Aligned R (a :: as) (b :: bs)

def Frame (slots : Slots) (Γ : Context) (ρ : Env) (s : State) : Prop :=
  s.locals.map laneOf = slots ∧
  Aligned (fun (p : Nat × Ty) v => Good p.2 v ∧ s.locals[p.1]? = some (word v)) Γ ρ ∧
  s.depth.toNat ≤ 256

def Runs (m : Image) (ops : List Op) (s : State) (f : Flow) : Prop :=
  ∃ k, ∀ n ≥ k, execute m n ops s = some f

theorem Runs.chain {m a b s t f} (x : Runs m a s (.next t)) (y : Runs m b t f) :
    Runs m (a ++ b) s f := by
  obtain ⟨i, hi⟩ := x
  obtain ⟨j, hj⟩ := y
  refine ⟨max i j + 1, ?_⟩
  rintro (_|n) h
  · omega
  have one := hi (n+1) (by omega)
  simp only [CoreBytes.execute, List.foldl_append] at one ⊢
  rw [one]
  exact hj (n+1) (by omega)

theorem Runs.sticky {m a s o} (x : Runs m a s (.stop o)) (b : List Op) :
    Runs m (a ++ b) s (.stop o) := by
  obtain ⟨i, hi⟩ := x
  refine ⟨i+1, ?_⟩
  rintro (_|n) h
  · omega
  have one := hi (n+1) (by omega)
  simp only [CoreBytes.execute, List.foldl_append] at one ⊢
  rw [one]
  induction b with
  | nil => rfl
  | cons op rest ih => exact ih

def Limit (o : Observation) : Prop :=
  o.status = .depthLimit ∧ o.depth = 257 ∧ o.events.getLast? = some ⟨6,[18],none⟩

inductive Gives (m : Image) (ops : List Op) (s : State) (ok : α → State → Prop) :
    Except Fault α → Prop where
  | done {v t} (run : Runs m ops s (.next t)) (post : ok v t) : Gives m ops s ok (.ok v)
  | fail {c o} (run : Runs m ops s (.stop o)) (status : o.status = stopped c) :
      Gives m ops s ok (.error c)
  | limit {r o} (run : Runs m ops s (.stop o)) (hit : Limit o) : Gives m ops s ok r

def Post (slots : Slots) (Γ : Context) (ρ : Env) (s : State) (ty : Ty) (v : Val) (t : State) : Prop :=
  Good ty v ∧ t.stack = word v :: s.stack ∧ t.depth = s.depth ∧ Frame slots Γ ρ t

def Pushed (s : State) (ty : Ty) (v : Val) (t : State) : Prop :=
  Good ty v ∧ t.stack = word v :: s.stack ∧ t.depth = s.depth ∧ t.locals = s.locals

def paramCtx (ts : List Ty) : Context := ts.zipIdx.map fun p => (p.2, p.1)

-- A false clause leaves the function through the failing import.
def demandCode (clause : Nat) : List Op :=
  [.simple 69, .branch none [.c32 clause, .call 6, .simple 0] []]

-- The body ends at the write of the result slot. The clauses of `ensures`
-- read that slot before the depth is restored.
def enclosed (arity : Nat) (inner : List Op) : List Op :=
  enter ++ inner ++ leave ++ [.get arity]

def framedCode (arity : Nat) (ops checks : List Op) : List Op :=
  enclosed arity (ops ++ (.setLocal arity :: checks))

def cmpByte : Ty → CmpOp → Nat
  | .bool, .eq => 70
  | .bool, _ => 71
  | .int, .eq => 81
  | .int, .ne => 82
  | .int, .lt => 83
  | .int, .gt => 85
  | .int, .le => 87
  | .int, .ge => 89
end Bridge
