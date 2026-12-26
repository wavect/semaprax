import CopyFrame

/-!
  Standalone execution of the single-field Pair worker (#3067). The caller
  establishes one page, the (i64, i32) → i32 type, the three mutable globals,
  and exclusive access. An absent answer refuses this model's proof. It is
  neither a Wasm status nor a promise about what a different body will do.
-/
namespace FrameMemory.CopyWorker

abbrev I32 := BitVec 32
abbrev I64 := BitVec 64

structure Returned where
  mem : Bytes
  stack : I32
  depth : I32
  sticky : I32
  status : I32

private inductive Val where
  | short (x : I32)
  | long (x : I64)

private structure State where
  mem : Bytes
  stack : I32
  depth : I32
  sticky : I32
  locals : List Val
  operands : List Val

-- Address addition for a memarg does not use a wrapping i32.add.
private def slot (base : I32) (off : Nat) : Slot :=
  let q := base.toNat + off
  ⟨⟨q, q + 8⟩, base, BitVec.ofNat 32 off⟩

def resultSlot : Slot := ⟨⟨65528, 65536⟩, 65528, 0⟩

private def binary (op : I32 → I32 → I32) (s : State) : Option State := do
  let .short b :: .short a :: rest := s.operands | none
  return { s with operands := .short (op a b) :: rest }

private def setLocal (i : Nat) (tee : Bool) (s : State) : Option State := do
  let x :: rest := s.operands | none
  let old ← s.locals[i]?
  match old, x with
  | .short _, .short _ | .long _, .long _ =>
    return { s with locals := s.locals.set i x, operands := if tee then s.operands else rest }
  | _, _ => none

private def getGlobal (i : Nat) (s : State) : Option State := do
  let x ← match i with
    | 0 => some s.stack
    | 1 => some s.depth
    | 2 => some s.sticky
    | _ => none
  return { s with operands := .short x :: s.operands }

private def setGlobal (i : Nat) (s : State) : Option State := do
  let .short x :: rest := s.operands | none
  match i with
  | 0 => return { s with stack := x, operands := rest }
  | 1 => return { s with depth := x, operands := rest }
  | 2 => return { s with sticky := x, operands := rest }
  | _ => none

private def readWord (align off : Nat) (s : State) : Option State := do
  guard (align ≤ 3 ∧ off < 128)
  let .short base :: rest := s.operands | none
  let x ← load 1 (slot base off) s.mem
  return { s with operands := .long x :: rest }

private def writeWord (align off : Nat) (s : State) : Option State := do
  guard (align ≤ 3 ∧ off < 128)
  let .long x :: .short base :: rest := s.operands | none
  let result := store 1 (slot base off) x s.mem
  guard result.1
  return { s with mem := result.2, operands := rest }

/-- Execute one straight-line fragment, consuming every byte. The only
    multi-byte immediate admitted here is the signed LEB128 encoding of 256.
    The fixed body check also restricts all index immediates to one byte. -/
private def walk : Nat → List Nat → State → Option State
  | _, [], s => some s
  | fuel + 1, 0x20 :: i :: tail, s => do
    let x ← s.locals[i]?
    walk fuel tail { s with operands := x :: s.operands }
  | fuel + 1, 0x21 :: i :: tail, s => (setLocal i false s).bind (fun t => walk fuel tail t)
  | fuel + 1, 0x22 :: i :: tail, s => (setLocal i true s).bind (fun t => walk fuel tail t)
  | fuel + 1, 0x23 :: i :: tail, s => (getGlobal i s).bind (fun t => walk fuel tail t)
  | fuel + 1, 0x24 :: i :: tail, s => (setGlobal i s).bind (fun t => walk fuel tail t)
  | fuel + 1, 0x41 :: 0x80 :: 2 :: tail, s => walk fuel tail { s with operands := .short 256 :: s.operands }
  | fuel + 1, 0x41 :: n :: tail, s => do
    guard (n < 64)
    walk fuel tail { s with operands := .short (BitVec.ofNat 32 n) :: s.operands }
  | fuel + 1, 0x4b :: tail, s =>
    (binary (fun a b => if a.toNat > b.toNat then 1 else 0) s).bind (fun t => walk fuel tail t)
  | fuel + 1, 0x6a :: tail, s => (binary (· + ·) s).bind (fun t => walk fuel tail t)
  | fuel + 1, 0x6b :: tail, s => (binary (· - ·) s).bind (fun t => walk fuel tail t)
  | fuel + 1, 0x72 :: tail, s => (binary (· ||| ·) s).bind (fun t => walk fuel tail t)
  | fuel + 1, 0x29 :: align :: off :: tail, s => (readWord align off s).bind (fun t => walk fuel tail t)
  | fuel + 1, 0x37 :: align :: off :: tail, s => (writeWord align off s).bind (fun t => walk fuel tail t)
  | _, _, _ => none

-- One unit per decoded instruction suffices since every step consumes
-- at least one byte. Reaching zero with remaining bytes refuses the proof.
private def linear (code : List Nat) (s : State) : Option State :=
  walk code.length code s

-- The body of function 7, from the locals vector through the final end.
-- Each fragment is executed directly below. Only the single captured
-- void block containing a void if and a br 1 is in this control grammar.
private def localTypes : List Nat := [127, 127, 127, 126, 126, 126, 126]

private def enter : List Nat :=
  [0x23,0, 0x21,2, 0x20,2, 0x41,16, 0x6b, 0x22,3, 0x24,0, 0x41,0, 0x21,4]

private def admission : List Nat :=
  [0x23,1, 0x41,1, 0x6a, 0x24,1, 0x23,1, 0x41,0x80,2, 0x4b, 0x20,3, 0x20,2, 0x4b, 0x72]

private def reject : List Nat := [0x41,1, 0x24,2, 0x41,18, 0x21,4]

private def transfer : List Nat :=
  [0x20,0, 0x21,7, 0x20,3, 0x20,7, 0x37,3,0,
   0x20,3, 0x20,3, 0x29,0,0, 0x37,0,8,
   0x20,3, 0x41,8, 0x6a, 0x29,3,0, 0x21,8,
   0x20,8, 0x21,6, 0x20,6, 0x21,5, 0x20,1, 0x20,5, 0x37,3,0]

private def leave : List Nat :=
  [0x23,1, 0x41,1, 0x6b, 0x24,1, 0x20,2, 0x24,0, 0x20,4]

def workerBody : List Nat :=
  [localTypes.length] ++ localTypes.flatMap (fun t => [1, t]) ++ enter ++
  [0x02,0x40] ++ admission ++ [0x04,0x40] ++ reject ++ [0x0c,1,0x0b] ++
  transfer ++ [0x0b] ++ leave ++ [0x0b]

private def zero : Nat → Option Val
  | 127 => some (.short 0)
  | 126 => some (.long 0)
  | _ => none

private def execute (m : Bytes) (x : I64) (ptr stack depth sticky : I32) : Option Returned := do
  let locals ← localTypes.mapM zero
  let initial : State := ⟨m, stack, depth, sticky, .long x :: .short ptr :: locals, []⟩
  let s ← linear enter initial
  let [] := s.operands | none
  let checked ← linear admission s
  let [.short failure] := checked.operands | none
  -- br 1 exits both if and block, skipping the whole transfer. In either
  -- case the shared epilogue executes with an empty operand stack.
  let next ← linear (if failure = 0 then transfer else reject) { checked with operands := [] }
  let [] := next.operands | none
  let final ← linear leave next
  let [.short status] := final.operands | none
  return ⟨final.mem, final.stack, final.depth, final.sticky, status⟩

def run (body : List Nat) (m : Bytes) (x : I64) (ptr stack depth sticky : I32) :
    Option Returned :=
  if body = workerBody then execute m x ptr stack depth sticky else none

theorem changed (body : List Nat) (different : body ≠ workerBody)
    (m : Bytes) (x : I64) (ptr stack depth sticky : I32) :
    run body m x ptr stack depth sticky = none := by
  exact ite_eq_right different

-- Keep the memarg forms distinct. The second store uses the unadjusted
-- frame pointer with offset 8, the field read uses an explicit i32.add.
private def temporary := slot 65512 0
private def binding := slot 65512 8
private def field := slot 65520 0

def written (m : Bytes) (x : I64) : Bytes :=
  (store 1 resultSlot x (store 1 binding x (store 1 temporary x m).2).2).2

-- The two intermediate reads below are the data dependencies of the actual
-- instructions. Neither the copy nor the projection is replaced by x.
private def reads (m : Bytes) (x : I64) : Option Returned := do
  let m₁ := (store 1 temporary x m).2
  let copied ← load 1 temporary m₁
  let m₂ := (store 1 binding copied m₁).2
  let projected ← load 1 field m₂
  let m₃ := (store 1 resultSlot projected m₂).2
  return ⟨m₃, 65528, 0, 0, 0⟩

set_option maxRecDepth 8192 in
set_option maxHeartbeats 2000000 in
private theorem steps (m : Bytes) (x : I64) :
    run workerBody m x 65528 65528 0 0 = reads m x := by
  rw [run, ite_eq_left rfl]
  -- Match the canonical bit-vector literals produced by i32 arithmetic.
  have a : Fits 1 (slot 65512#32 0) := by decide
  have b : Fits 1 (slot 65512#32 8) := by decide
  have c : Fits 1 (slot 65528#32 0) := by decide
  have projected (y : I64) (bytes : Bytes) :
      load 1 (slot 65520#32 0) (store 1 (slot 65512#32 8) y bytes).2 = some y :=
    (load_store b y bytes).2
  have published : resultSlot = slot 65528#32 0 := rfl
  simp [execute, localTypes, zero, enter, admission, transfer, reject, leave,
    linear, walk, setLocal, getGlobal, setGlobal, binary, guard, List.set,
    readWord, writeWord, reads, temporary, binding, field, published,
    (load_store a _ _).1, (load_store a _ _).2, (load_store b _ _).1,
    projected, (load_store c _ _).1]

private theorem field_read (m : Bytes) (x : I64) :
    load 1 field (store 1 binding x m).2 = some x := by
  exact (load_store (pages := 1) (a := binding) (by decide) x m).2

theorem complete (m : Bytes) (x : I64) :
    run workerBody m x 65528 65528 0 0 = some ⟨written m x, 65528, 0, 0, 0⟩ := by
  have temp := (load_store (pages := 1) (a := temporary) (by decide) x m).2
  rw [steps]
  simp [reads, temp, field_read, written]

theorem first (m : Bytes) (x : I64) :
    ∃ t, run workerBody m x 65528 65528 0 0 = some t ∧ t.stack = 65528 ∧ t.depth = 0 ∧
      t.sticky = 0 ∧ t.status = 0 ∧ load 1 resultSlot t.mem = some x := by
  refine ⟨_, complete m x, rfl, rfl, rfl, rfl, ?_⟩
  exact (load_store (pages := 1) (a := resultSlot) (by decide) x _).2

theorem isolation (m : Bytes) (x : I64) (t : Returned)
    (ok : run workerBody m x 65528 65528 0 0 = some t)
    (i : Nat) (away : i < 65512 ∨ 65536 ≤ i) : t.mem i = m i := by
  rw [complete, Option.some.injEq] at ok
  subst t
  change written m x i = m i
  have a : i < temporary.frame.first ∨ temporary.frame.stop ≤ i := by
    change i < 65512 ∨ 65520 ≤ i
    omega
  have b : i < binding.frame.first ∨ binding.frame.stop ≤ i := by
    change i < 65520 ∨ 65528 ≤ i
    omega
  have c : i < resultSlot.frame.first ∨ resultSlot.frame.stop ≤ i := by
    change i < 65528 ∨ 65536 ≤ i
    omega
  rw [written, byte_isolation (pages := 1) (a := resultSlot) (by decide) _ _ i c,
    byte_isolation (pages := 1) (a := binding) (by decide) _ _ i b,
    byte_isolation (pages := 1) (a := temporary) (by decide) _ _ i a]

-- Auxiliary non-fresh entry probes exercise the rejected control path.
-- A full depth counter and subtraction wrapping below zero both settle at
-- status 18, leave the original page intact and restore both live globals.
set_option maxRecDepth 8192 in
set_option maxHeartbeats 2000000 in
theorem refused_depth (m : Bytes) (x : I64) :
    run workerBody m x 65528 65528 256 0 = some ⟨m, 65528, 256, 1, 18⟩ := by
  rw [run, ite_eq_left rfl]
  first
  | rfl
  | simp [execute, localTypes, zero, enter, admission, transfer, reject, leave,
      linear, walk, setLocal, getGlobal, setGlobal, binary, guard, List.set]

set_option maxRecDepth 8192 in
set_option maxHeartbeats 2000000 in
theorem refused_stack (m : Bytes) (x : I64) :
    run workerBody m x 65528 15 0 0 = some ⟨m, 15, 0, 1, 18⟩ := by
  rw [run, ite_eq_left rfl]
  first
  | rfl
  | simp [execute, localTypes, zero, enter, admission, transfer, reject, leave,
      linear, walk, setLocal, getGlobal, setGlobal, binary, guard, List.set]

#print axioms changed
#print axioms complete
#print axioms first
#print axioms isolation
#print axioms refused_depth
#print axioms refused_stack

end FrameMemory.CopyWorker
