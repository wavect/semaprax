-- Narrow validation for app.t.shifted. Driver prepends only a numeric byte list.
-- A closed block language keeps the trusted Wasm fragment small. Each block
-- consumes and leaves an empty operand stack except the final local.get.
namespace Shifted

inductive Outcome where
  | returned (value : Int)
  | contract (code : Nat)
  | arithmetic
  deriving DecidableEq

def fits (x : Int) : Prop := -9223372036854775808 ≤ x ∧ x ≤ 9223372036854775807
instance (x : Int) : Decidable (fits x) := by unfold fits; infer_instance

-- Reference meaning of the independently pinned checked scalar fixture.
def source (a b : Int) : Outcome :=
  if 0 ≤ a ∧ a ≤ 1000 ∧ 0 ≤ b ∧ b ≤ 1000 then
    if fits (a+b) then
      if a+b ≥ a then .returned (a+b) else .contract 2
    else .arithmetic
  else .contract 1

inductive Block where
  | lower (slot : Nat)
  | upper (slot : Nat)
  | add
  | copy
  | post

-- if (eqz comparison) { env.spx_contract_fail(code); unreachable }
def reject (code : Nat) : List Nat := [69,4,64,65,code,16,6,0,11]

def encode : Block → List Nat
  | .lower i => [32,i,66,0,89] ++ reject 1      -- i64.ge_s
  | .upper i => [32,i,66,232,7,87] ++ reject 1 -- i64.le_s 1000
  | .add => [32,0,32,1,16,0,33,3]             -- call env.spx_add
  | .copy => [32,3,33,2]
  | .post => [32,2,32,0,89] ++ reject 2

def program : List Block := [.lower 0, .upper 0, .lower 1, .upper 1, .add, .copy, .post]

-- Wrapper 9 resets global 0 to zero, forwards the two parameters and calls
-- 7. The prologue increments once and tests unsigned depth > 256. There
-- are no internal calls in 7. Assume non-reentrant, synchronous host imports.
def enter : List Nat := [35,0,65,1,106,36,0,35,0,65,128,2,75,4,64,65,18,16,6,0,11]
def leave : List Nat := [35,0,65,1,107,36,0]
def code : List Nat :=
  [3,120,2,1,126,1,126] ++ enter ++ program.flatMap encode ++ leave ++ [32,2,11] ++
  [38,1,1,126] ++ enter ++ [66,0,33,0] ++ leave ++ [32,0,11] ++
  [12,0,65,0,36,0,32,0,32,1,16,7,11]

def run (a b t r : Int) : List Block → Outcome
  | [] => .returned r
  | .lower i :: rest => if (if i = 0 then a else b) ≥ 0 then run a b t r rest else .contract 1
  | .upper i :: rest => if (if i = 0 then a else b) ≤ 1000 then run a b t r rest else .contract 1
  | .add :: rest => if fits (a+b) then run a b (a+b) r rest else .arithmetic
  | .copy :: rest => run a b t t rest
  | .post :: rest => if r ≥ a then run a b t r rest else .contract 2

-- The only accepted code section is the encoding above. No digest or
-- evaluation oracle can replace equality of its bytes in the kernel.
def execute (bytes : List Nat) (a b : Int) : Option Outcome :=
  if bytes = code then some (run a b 0 0 program) else none

theorem exactCode : submitted = code := by rfl

theorem refinement (a b : Int) (_ha : fits a) (_hb : fits b) :
    execute submitted a b = some (source a b) := by
  rw [exactCode]
  simp [execute, program, run, source, fits]
  split <;> simp_all <;> repeat' first | omega | split <;> simp_all

theorem disposition (a b : Int) (ha : fits a) (hb : fits b) :
    execute submitted a b =
      some (if 0 ≤ a ∧ a ≤ 1000 ∧ 0 ≤ b ∧ b ≤ 1000 then .returned (a+b) else .contract 1) := by
  rw [refinement a b ha hb]
  unfold source fits
  split
  · have h : fits (a+b) := by unfold fits; omega
    have ge : a+b ≥ a := by omega
    simp [fits] at h
    simp [h.1, h.2, ge]
  · rfl

theorem success : execute submitted 1 2 = some (.returned 3) := by
  rw [refinement] <;> decide

theorem failure : execute submitted (-1) 2 = some (.contract 1) := by
  rw [refinement] <;> decide

#print axioms exactCode
#print axioms refinement
#print axioms disposition
#print axioms success
#print axioms failure
end Shifted
