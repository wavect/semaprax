/-
  A small interpreter of the actual instruction bytes of one pure
  binary f64 operation and its scalar wrapper. The engine is an explicit parameter.
  Only checked code slices reach this machine in the export theorem.
-/
namespace F64Difference

abbrev Bits := BitVec 64
abbrev Depth := BitVec 32
abbrev Bytes := List Nat

/-- The selected result bits for each possible instruction. The checked
    worker executes just one. No IEEE or NaN policy is assumed here. -/
structure Engine where
  add : Bits → Bits → Bits
  sub : Bits → Bits → Bits
  mul : Bits → Bits → Bits
  div : Bits → Bits → Bits

inductive Op where
  | add | sub | mul | div

def Op.opcode : Op → Nat
  | .add => 0xa0
  | .sub => 0xa1
  | .mul => 0xa2
  | .div => 0xa3

def Op.result (op : Op) (e : Engine) : Bits → Bits → Bits :=
  match op with
  | .add => e.add
  | .sub => e.sub
  | .mul => e.mul
  | .div => e.div

private def ascii (s : String) : Bytes := s.toList.map Char.toNat

private def enter : Bytes :=
  [0x23,0,0x41,1,0x6a,0x24,0, 0x23,0,0x41,0x80,2,0x4b,
   0x04,0x40,0x41,18,0x10,6,0,0x0b]
private def leave : Bytes := [0x23,0,0x41,1,0x6b,0x24,0]

inductive Word where
  | i (x : Depth)
  | f (x : Bits)

structure State where
  locals : List Bits
  stack : List Word
  depth : Depth
  -- Global writes, most recent first.
  writes : List Depth

abbrev Call := Nat → Bits → Bits → Depth → List Depth → Option State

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
  | 0xa0 :: code, s => do
    let .f y :: .f x :: tail := s.stack | none
    walk e call code { s with stack := .f (e.add x y) :: tail }
  | 0xa1 :: code, s => do
    let .f y :: .f x :: tail := s.stack | none
    walk e call code { s with stack := .f (e.sub x y) :: tail }
  | 0xa2 :: code, s => do
    let .f y :: .f x :: tail := s.stack | none
    walk e call code { s with stack := .f (e.mul x y) :: tail }
  | 0xa3 :: code, s => do
    let .f y :: .f x :: tail := s.stack | none
    walk e call code { s with stack := .f (e.div x y) :: tail }
  | 0x10 :: index :: code, s => do
    let .f y :: .f x :: tail := s.stack | none
    let back ← call index x y s.depth s.writes
    let [.f z] := back.stack | none
    walk e call code { s with stack := .f z :: tail, depth := back.depth, writes := back.writes }
  | _, _ => none
termination_by structural code => code

structure Answer where
  bits : Bits
  depth : Depth
  writes : List Depth

private def instructions : Bytes :=
  [0x23,0,0x41,1,0x6a,0x24,0,0x23,0,0x41,0x80,2,0x4b,0x04,0x40,0x41,
   18,0x10,6,0,0x0b,0x20,0,0x20,1,0xa1,0x21,2,0x23,0,0x41,1,
   0x6b,0x24,0,0x20,2,0x0b]

private theorem worker_result (e : Engine) (x y : Bits) :
    walk e (fun _ _ _ _ _ => none) instructions ⟨[x,y,0#64], [], 0#32, [0#32]⟩ =
      some ⟨[x,y,e.sub x y], [.f (e.sub x y)], 0, [0,1,0]⟩ := by
  simp [instructions, walk, guard]

end F64Difference
