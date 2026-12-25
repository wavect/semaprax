/- The operand at the head is the next pop. Only the ABI imports are
   modeled as host operations. The frame guard is ordinary instruction
   execution, including the unreachable following the throwing import. -/
namespace CoreBytes

structure Event where
  slot : Nat
  args : List Int
  result : Option Int
  deriving Repr, DecidableEq

inductive Status where
  | returned (n : Int)
  | arithmetic (code : Nat)
  | contract (clause : Nat)
  | depthLimit
  | trap
  deriving Repr, DecidableEq

structure Observation where
  status : Status
  depth : Nat
  events : List Event
  deriving Repr, DecidableEq

structure State where
  locals : List Word
  stack : List Word
  depth : BitVec 32
  -- Reverse order permits constant-time insertion at an import.
  history : List Event
  deriving Repr, DecidableEq

inductive Flow where
  | next (s : State)
  | stop (o : Observation)
  deriving Repr, DecidableEq

abbrev Runner := List Op → State → Option Flow

def laneOf : Word → Nat
  | .i32 _ => 127
  | .i64 _ => 126

private def zero : Nat → Option Word
  | 127 => some (.i32 0)
  | 126 => some (.i64 0)
  | _ => none

def finish (s : State) (status : Status) : Observation :=
  ⟨status, s.depth.toNat, s.history.reverse⟩

private def arithmetic (slot : Nat) (s : State) : Option Flow := do
  let k := if slot == 5 then 1 else 2
  let args ← (s.stack.take k).reverse.mapM fun w =>
    match w with
    | .i64 v => some v
    | _ => none
  let result ← imported slot args
  let event : Event := ⟨slot, args.map BitVec.toInt, result.toOption.map BitVec.toInt⟩
  let next := { s with history := event :: s.history }
  match result with
  | .ok value => return .next { next with stack := .i64 value :: s.stack.drop k }
  | .error c => return .stop (finish next (.arithmetic c))

def invoke (m : Image) (run : Runner) (index : Nat) (s : State) : Option Flow := do
  if index < 6 then return ← arithmetic index s
  if index == 6 then
    let .i32 code :: _ := s.stack | none
    -- One import refuses a call that is too deep and reports a false clause.
    let status : Status ← if code = 18 then some .depthLimit
      else if code = 1 ∨ code = 2 then some (.contract code.toNat) else none
    let next := { s with history := ⟨6, [code.toNat], none⟩ :: s.history }
    return .stop (finish next status)
  let f ← m.funcs[index - 7]?
  let args := (s.stack.take f.params.length).reverse
  guard (args.map laneOf = f.params)
  let slots ← f.locals.mapM zero
  let result ← run f.code ⟨args ++ slots, [], s.depth, s.history⟩
  match result with
  | .stop o => return .stop o
  | .next frame =>
    let [v] := frame.stack | none
    guard (laneOf v = f.ret)
    return .next ⟨s.locals, v :: s.stack.drop f.params.length, frame.depth, frame.history⟩

-- The closed profile has only zero-input if blocks. Below the block
-- boundary the caller's stack is inaccessible until the result is joined.
def branch (run : Runner) (result : Option Nat) (yes no : List Op) (s : State) :
    Option Flow := do
  let .i32 test :: rest := s.stack | none
  let inner ← run (if test == 0 then no else yes) { s with stack := [] }
  match inner with
  | .stop o => return .stop o
  | .next frame =>
    guard (frame.stack.map laneOf = result.toList)
    return .next { frame with stack := frame.stack ++ rest }

/-- Division traps on a zero divisor. The quotient also traps on the minimum
    by -1, whose remainder is 0. -/
def divide (quotient : Bool) (s : State) : Option Flow :=
  match s.stack with
  | .i64 b :: .i64 a :: rest =>
    if b = 0 ∨ (quotient = true ∧ a = BitVec.intMin 64 ∧ b = -1) then
      some (.stop (finish s .trap))
    else
      some (.next { s with stack := .i64 (if quotient then a.sdiv b else a.srem b) :: rest })
  | _ => none

/-- Instructions without an operand in the code. -/
def scalar (op : Nat) (s : State) : Option Flow :=
  match op with
  | 0 => some (.stop (finish s .trap))
  | 0x7f => divide true s
  | 0x81 => divide false s
  | op => do
    let stack ← numeric op s.stack
    return .next { s with stack }

def step (m : Image) (run : Runner) (s : State) : Op → Option Flow
  | .c32 x => some (.next { s with stack := .i32 (BitVec.ofInt 32 x) :: s.stack })
  | .c64 x => some (.next { s with stack := .i64 (BitVec.ofInt 64 x) :: s.stack })
  | .globalGet => some (.next { s with stack := .i32 s.depth :: s.stack })
  | .globalSet => do
    let .i32 v :: rest := s.stack | none
    return .next { s with depth := v, stack := rest }
  | .get index => do
    let v ← s.locals[index]?
    return .next { s with stack := v :: s.stack }
  | .setLocal index => do
    let v :: rest := s.stack | none
    let old ← s.locals[index]?
    guard (laneOf old = laneOf v)
    return .next { s with locals := s.locals.set index v, stack := rest }
  | .tee index => do
    let v :: _ := s.stack | none
    let old ← s.locals[index]?
    guard (laneOf old = laneOf v)
    return .next { s with locals := s.locals.set index v }
  | .call index => invoke m run index s
  | .branch ty yes no => branch run ty yes no s
  | .simple op => scalar op s

def advance (m : Image) (run : Runner) : Option Flow → Op → Option Flow
  | none, _ => none
  | some (.stop o), _ => some (.stop o)
  | some (.next s), op => step m run s op

-- Fuel bounds nested control and call frames, not the depth global.
-- None covers malformed operands and unavailable proof fuel only.
def execute (m : Image) (fuel : Nat) (ops : List Op) (s : State) : Option Flow :=
  match fuel with
  | 0 => none
  | n+1 => ops.foldl (advance m (execute m n)) (some (.next s))

def entryCode (m : Image) : Option (List Op) := do
  guard (m.entry ≥ 7)
  let f ← m.funcs[m.entry - 7]?
  guard (f.params.isEmpty && f.locals.isEmpty && f.ret == 126)
  return f.code

def publish : Flow → Option Observation
  | .stop o => some o
  | .next s => do
    let [.i64 v] := s.stack | none
    return finish s (.returned v.toInt)

def runExport (m : Image) (fuel : Nat) (depth : BitVec 32) : Option Observation := do
  let ops ← entryCode m
  let result ← execute m fuel ops ⟨[], [], depth, []⟩
  publish result

example : execute ⟨[], 0⟩ 4 [.simple 0] ⟨[], [], 0, []⟩ =
    some (.stop ⟨.trap, 0, []⟩) := by decide
example : execute ⟨[], 0⟩ 4 [.c32 2, .call 6, .simple 0] ⟨[], [], 3, []⟩ =
    some (.stop ⟨.contract 2, 3, [⟨6,[2],none⟩]⟩) := by decide
example : execute ⟨[], 0⟩ 4 [.c32 3, .call 6, .simple 0] ⟨[], [], 3, []⟩ = none := by decide
example : execute ⟨[], 0⟩ 4 [.c32 1, .call 5] ⟨[], [], 0, []⟩ = none := by decide
example : execute ⟨[], 0⟩ 4 [.c64 7, .c64 0, .call 3, .simple 0] ⟨[], [], 2, []⟩ =
    some (.stop ⟨.arithmetic 4, 2, [⟨3,[7,0],none⟩]⟩) := by decide
example : execute ⟨[], 0⟩ 4 [.c64 (-7), .c64 2, .simple 0x7f] ⟨[], [], 0, []⟩ =
    some (.next ⟨[], [.i64 (-3)], 0, []⟩) := by decide
example : execute ⟨[], 0⟩ 4 [.c64 (-7), .c64 2, .simple 0x81] ⟨[], [], 0, []⟩ =
    some (.next ⟨[], [.i64 (-1)], 0, []⟩) := by decide
example : execute ⟨[], 0⟩ 4 [.c64 7, .c64 0, .simple 0x81] ⟨[], [], 0, []⟩ =
    some (.stop ⟨.trap, 0, []⟩) := by decide
example : execute ⟨[], 0⟩ 4 [.c64 (-9223372036854775808), .c64 (-1), .simple 0x7f]
    ⟨[], [], 0, []⟩ = some (.stop ⟨.trap, 0, []⟩) := by decide
example : execute ⟨[], 0⟩ 4 [.c64 (-9223372036854775808), .c64 (-1), .simple 0x81]
    ⟨[], [], 0, []⟩ = some (.next ⟨[], [.i64 0], 0, []⟩) := by decide
example : execute ⟨[], 0⟩ 4 [.c64 7, .tee 0] ⟨[.i64 1], [], 0, []⟩ =
    some (.next ⟨[.i64 7], [.i64 7], 0, []⟩) := by decide
example : execute ⟨[], 0⟩ 4 [.c64 7, .tee 0] ⟨[.i32 1], [], 0, []⟩ = none := by decide
example : execute ⟨[], 0⟩ 4 [.c64 7, .c64 2, .call 1] ⟨[], [], 2, []⟩ =
    some (.next ⟨[], [.i64 5], 2, [⟨1,[7,2],some 5⟩]⟩) := by decide
end CoreBytes
