import Std

/- An independently stated A64 comparison/select model. No claim is made
   about instruction fetch, memory, or the Python graph translation. -/
namespace Sequence

abbrev Word := BitVec 64

def carry (x y : Word) : Bool :=
  ((x.zeroExtend 65) + ((~~~y).zeroExtend 65) + 1).msb

def overflow (x y : Word) : Bool :=
  (x.msb != y.msb) && ((x - y).msb != x.msb)

def lt (x y : Word) : Bool := (x - y).msb != overflow x y

inductive Cond where
  | eq | ne | hs | lo | ge | lt | gt | le
  deriving Repr, DecidableEq

def archCond (c : Cond) (x y : Word) : Bool :=
  match c with
  | .eq => x == y
  | .ne => x != y
  | .hs => carry x y
  | .lo => !(carry x y)
  | .ge => !(lt x y)
  | .lt => lt x y
  | .gt => !(lt x y) && (x != y)
  | .le => lt x y || (x == y)

def simpleCond (c : Cond) (x y : Word) : Bool :=
  match c with
  | .eq => x == y
  | .ne => x != y
  | .hs => !(x.ult y)
  | .lo => x.ult y
  | .ge => !(x.slt y)
  | .lt => x.slt y
  | .gt => y.slt x
  | .le => !(y.slt x)

theorem condition_equivalence (c : Cond) (x y : Word) :
    archCond c x y = simpleCond c x y := by
  cases c <;> simp [archCond, simpleCond, lt, overflow, carry] <;> bv_decide

-- Register 31 reads as XZR; an uninitialized register is a refusal.
abbrev Registers := Nat → Option Word
structure State where
  regs : Registers
  flags : Option (Word × Word)

def initial (x y : Word) : State :=
  ⟨fun i => if i = 0 then some x else if i = 1 then some y else none, none⟩

def read (s : State) (r : Nat) : Option Word :=
  if r = 31 then some 0 else s.regs r

def writable (r : Nat) : Bool := r == 0 || (8 ≤ r && r ≤ 17)

def write (s : State) (r : Nat) (v : Word) : State :=
  { s with regs := fun i => if i = r then some v else s.regs i }

inductive Insn where
  | cmp (rn rm : Nat)
  | cmpImm (rn : Nat) (imm : Word)
  | movz (rd : Nat) (imm : BitVec 16)
  | select (rd rn rm : Nat) (cond : Cond) (increment : Bool)
  deriving Repr, DecidableEq

def step (test : Cond → Word → Word → Bool) (s : State) : Insn → Option State
  | .cmp rn rm => do
      let a ← read s rn
      let b ← read s rm
      if rn = 31 then none else some { s with flags := some (a, b) }
  | .cmpImm rn imm => do
      let a ← read s rn
      if rn = 31 then none else some { s with flags := some (a, imm) }
  | .movz rd imm =>
      if writable rd then some (write s rd (imm.zeroExtend 64)) else none
  | .select rd rn rm cond increment => do
      let a ← read s rn
      let b ← read s rm
      let (x, y) ← s.flags
      if writable rd then
        some (write s rd (if test cond x y then a else b + if increment then 1 else 0))
      else none

theorem step_equivalence (s : State) (i : Insn) :
    step archCond s i = step simpleCond s i := by
  have h : archCond = simpleCond := by
    funext c x y
    exact condition_equivalence c x y
  rw [h]

def execute (test : Cond → Word → Word → Bool) (s : State) : List Insn → Option State
  | [] => some s
  | i :: rest => (step test s i).bind (fun next => execute test next rest)

theorem sequence_equivalence (s : State) (program : List Insn) :
    execute archCond s program = execute simpleCond s program := by
  induction program generalizing s with
  | nil => rfl
  | cons i rest ih =>
    simp only [execute, step_equivalence]
    cases step simpleCond s i with
    | none => rfl
    | some next => exact ih next

-- A closed decoder for precisely the masks admitted by the Python validator.
-- none means refusal; some none is RET X30; some (some i) is an instruction.
def condition (n : Nat) : Option Cond :=
  match n with
  | 0 => some .eq | 1 => some .ne | 2 => some .hs | 3 => some .lo
  | 10 => some .ge | 11 => some .lt | 12 => some .gt | 13 => some .le
  | _ => none

def decode (word : Nat) : Option (Option Insn) := do
  if word >= 2^32 then none else
  if word = 0xd65f03c0 then some none else
  let rd := word % 32
  let rn := (word / 32) % 32
  let rm := (word / 65536) % 32
  if Nat.land word 0xffe0fc1f = 0xeb00001f then
    if rn = 31 then none else some (some (.cmp rn rm))
  else if Nat.land word 0xffc0001f = 0xf100001f then
    if rn = 31 then none else
      some (some (.cmpImm rn (BitVec.ofNat 64 ((word / 1024) % 4096))))
  else if Nat.land word 0xffe00000 = 0x52800000 then
    if writable rd then some (some (.movz rd (BitVec.ofNat 16 ((word / 32) % 65536)))) else none
  else if Nat.land word 0xffe00800 = 0x9a800000 then
    if writable rd then do
      let c ← condition ((word / 4096) % 16)
      some (some (.select rd rn rm c ((word / 1024) % 2 = 1)))
    else none
  else none

def decodeWords : List Nat → Option (List Insn)
  | [] => none
  | [last] => match decode last with
    | some none => some []
    | _ => none
  | first :: second :: rest => do
      let some i ← decode first | none
      let tail ← decodeWords (second :: rest)
      some (i :: tail)

-- A decoded RET observes X0. Invalid words and missing register/flag
-- producers have the same refusal outcome at the wrapper boundary.
def returned (test : Cond → Word → Word → Bool) (s : State) (words : List Nat) : Option Word := do
  let program ← decodeWords words
  let final ← execute test s program
  read final 0

theorem decoded_sequence_equivalence (s : State) (words : List Nat) :
    returned archCond s words = returned simpleCond s words := by
  unfold returned
  simp only [sequence_equivalence]

example : returned archCond (initial 0 0) [0xeb02001f, 0xd65f03c0] = none := by decide
example : returned archCond (initial 0 0) [0x9a810000, 0xd65f03c0] = none := by decide
example : decodeWords [0x52800001, 0xd65f03c0] = none := by decide

-- Clang may use an unsigned inner test. The outer signed test has
-- already selected 1 for every negative input.
theorem bucket (x : Word) :
    (if x.slt 10 = false then (if x.ult 20 then (2 : Word) else 3) else 1) =
    (if x.slt 10 then (1 : Word) else if x.slt 20 then 2 else 3) := by
  bv_decide

#print axioms condition_equivalence
#print axioms step_equivalence
#print axioms sequence_equivalence
#print axioms decoded_sequence_equivalence
#print axioms bucket
end Sequence
