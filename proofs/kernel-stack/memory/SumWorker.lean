import CopyWorker

/-!
  Function 7 of the closed Some/Err captures for #3067. The two sources
  deliberately share a representation. Both carry an i64 at offset 8 of a
  case with index 1. The source and module checks belong to the enclosing
  proof. Assume a validated worker ABI, exclusive access to one page and
  three mutable globals in the order stack, depth, sticky. No imports run.
  A rejected body or an unsupported execution yields no proof.
-/
namespace FrameMemory.SumWorker

open CopyWorker (I32 I64 Val State Returned slot binary setLocal getGlobal setGlobal
  readWord writeWord walk linear admission reject leave)
open CopyFrame (putTag tagAt)

def resultSlot := CopyWorker.resultSlot

-- Additional fixed encodings around the original straight-line interpreter.
-- The i32.store is admitted only for the value 1 that this body pushes.
private inductive Piece where
  | core (code : List Nat)
  | zero64
  | putOne
  | getTag
  | ge
  | eq
  | negativeOne

private def encode : Piece → List Nat
  | .core code => code
  | .zero64 => [0x42, 0]
  | .putOne => [0x36, 2, 0]
  | .getTag => [0x28, 2, 0]
  | .ge => [0x4f]
  | .eq => [0x46]
  | .negativeOne => [0x41, 0x7f]

private def perform (piece : Piece) (s : State) : Option State :=
  match piece with
  | .core code => linear code s
  | .zero64 => some { s with operands := .long 0 :: s.operands }
  | .putOne => do
    let .short value :: .short p :: rest := s.operands | none
    guard (value = 1 ∧ p.toNat + 4 ≤ 65536)
    return { s with mem := putTag p true s.mem, operands := rest }
  | .getTag => do
    let .short p :: rest := s.operands | none
    guard (p.toNat + 4 ≤ 65536)
    return { s with operands := .short (BitVec.ofNat 32 (tagAt p s.mem)) :: rest }
  | .ge => binary (fun a b => if a.toNat ≥ b.toNat then 1 else 0) s
  | .eq => binary (fun a b => if a = b then 1 else 0) s
  | .negativeOne => some { s with operands := .short (-1) :: s.operands }

private def sequence : List Piece → State → Option State
  | [], s => some s
  | op :: tail, s => (perform op s).bind fun t => sequence tail t

private def localTypes : List Nat := [127,127,127,126,126,126,126,126,126,126]
private def enter : List Nat :=
  [0x23,0, 0x21,2, 0x20,2, 0x41,48, 0x6b, 0x22,3, 0x24,0, 0x41,0, 0x21,4]

-- Private fill, initialize the payload, then publish the discriminant.
private def constructValue : List Piece :=
  [.core [0x20,3], .zero64, .core [0x37,0,0, 0x20,3], .zero64,
   .core [0x37,0,8, 0x20,0, 0x21,7, 0x20,3, 0x41,8, 0x6a, 0x20,7, 0x37,3,0,
     0x20,3, 0x41,1], .putOne]

-- Each copy loads both words before either store. The top word is stored first.
private def copies : List Nat :=
  [0x20,3, 0x20,3, 0x29,0,0, 0x20,3, 0x20,3, 0x29,0,8, 0x37,0,24, 0x37,0,16,
   0x20,3, 0x20,3, 0x29,0,16, 0x20,3, 0x20,3, 0x29,0,24, 0x37,0,40, 0x37,0,32]

private def checkTag : List Piece :=
  [.core [0x20,3, 0x41,32, 0x6a], .getTag, .core [0x41,2], .ge]
private def invalid : List Piece := [.negativeOne, .core [0x21,4]]
private def selectTag : List Piece :=
  [.core [0x20,3, 0x41,32, 0x6a], .getTag, .core [0x41,1], .eq]
private def selected : List Piece :=
  [.core [0x20,3, 0x41,40, 0x6a, 0x29,3,0, 0x21,9, 0x20,9, 0x21,10, 0x20,10, 0x21,8]]
private def wildcard : List Piece := [.zero64, .core [0x21,11, 0x20,11, 0x21,8]]
private def publish : List Nat :=
  [0x20,8, 0x21,6, 0x20,6, 0x21,5, 0x20,1, 0x20,5, 0x37,3,0]

/-- From the local vector through the function end, excluding the body length. -/
def workerBody : List Nat :=
  [localTypes.length] ++ localTypes.flatMap (fun t => [1,t]) ++ enter ++
  [0x02,0x40] ++ admission ++ [0x04,0x40] ++ reject ++ [0x0c,1,0x0b] ++
  constructValue.flatMap encode ++ copies ++ checkTag.flatMap encode ++
  [0x04,0x40] ++ invalid.flatMap encode ++ [0x0c,1,0x0b] ++ selectTag.flatMap encode ++
  [0x04,0x40] ++ selected.flatMap encode ++ [0x05] ++ wildcard.flatMap encode ++
  [0x0b] ++ publish ++ [0x0b] ++ leave ++ [0x0b]

private def dispatch (s : State) : Option State := do
  let checked ← sequence checkTag s
  let [.short bad] := checked.operands | none
  let clean := { checked with operands := [] }
  if bad = 0 then
    let tested ← sequence selectTag clean
    let [.short yes] := tested.operands | none
    let chosen ← sequence (if yes = 0 then wildcard else selected) { tested with operands := [] }
    let [] := chosen.operands | none
    linear publish chosen
  else
    -- br 1 exits the void block, bypassing match and result publication.
    sequence invalid clean

private def start (m : Bytes) (x : I64) (ptr stack depth sticky : I32) :
    Option (I32 × State) := do
  let locals ← localTypes.mapM CopyWorker.zero
  let initial : State := ⟨m, stack, depth, sticky, .long x :: .short ptr :: locals, []⟩
  let s ← linear enter initial
  let [] := s.operands | none
  let checked ← linear admission s
  let [.short failed] := checked.operands | none
  return (failed, { checked with operands := [] })

private def finish (next : State) : Option Returned := do
  let [] := next.operands | none
  let final ← linear leave next
  let [.short status] := final.operands | none
  return ⟨final.mem, final.stack, final.depth, final.sticky, status⟩

private def execute (m : Bytes) (x : I64) (ptr stack depth sticky : I32) : Option Returned := do
  let (failed, clean) ← start m x ptr stack depth sticky
  let next ← if failed = 0 then do
      let fresh ← sequence constructValue clean
      let copied ← linear copies fresh
      dispatch copied
    else linear reject clean
  finish next

def run (body : List Nat) (m : Bytes) (x : I64) (ptr stack depth sticky : I32) :
    Option Returned :=
  if body = workerBody then execute m x ptr stack depth sticky else none

theorem changed (body : List Nat) (different : body ≠ workerBody)
    (m : Bytes) (x : I64) (ptr stack depth sticky : I32) :
    run body m x ptr stack depth sticky = none := by
  exact ite_eq_right different

-- Name each intermediate image independently of the interpreter. Offsets
-- refer to the 48-byte worker frame. The final word belongs to its caller.
private def freshBytes (m : Bytes) (x : I64) : Bytes :=
  let cleared := (store 1 (slot 65480#32 8) 0 (store 1 (slot 65480#32 0) 0 m).2).2
  putTag 65480#32 true (store 1 (slot 65488#32 0) x cleared).2

private def boundBytes (m : Bytes) (x : I64) : Bytes :=
  let payload := (store 1 (slot 65480#32 24) x (freshBytes m x)).2
  (store 1 (slot 65480#32 16) 1 payload).2

def matchedBytes (m : Bytes) (x : I64) : Bytes :=
  let payload := (store 1 (slot 65480#32 40) x (boundBytes m x)).2
  (store 1 (slot 65480#32 32) 1 payload).2

def written (m : Bytes) (x : I64) : Bytes :=
  (store 1 (slot 65528#32 0) x (matchedBytes m x)).2

private def active (m : Bytes) (x saved : I64) : State :=
  ⟨m, 65480, 1, 0,
    [.long x, .short 65528, .short 65528, .short 65480, .short 0,
     .long 0, .long 0, .long saved, .long 0, .long 0, .long 0, .long 0], []⟩

set_option maxRecDepth 8192
set_option maxHeartbeats 2000000

private theorem stored {s : Slot} (a : Fits 1 s) (v : I64) (m : Bytes) :
    (store 1 s v m).1 = true := (load_store a v m).1

private theorem loaded {s : Slot} (a : Fits 1 s) (v : I64) (m : Bytes) :
    load 1 s (store 1 s v m).2 = some v := (load_store a v m).2

private theorem initialized (m : Bytes) (x : I64) :
    sequence constructValue (active m x 0#64) = some (active (freshBytes m x) x x) := by
  have a : Fits 1 (slot 65480#32 0) := by decide
  have b : Fits 1 (slot 65480#32 8) := by decide
  have c : Fits 1 (slot 65488#32 0) := by decide
  simp [sequence, constructValue, perform, active, linear, walk, setLocal, binary,
    guard, List.set, writeWord, freshBytes,
    stored a, stored b, stored c]

-- The first whole-word load includes padding, so the four-byte tag alone
-- would not justify returning 1. Reduce the eight bytes after the real fill.
private theorem fresh_tag (m : Bytes) (x : I64) :
    load 1 (slot 65480#32 0) (freshBytes m x) = some 1 := by
  rfl

private theorem fresh_payload (m : Bytes) (x : I64) :
    load 1 (slot 65480#32 8) (freshBytes m x) = some x := by
  let cleared := (store 1 (slot 65480#32 8) 0 (store 1 (slot 65480#32 0) 0 m).2).2
  exact (load_store (pages := 1) (a := slot 65488#32 0) (by decide) x cleared).2

private theorem bound_payload (m : Bytes) (x : I64) :
    load 1 (slot 65480#32 24) (boundBytes m x) = some x := by
  have a : Fits 1 (slot 65480#32 16) := by decide
  have b : Fits 1 (slot 65480#32 24) := by decide
  have ab : Apart (slot 65480#32 16) (slot 65480#32 24) := by decide
  simp only [boundBytes, load_other a ab]
  exact (load_store b x _).2

private theorem copied (m : Bytes) (x : I64) :
    linear copies (active (freshBytes m x) x x) = some (active (matchedBytes m x) x x) := by
  have a : Fits 1 (slot 65480#32 16) := by decide
  have b : Fits 1 (slot 65480#32 24) := by decide
  have c : Fits 1 (slot 65480#32 32) := by decide
  have d : Fits 1 (slot 65480#32 40) := by decide
  have payload := bound_payload m x
  simp [boundBytes] at payload
  simp [copies, linear, walk, readWord, writeWord, active, guard,
    fresh_tag, fresh_payload, stored a, stored b,
    stored c, stored d, loaded a,
    payload, matchedBytes, boundBytes]

/-- At the match site the unsigned i32 discriminator admits exactly the
    selected case, and the active payload word is the original argument. -/
theorem tag_payload (m : Bytes) (x : I64) :
    tagAt 65512#32 (matchedBytes m x) = 1 ∧
    load 1 (slot 65520#32 0) (matchedBytes m x) = some x := by
  constructor
  · rfl
  · have a : Fits 1 (slot 65480#32 32) := by decide
    have b : Fits 1 (slot 65480#32 40) := by decide
    have ab : Apart (slot 65480#32 32) (slot 65520#32 0) := by decide
    simp only [matchedBytes, load_other a ab]
    exact (load_store b x _).2

private def staged (m : Bytes) (x : I64) : State :=
  ⟨written m x, 65480, 1, 0,
    [.long x, .short 65528, .short 65528, .short 65480, .short 0,
     .long x, .long x, .long x, .long x, .long x, .long x, .long 0], []⟩

private theorem selected_case (m : Bytes) (x : I64) :
    dispatch (active (matchedBytes m x) x x) = some (staged m x) := by
  have c : Fits 1 (slot 65528#32 0) := by decide
  obtain ⟨tag, payload⟩ := tag_payload m x
  simp [dispatch, sequence, checkTag, selectTag, selected, publish, perform,
    active, staged, written, linear, walk, readWord, writeWord, guard, setLocal,
    List.set, binary, tag, payload, stored c]

private theorem entered (m : Bytes) (x : I64) :
    start m x 65528#32 65528#32 0#32 0#32 = some (0#32, active m x 0#64) := by
  simp [start, localTypes, CopyWorker.zero, enter, admission, active, linear, walk, getGlobal, setGlobal,
    setLocal, binary, List.set, guard]

private theorem restored (m : Bytes) (x : I64) :
    finish (staged m x) = some ⟨written m x, 65528, 0, 0, 0⟩ := by
  simp [finish, staged, leave, linear, walk, getGlobal, setGlobal, binary, guard]

theorem complete (m : Bytes) (x : I64) :
    run workerBody m x 65528 65528 0 0 = some ⟨written m x, 65528, 0, 0, 0⟩ := by
  rw [run, ite_eq_left rfl]
  simp [execute, entered, initialized, copied, selected_case, restored]

theorem first (m : Bytes) (x : I64) :
    ∃ t, run workerBody m x 65528 65528 0 0 = some t ∧ t.stack = 65528 ∧ t.depth = 0 ∧
      t.sticky = 0 ∧ t.status = 0 ∧ load 1 resultSlot t.mem = some x := by
  refine ⟨_, complete m x, rfl, rfl, rfl, rfl, ?_⟩
  exact (load_store (pages := 1) (a := resultSlot) (by decide) x _).2

theorem isolation (m : Bytes) (x : I64) (t : Returned)
    (ok : run workerBody m x 65528 65528 0 0 = some t)
    (i : Nat) (away : i < 65480 ∨ 65536 ≤ i) : t.mem i = m i := by
  rw [complete, Option.some.injEq] at ok
  subst t
  change written m x i = m i
  have tagAway (bytes : Bytes) : putTag 65480#32 true bytes i = bytes i := by
    have ne : i ≠ (65480#32).toNat := by
      change i ≠ 65480
      omega
    have outside : ¬ ((65480#32).toNat < i ∧ i < (65480#32).toNat + 4) := by
      change ¬ (65480 < i ∧ i < 65480 + 4)
      omega
    rw [putTag, ite_eq_right ne, ite_eq_right outside]
  have outsideWord (s : Slot) (h : Fits 1 s) (lo : 65480 ≤ s.frame.first)
      (hi : s.frame.stop ≤ 65536) (v : I64) (bytes : Bytes) :
      (store 1 s v bytes).2 i = bytes i := byte_isolation h v bytes i (by omega)
  simp only [written, matchedBytes, boundBytes, freshBytes, tagAway,
    outsideWord (slot 65480#32 0) (by decide) (by decide) (by decide),
    outsideWord (slot 65480#32 8) (by decide) (by decide) (by decide),
    outsideWord (slot 65488#32 0) (by decide) (by decide) (by decide),
    outsideWord (slot 65480#32 24) (by decide) (by decide) (by decide),
    outsideWord (slot 65480#32 16) (by decide) (by decide) (by decide),
    outsideWord (slot 65480#32 40) (by decide) (by decide) (by decide),
    outsideWord (slot 65480#32 32) (by decide) (by decide) (by decide),
    outsideWord (slot 65528#32 0) (by decide) (by decide) (by decide)]

-- Auxiliary non-fresh entry probes exercise the rejected control path.
-- A full depth counter and subtraction wrapping below zero both settle at
-- status 18, leave the original page intact and restore both live globals.
theorem refused_depth (m : Bytes) (x : I64) :
    run workerBody m x 65528 65528 256 0 = some ⟨m, 65528, 256, 1, 18⟩ := by
  rw [run, ite_eq_left rfl]
  first
  | rfl
  | simp [execute, start, finish, localTypes, CopyWorker.zero, enter, admission, reject, leave,
      linear, walk, setLocal, getGlobal, setGlobal, binary, guard, List.set]

theorem refused_stack (m : Bytes) (x : I64) :
    run workerBody m x 65528 47 0 0 = some ⟨m, 47, 0, 1, 18⟩ := by
  rw [run, ite_eq_left rfl]
  first
  | rfl
  | simp [execute, start, finish, localTypes, CopyWorker.zero, enter, admission, reject, leave,
      linear, walk, setLocal, getGlobal, setGlobal, binary, guard, List.set]

#print axioms changed
#print axioms tag_payload
#print axioms complete
#print axioms first
#print axioms isolation
#print axioms refused_depth
#print axioms refused_stack

end FrameMemory.SumWorker
