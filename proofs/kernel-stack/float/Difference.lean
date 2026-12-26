/-
  A closed, standalone witness for one source and one memory-free Wasm file.
  It is not part of certificate.py. This proof assumes the f64 subtraction
  operation supplied by the engine. It does not implement IEEE arithmetic.
-/
namespace F64Difference

abbrev Bits := BitVec 64
abbrev Depth := BitVec 32
abbrev Bytes := List Nat

/-- The selected result bits for the one f64.sub in this invocation. -/
structure Engine where
  sub : Bits → Bits → Bits

/-- This witness accepts only this complete canonical source spelling. -/
def source : String :=
  "module test.floatdiff;\n\n@id(\"app.diff\")\nfn diff(x: f64, y: f64) -> f64\n" ++
  "{\n    x - y\n}\n\n@id(\"main\")\nfn main() -> i64\n{\n    0\n}\n"

def meaning (e : Engine) (x y : Bits) : Bits := e.sub x y

-- Every vector length and section size in this file fits in one unsigned
-- LEB byte. Only the constant 256 needs a two-byte signed immediate.
private def vec (xs : Bytes) : Bytes := xs.length :: xs
private def ascii (s : String) : Bytes := s.toList.map Char.toNat
private def frameSection (i : Nat) (xs : Bytes) : Bytes := i :: vec xs
private def sig (args result : Bytes) : Bytes := 0x60 :: (vec args ++ vec result)
private def host (field : String) (index : Nat) : Bytes :=
  vec (ascii "env") ++ vec (ascii field) ++ [0, index]

private def header (floatLane target : Nat) : Bytes :=
  [0,97,115,109,1,0,0,0] ++
  frameSection 1 ([5] ++ sig [126,126] [126] ++ sig [126] [126] ++ sig [127] [] ++
    sig [floatLane,floatLane] [floatLane] ++ sig [] [126]) ++
  frameSection 2 ([7] ++ host "spx_add" 0 ++ host "spx_sub" 0 ++ host "spx_mul" 0 ++
    host "spx_div" 0 ++ host "spx_rem" 0 ++ host "spx_neg" 1 ++ host "spx_contract_fail" 2) ++
  -- diff and the wrapper have type 3, main has type 4. The only global
  -- is the mutable i32 depth. The only export names function 9.
  frameSection 3 [3,3,4,3] ++ frameSection 6 [1,127,1,0x41,0,0x0b] ++
  frameSection 7 ([1] ++ vec (ascii "spx_scalar_6170702e64696666") ++ [0,target])

private def enter : Bytes :=
  [0x23,0,0x41,1,0x6a,0x24,0, 0x23,0,0x41,0x80,2,0x4b,
   0x04,0x40,0x41,18,0x10,6,0,0x0b]
private def leave : Bytes := [0x23,0,0x41,1,0x6b,0x24,0]
private def worker (lhs rhs op : Nat) : Bytes :=
  [1,1,124] ++ enter ++ [0x20,lhs,0x20,rhs,op,0x21,2] ++ leave ++ [0x20,2,0x0b]
private def mainBody : Bytes :=
  [1,1,126] ++ enter ++ [0x42,0,0x21,0] ++ leave ++ [0x20,0,0x0b]
private def door (reset call : Nat) : Bytes :=
  [0,0x41,reset,0x24,0,0x20,0,0x20,1,0x10,call,0x0b]

private def image (lane target lhs rhs op reset call : Nat) : Bytes :=
  header lane target ++ frameSection 10
    ([3] ++ vec (worker lhs rhs op) ++ vec mainBody ++ vec (door reset call))

private def expected : Bytes := image 124 9 0 1 0xa1 0 7

def accepts (text : String) (raw : Bytes) : Bool :=
  decide (text = source) && decide (raw = expected)

inductive Word where
  | i (x : Depth)
  | f (x : Bits)

structure State where
  locals : List Bits
  stack : List Word
  depth : Depth
  -- Global writes, most recent first.
  writes : List Depth

abbrev Call := Bits → Bits → Depth → List Depth → Option State

/-- A partial interpreter of the actual instruction bytes. Only the false
    edge of the exact depth guard is supported. Thus a successful execution
    must establish that it never called the host or reached unreachable. -/
private def walk (e : Engine) (call : Call) : Bytes → State → Option State
  | [0x0b], s => some s
  | 0x20 :: j :: code, s => do
    let x ← s.locals[j]?
    walk e call code { s with stack := .f x :: s.stack }
  | 0x21 :: 2 :: code, s => do
    let .f x :: tail := s.stack | none
    guard (s.locals.length == 3)
    walk e call code { s with locals := s.locals.set 2 x, stack := tail }
  | 0x23 :: 0 :: code, s =>
    walk e call code { s with stack := .i s.depth :: s.stack }
  | 0x24 :: 0 :: code, s => do
    let .i d :: tail := s.stack | none
    walk e call code { s with depth := d, writes := d :: s.writes, stack := tail }
  | 0x41 :: 0 :: code, s => walk e call code { s with stack := .i 0 :: s.stack }
  | 0x41 :: 1 :: code, s => walk e call code { s with stack := .i 1 :: s.stack }
  | 0x41 :: 0x80 :: 2 :: code, s => walk e call code { s with stack := .i 256 :: s.stack }
  | 0x6a :: code, s => do
    let .i y :: .i x :: tail := s.stack | none
    walk e call code { s with stack := .i (x + y) :: tail }
  | 0x6b :: code, s => do
    let .i y :: .i x :: tail := s.stack | none
    walk e call code { s with stack := .i (x - y) :: tail }
  | 0x4b :: code, s => do
    let .i y :: .i x :: tail := s.stack | none
    walk e call code { s with stack := .i (if x.toNat > y.toNat then 1 else 0) :: tail }
  | 0x04 :: 0x40 :: 0x41 :: 18 :: 0x10 :: 6 :: 0 :: 0x0b :: code, s => do
    let .i flag :: tail := s.stack | none
    guard (flag == 0)
    walk e call code { s with stack := tail }
  | 0xa1 :: code, s => do
    let .f y :: .f x :: tail := s.stack | none
    walk e call code { s with stack := .f (e.sub x y) :: tail }
  | 0x10 :: 7 :: code, s => do
    let .f y :: .f x :: tail := s.stack | none
    let back ← call x y s.depth s.writes
    let [.f z] := back.stack | none
    walk e call code { s with stack := .f z :: tail, depth := back.depth, writes := back.writes }
  | _, _ => none
termination_by structural code => code

structure Answer where
  bits : Bits
  depth : Depth
  writes : List Depth

/-- With this exact header and all three framed bodies, the worker's first
    instruction is at 201 after its one f64 local and the wrapper's at 280
    after zero local groups. These offsets are used only on the checked file. -/
def run (e : Engine) (raw : Bytes) (x y : Bits) (prior : Depth) : Option Answer := do
  let body := (raw.drop 201).take 38
  let wrapper := raw.drop 280
  let invoke : Call := fun a b d log =>
    walk e (fun _ _ _ _ => none) body ⟨[a,b,0], [], d, log⟩
  let s ← walk e invoke wrapper ⟨[x,y], [], prior, []⟩
  let [.f z] := s.stack | none
  return ⟨z, s.depth, s.writes⟩

set_option maxRecDepth 8192
set_option maxHeartbeats 3000000

-- Separate the closed checks of the section offsets from the open
-- computation on arbitrary operand bits and initial depth.
private def instructions : Bytes :=
  [0x23,0,0x41,1,0x6a,0x24,0,0x23,0,0x41,0x80,2,0x4b,0x04,0x40,0x41,
   18,0x10,6,0,0x0b,0x20,0,0x20,1,0xa1,0x21,2,0x23,0,0x41,1,
   0x6b,0x24,0,0x20,2,0x0b]

private theorem worker_slice : (expected.drop 201).take 38 = instructions := by decide +kernel
private theorem wrapper_slice : expected.drop 280 =
    [0x41,0,0x24,0,0x20,0,0x20,1,0x10,7,0x0b] := by decide +kernel

private theorem worker_result (e : Engine) (x y : Bits) :
    walk e (fun _ _ _ _ => none) instructions ⟨[x,y,0], [], 0, [0]⟩ =
      some ⟨[x,y,e.sub x y], [.f (e.sub x y)], 0, [0,1,0]⟩ := by
  rfl

theorem agrees {text : String} {raw : Bytes} (checked : accepts text raw = true)
    (e : Engine) (x y : Bits) (prior : Depth) :
    text = source ∧ run e raw x y prior = some ⟨meaning e x y, 0, [0,1,0]⟩ := by
  simp only [accepts, Bool.and_eq_true, decide_eq_true_eq] at checked
  obtain ⟨spelled, rfl⟩ := checked
  refine ⟨spelled, ?_⟩
  simp only [run, worker_slice, wrapper_slice]
  simp [walk, worker_result, meaning]

/-- Explicitly transfer a separately supplied engine specification. For
    example, it can require exact finite bits or the allowed set of NaNs.
    The proof of the engine specification remains a premise. -/
theorem conditional {text : String} {raw : Bytes} (checked : accepts text raw = true)
    (e : Engine) (spec : Bits → Bits → Bits → Prop)
    (engine : ∀ a b, spec a b (e.sub a b)) (x y : Bits) (prior : Depth) :
    ∃ z, spec x y z ∧ run e raw x y prior = some ⟨z, 0, [0,1,0]⟩ :=
  ⟨_, engine x y, (agrees checked e x y prior).2⟩

-- Captured from 1339664d64dd40893f6596de3a5f2ce5b24d347b.
def sample : Bytes := [
  0,97,115,109,1,0,0,0,1,26,5,96,2,126,126,1,
  126,96,1,126,1,126,96,1,127,0,96,2,124,124,1,124,
  96,0,1,126,2,109,7,3,101,110,118,7,115,112,120,95,
  97,100,100,0,0,3,101,110,118,7,115,112,120,95,115,117,
  98,0,0,3,101,110,118,7,115,112,120,95,109,117,108,0,
  0,3,101,110,118,7,115,112,120,95,100,105,118,0,0,3,
  101,110,118,7,115,112,120,95,114,101,109,0,0,3,101,110,
  118,7,115,112,120,95,110,101,103,0,1,3,101,110,118,17,
  115,112,120,95,99,111,110,116,114,97,99,116,95,102,97,105,
  108,0,2,3,4,3,3,4,3,6,6,1,127,1,65,0,
  11,7,31,1,27,115,112,120,95,115,99,97,108,97,114,95,
  54,49,55,48,55,48,50,101,54,52,54,57,54,54,54,54,
  0,9,10,95,3,41,1,1,124,35,0,65,1,106,36,0,
  35,0,65,128,2,75,4,64,65,18,16,6,0,11,32,0,
  32,1,161,33,2,35,0,65,1,107,36,0,32,2,11,38,
  1,1,126,35,0,65,1,106,36,0,35,0,65,128,2,75,
  4,64,65,18,16,6,0,11,66,0,33,0,35,0,65,1,
  107,36,0,32,0,11,12,0,65,0,36,0,32,0,32,1,
  16,7,11]

def sampleText : String := "module test.floatdiff;\n\n@id(\"app.diff\")\nfn diff(x: f64, y: f64) -> f64\n{\n    x - y\n}\n\n@id(\"main\")\nfn main() -> i64\n{\n    0\n}\n"

theorem captured : accepts sampleText sample = true := by decide +kernel

theorem captured_run (e : Engine) (x y : Bits) (prior : Depth) :
    run e sample x y prior = some ⟨e.sub x y, 0, [0,1,0]⟩ :=
  (agrees captured e x y prior).2

-- No digest is consulted. Each altered file must fail the byte check.
example : accepts sampleText (sample.set 226 0xa0) = false := by decide +kernel
example : accepts sampleText ((sample.set 223 1).set 225 0) = false := by decide +kernel
example : accepts sampleText (image 125 9 0 1 0xa1 0 7) = false := by decide +kernel
example : accepts sampleText (image 124 8 0 1 0xa1 0 7) = false := by decide +kernel
example : accepts sampleText (image 124 9 0 1 0xa1 1 7) = false := by decide +kernel
example : accepts sampleText (image 124 9 0 1 0xa1 0 8) = false := by decide +kernel
example : accepts (sampleText ++ " ") sample = false := by decide +kernel

#print axioms agrees
#print axioms conditional
#print axioms captured
#print axioms captured_run
end F64Difference
