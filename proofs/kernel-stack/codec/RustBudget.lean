/- Append after CoreBytes.Bytes. Model of CappedVec writes under a single
   initially clear active ledger, no nesting or intervening charges, stable
   slices and successful allocation. Each fresh buffer has a distinct Nat
   identity. Values are assumed bytes. The event stream is given, not
   inferred from Rust control flow. A copy reads the source at that step.

   The zero-floor theorem covers the overflow check in target_evidence.rs
   bounded_wasm_with_limit, conditional on the other checks succeeding.
   It does not certify Wasm validation, the whole emitter, RSS, diagnostic
   attribution or publication by callers that omit the gate. -/
namespace CoreBytes.Codec.RustBudget

abbrev Buffers := Nat → Bytes

inductive Op where
  | push (dst byte : Nat)
  | slice (dst : Nat) (body : Bytes)
  | copy (dst src : Nat)

def dst : Op → Nat
  | .push d _ | .slice d _ | .copy d _ => d

def payload (b : Buffers) : Op → Bytes
  | .push _ x => [x]
  | .slice _ xs => xs
  | .copy _ src => b src

def append (b : Buffers) (op : Op) : Buffers :=
  fun i => if i = dst op then b i ++ payload b op else b i

-- The uncapped trace prices every append, including intermediate sinks
-- and copies. It is independent of the capped sink's admission decisions.
def plain : List Op → Buffers → Buffers
  | [], b => b
  | op :: ops, b => plain ops (append b op)

def cost : List Op → Buffers → Nat
  | [], _ => 0
  | op :: ops, b => (payload b op).length + cost ops (append b op)

structure State where
  buffers : Buffers
  remaining : Nat
  overflowed : Bool

/-- reserve_optional and the conditional append together. A floor-only
    refusal does not set overflow. Comparing a mathematical sum with the
    remaining usize also rejects checked_add overflow. -/
def step (floor : Nat) (op : Op) (s : State) : State :=
  let n := (payload s.buffers op).length
  if n = 0 ∧ s.overflowed = true then s
  else if s.remaining < n then { s with overflowed := true }
  else if s.remaining < n + floor then s
  else ⟨append s.buffers op, s.remaining - n, s.overflowed⟩

def run (floor : Nat) : List Op → State → State
  | [], s => s
  | op :: ops, s => run floor ops (step floor op s)

def gate (s : State) (i : Nat) : Option Bytes :=
  if s.overflowed then none else some (s.buffers i)

theorem sticky (floor : Nat) (ops : List Op) (s : State) (bad : s.overflowed = true) :
    (run floor ops s).overflowed = true := by
  induction ops generalizing s with
  | nil => exact bad
  | cons op ops ih =>
    rw [run]
    apply ih
    simp only [step]
    split
    · exact bad
    · split
      · rfl
      · split <;> exact bad

variable {limit : Nat} {b : Buffers} {ops : List Op}

private theorem paid {op : Op} (fits : (payload b op).length ≤ limit) :
    step 0 op ⟨b, limit, false⟩ = ⟨append b op, limit - (payload b op).length, false⟩ := by
  simp [step, Nat.not_lt.mpr fits]

/-- Every buffer, including scratch buffers, agrees with uncapped execution.
    The remaining allowance accounts for every append across the trace. -/
theorem exact_debit (fits : cost ops b ≤ limit) :
    run 0 ops ⟨b, limit, false⟩ = ⟨plain ops b, limit - cost ops b, false⟩ := by
  induction ops generalizing b limit with
  | nil => rfl
  | cons op ops ih =>
    rw [cost] at fits
    have first : (payload b op).length ≤ limit := by omega
    have rest : cost ops (append b op) ≤ limit - (payload b op).length := by omega
    rw [run, paid first, ih rest, plain, cost, Nat.sub_sub]

theorem over_budget (short : limit < cost ops b) :
    (run 0 ops ⟨b, limit, false⟩).overflowed = true := by
  induction ops generalizing b limit with
  | nil => simp [cost] at short
  | cons op ops ih =>
    rw [cost] at short
    rw [run]
    by_cases first : (payload b op).length ≤ limit
    · rw [paid first]
      apply ih
      omega
    · apply sticky
      simp [step, Nat.lt_of_not_ge first]

theorem clear_iff (ops : List Op) (b : Buffers) (limit : Nat) :
    (run 0 ops ⟨b, limit, false⟩).overflowed = false ↔ cost ops b ≤ limit := by
  by_cases fits : cost ops b ≤ limit
  · simp [exact_debit fits, fits]
  · simp [over_budget (Nat.lt_of_not_ge fits), fits]

theorem publication (ops : List Op) (b : Buffers) (limit i : Nat) :
    gate (run 0 ops ⟨b, limit, false⟩) i =
      if cost ops b ≤ limit then some (plain ops b i) else none := by
  by_cases fits : cost ops b ≤ limit
  · simp [gate, exact_debit fits, fits]
  · simp [gate, over_budget (Nat.lt_of_not_ge fits), fits]

private def blank : Buffers := fun _ => []

theorem double_charge (xs : Bytes) :
    cost [.slice 1 xs, .copy 0 1] blank = xs.length + xs.length := by
  simp [cost, append, dst, payload, blank]

-- An oversized slice is skipped atomically. The next positive write can
-- still succeed. The resulting raw buffer is not even an output prefix.
private def retry : List Op := [.slice 0 [1, 2], .push 0 7]

theorem skipped_slice :
    let s := run 0 retry ⟨blank, 1, false⟩
    s.buffers 0 = [7] ∧ s.remaining = 0 ∧ s.overflowed = true ∧
    (plain retry blank 0).take (s.buffers 0).length ≠ s.buffers 0 ∧ gate s 0 = none := by
  decide

-- A section header fits, but its two-byte payload would touch the floor.
-- Testing overflow alone then exposes an incomplete section.
private def frame : List Op := [.push 0 11, .push 0 2, .slice 0 [170, 187]]

theorem floor_counterexample :
    let s := run 1 frame ⟨blank, 4, false⟩
    s.overflowed = false ∧ s.remaining = 2 ∧ gate s 0 = some [11, 2] ∧
    gate s 0 ≠ some (plain frame blank 0) := by
  decide

#print axioms sticky
#print axioms exact_debit
#print axioms over_budget
#print axioms clear_iff
#print axioms publication
#print axioms double_charge
#print axioms skipped_slice
#print axioms floor_counterexample

end CoreBytes.Codec.RustBudget
