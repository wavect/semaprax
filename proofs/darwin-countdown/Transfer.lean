import Std

/-! A64 recursive-call path. The semantics here are the stated, reviewed A64
subset, not a proof against an external architectural model. A refused branch
is outside this straight-line path. All words are fetched from the supplied
list; no Python-decoded instruction enters the theorem. -/
namespace Transfer

inductive Op where
  | incDepth | storeDepth | negativeGuard | zeroGuard | saveArg
  | decrement | clearSlot | outPointer | context | call (imm : Nat)
  deriving Repr, DecidableEq

def decode (word : Nat) : Option Op :=
  if word = 0x11000508 then some .incDepth
  else if word = 0xb9005288 then some .storeDepth
  else if word = 0xb7f80401 then some .negativeGuard
  else if word = 0xb40006a1 then some .zeroGuard
  else if word = 0xaa0103f6 then some .saveArg
  else if word = 0xd1000421 then some .decrement
  else if word = 0xf9000fff then some .clearSlot
  else if word = 0x910063e2 then some .outPointer
  else if word = 0xaa1403e0 then some .context
  else if word / 2^26 = 37 then some (.call (word % 2^26))
  else none

structure State where
  pc : Nat
  x0 : Nat
  x1 : Nat
  x2 : Nat
  x20 : Nat
  x22 : Nat
  sp : Nat
  w8 : Nat
  depth : Nat
  slot : Nat
  lr : Nat
  deriving Repr

def advance (s : State) : State := { s with pc := s.pc + 4 }

def step (op : Op) (s : State) : Option State :=
  match op with
  | .incDepth => some { advance s with w8 := (s.w8 + 1) % 2^32 }
  | .storeDepth => some { advance s with depth := s.w8 }
  | .negativeGuard => if s.x1 < 2^63 then some (advance s) else none
  | .zeroGuard => if s.x1 ≠ 0 then some (advance s) else none
  | .saveArg => some { advance s with x22 := s.x1 }
  | .decrement => some { advance s with x1 := if s.x1 = 0 then 18446744073709551615 else s.x1 - 1 }
  | .clearSlot => some { advance s with slot := 0 }
  | .outPointer => some { advance s with x2 := (s.sp + 24) % 2^64 }
  | .context => some { advance s with x0 := s.x20 }
  | .call imm =>
      if imm < 2^25 then some { s with pc := s.pc + 4 * imm, lr := s.pc + 4 }
      else some { s with pc := s.pc - 4 * (2^26 - imm), lr := s.pc + 4 }

def execute : List Nat → State → Option State
  | [], s => some s
  | w :: ws, s => do
      let op ← decode w
      let next ← step op s
      execute ws next

def words : List Nat :=
  [0x11000508, 0xb9005288, 0xb7f80401, 0xb40006a1, 0xaa0103f6,
   0xd1000421, 0xf9000fff, 0x910063e2, 0xaa1403e0, 0x97ffffca]

theorem d0 : decode 0x11000508 = some .incDepth := by decide
theorem d1 : decode 0xb9005288 = some .storeDepth := by decide
theorem d2 : decode 0xb7f80401 = some .negativeGuard := by decide
theorem d3 : decode 0xb40006a1 = some .zeroGuard := by decide
theorem d4 : decode 0xaa0103f6 = some .saveArg := by decide
theorem d5 : decode 0xd1000421 = some .decrement := by decide
theorem d6 : decode 0xf9000fff = some .clearSlot := by decide
theorem d7 : decode 0x910063e2 = some .outPointer := by decide
theorem d8 : decode 0xaa1403e0 = some .context := by decide
theorem d9 : decode 0x97ffffca = some (.call 0x3ffffca) := by decide

/-- The actual fetched words transfer a positive signed argument to the
recursive entry. PC, register, stack-slot and depth facts are universal. -/
theorem transfer (s : State) (helper : Nat)
    (pc : s.pc = helper + 0xb4)
    (argPos : 0 < s.x1) (argBound : s.x1 < 2^63)
    (depthBound : s.w8 < 256) (stackBound : s.sp + 24 < 2^64) :
    ∃ t, execute words s = some t ∧ t.pc = helper ∧ t.lr = helper + 0xdc ∧
      t.x1 = s.x1 - 1 ∧ t.x22 = s.x1 ∧ t.x0 = s.x20 ∧
      t.x2 = s.sp + 24 ∧ t.slot = 0 ∧ t.depth = s.w8 + 1 ∧
      t.sp = s.sp ∧ t.x20 = s.x20 := by
  have hw : s.w8 + 1 < 2^32 := by omega
  have hp : s.x1 ≠ 0 := by omega
  simp only [words, execute, d0, d1, d2, d3, d4, d5, d6, d7, d8, d9,
    step, advance]
  simp only [argBound, hp, ite_true, ite_false, Nat.mod_eq_of_lt hw,
    Nat.mod_eq_of_lt stackBound]
  have harg : s.x1 < 9223372036854775808 := argBound
  have hstack : s.sp + 24 < 18446744073709551616 := stackBound
  simp [pc, harg, hp, Nat.mod_eq_of_lt hstack]

/-- The first three actual words reach the zero guard with an admitted frame. -/
theorem zeroPrefix (s : State) (helper : Nat)
    (pc : s.pc = helper + 0xb4) (x : s.x1 = 0) (depthBound : s.w8 < 256) :
    ∃ t, execute (words.take 3) s = some t ∧ t.pc = helper + 0xc0 ∧
      t.x1 = 0 ∧ t.depth = s.w8 + 1 ∧ t.w8 = s.w8 + 1 := by
  have hw : s.w8 + 1 < 2^32 := by omega
  simp [words, execute, d0, d1, d2, step, advance, pc, x, Nat.mod_eq_of_lt hw]

#print axioms zeroPrefix
#print axioms transfer
end Transfer
