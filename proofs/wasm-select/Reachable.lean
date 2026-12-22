import Std

/- The expression grammar is shared as a semantic input. Its encoding is
   checked against the actual bytes by the separate WasmSelect theorem. -/
namespace Reachable
abbrev W32 := BitVec 32
abbrev W64 := BitVec 64

inductive Value where
  | i32 (n : W32)
  | i64 (n : W64)

structure State where
  stack : List Value
  depth : W32
  x : W64
  y : W64
  tmp : W64

inductive Instr where
  | getGlobal | setGlobal | const32 (n : W32) | add32 | sub32 | gtU32
  | guard | getArg (second : Bool) | setTmp | getTmp | body
  deriving Repr, DecidableEq

-- The special guard is the exact if/call-6/unreachable/end block: on a
-- nonzero condition it cannot return normally; the proof excludes that path.
def step (body : W64 → W64 → W64) (s : State) : Instr → Option State
  | .getGlobal => some { s with stack := .i32 s.depth :: s.stack }
  | .setGlobal => match s.stack with
    | .i32 n :: rest => some { s with depth := n, stack := rest }
    | _ => none
  | .const32 n => some { s with stack := .i32 n :: s.stack }
  | .add32 => match s.stack with
    | .i32 b :: .i32 a :: rest => some { s with stack := .i32 (a + b) :: rest }
    | _ => none
  | .sub32 => match s.stack with
    | .i32 b :: .i32 a :: rest => some { s with stack := .i32 (a - b) :: rest }
    | _ => none
  | .gtU32 => match s.stack with
    | .i32 b :: .i32 a :: rest =>
        some { s with stack := .i32 (if b.ult a then 1 else 0) :: rest }
    | _ => none
  | .guard => match s.stack with
    | .i32 n :: rest => if n == 0 then some { s with stack := rest } else none
    | _ => none
  | .getArg false => some { s with stack := .i64 s.x :: s.stack }
  | .getArg true => some { s with stack := .i64 s.y :: s.stack }
  | .setTmp => match s.stack with
    | .i64 n :: rest => some { s with tmp := n, stack := rest }
    | _ => none
  | .getTmp => some { s with stack := .i64 s.tmp :: s.stack }
  | .body => some { s with stack := .i64 (body s.x s.y) :: s.stack }

def exec (body : W64 → W64 → W64) : List Instr → State → Option State
  | [], s => some s
  | i :: rest, s => (step body s i).bind (exec body rest)

def entry : List Instr := [.getGlobal, .const32 1, .add32, .setGlobal,
  .getGlobal, .const32 256, .gtU32, .guard]
def exit : List Instr := [.setTmp, .getGlobal, .const32 1, .sub32, .setGlobal, .getTmp]
def helper : List Instr := entry ++ [.body] ++ exit
def reset : List Instr := [.const32 0, .setGlobal, .getArg false, .getArg true]

-- Interprocedural rule for the one permitted call (index 7). The wrapper
-- passes exactly two i64 values and no extra stack entries to the helper.
def call7 (body : W64 → W64 → W64) (program : List Instr) (s : State) : Option State :=
  match s.stack with
  | [.i64 y, .i64 x] => do
      let final ← exec body program { s with stack := [], x := x, y := y }
      match final.stack with
      | [.i64 result] => some { s with depth := final.depth, stack := [.i64 result] }
      | _ => none
  | _ => none

def run (body : W64 → W64 → W64) (x y : W64) (incoming : W32) : Option State := do
  let wrapper ← exec body reset ⟨[], incoming, x, y, 0⟩
  call7 body helper wrapper

theorem reset_call_returns (body : W64 → W64 → W64) (x y : W64) (incoming : W32) :
    ∃ final, run body x y incoming = some final ∧
      final.depth = 0 ∧ final.stack = [.i64 (body x y)] := by
  refine ⟨⟨[.i64 (body x y)], 0, x, y, 0⟩, ?_, rfl, rfl⟩
  simp [run, exec, step, reset, call7, helper, entry, exit]

-- Closed byte decoder. Each admitted opcode and immediate is decoded
-- independently; all other operations and noncanonical encodings refuse.
def decodeInstr : List Nat → Option (Instr × List Nat)
  | 0x23 :: 0 :: rest => some (.getGlobal, rest)
  | 0x24 :: 0 :: rest => some (.setGlobal, rest)
  | 0x41 :: 0 :: rest => some (.const32 0, rest)
  | 0x41 :: 1 :: rest => some (.const32 1, rest)
  | 0x41 :: 0x80 :: 2 :: rest => some (.const32 256, rest)
  | 0x6a :: rest => some (.add32, rest)
  | 0x6b :: rest => some (.sub32, rest)
  | 0x4b :: rest => some (.gtU32, rest)
  | 0x04 :: 0x40 :: 0x41 :: 18 :: 0x10 :: 6 :: 0 :: 0x0b :: rest => some (.guard, rest)
  | 0x20 :: 0 :: rest => some (.getArg false, rest)
  | 0x20 :: 1 :: rest => some (.getArg true, rest)
  | 0x20 :: 2 :: rest => some (.getTmp, rest)
  | 0x21 :: 2 :: rest => some (.setTmp, rest)
  | _ => none

def decodeOps : Nat → List Nat → Option (List Instr)
  | _, [] => some []
  | 0, _ :: _ => none
  | fuel + 1, bytes => do
      let (op, rest) ← decodeInstr bytes
      let tail ← decodeOps fuel rest
      some (op :: tail)

def decodeWrapper (bytes : List Nat) : Option (List Instr) := do
  if bytes.length != 12 || bytes.take 1 != [0] || bytes.drop 9 != [0x10, 7, 0x0b] then none else
  let ops ← decodeOps 16 ((bytes.drop 1).take 8)
  if ops = reset then some ops else none

def decodeHelper (body bytes : List Nat) : Option (List Instr) := do
  if bytes.length != 24 + body.length + 12 || bytes.take 3 != [1, 1, 0x7e] then none else
  let pre ← decodeOps 32 ((bytes.drop 3).take 21)
  let post ← decodeOps 32 ((bytes.drop (24 + body.length)).take 11)
  if (bytes.drop 24).take body.length != body || bytes.drop (bytes.length - 1) != [0x0b]
      || pre != entry || post != exit then none else
    some (pre ++ [.body] ++ post)

-- Both decoded instruction lists are the programs actually passed to exec.
def runDecoded (body : W64 → W64 → W64) (x y : W64) (incoming : W32)
    (wrapper bytes expr : List Nat) : Option State := do
  let wrapperProgram ← decodeWrapper wrapper
  let helperProgram ← decodeHelper expr bytes
  let entered ← exec body wrapperProgram ⟨[], incoming, x, y, 0⟩
  call7 body helperProgram entered

theorem decoded_reset_call_returns (body : W64 → W64 → W64) (x y : W64) (incoming : W32)
    (wrapper bytes expr : List Nat)
    (h1 : decodeWrapper wrapper = some reset)
    (h2 : decodeHelper expr bytes = some helper) :
    ∃ final, runDecoded body x y incoming wrapper bytes expr = some final ∧
      final.depth = 0 ∧ final.stack = [.i64 (body x y)] := by
  unfold runDecoded
  rw [h1, h2]
  simpa [run] using reset_call_returns body x y incoming

#print axioms reset_call_returns
#print axioms decoded_reset_call_returns
end Reachable
