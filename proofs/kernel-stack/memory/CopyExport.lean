import CopyWorker

/-!
  A closed Copy export experiment. No production verifier imports this file.
  Assume a validated, freshly instantiated module with exclusive guest memory,
  no re-entry or asynchronous writes, and sufficient engine stack. Initial page
  contents may be arbitrary. The theorem covers one call of the named wrapper,
  not main or either wrapper on malformed global state. Failure to decode or
  take a supported step is none, never a successful guest result.
-/
namespace FrameMemory.CopyExport

abbrev Raw := List Nat
private def ascii (s : String) : Raw := s.toList.map Char.toNat

/-- Only canonical one- or two-byte unsigned lengths fit this profile. -/
private def vectorLength : Raw → Option (Nat × Raw)
  | [] => none
  | b :: rest =>
    if b < 128 then some (b, rest) else do
      let h :: tail := rest | none
      guard (0 < h ∧ h < 128)
      return (b - 128 + 128 * h, tail)

private def vector (bs : Raw) : Option (Raw × Raw) := do
  let (n, tail) ← vectorLength bs
  guard (n ≤ tail.length)
  return (tail.take n, tail.drop n)

private def takeSection (i : Nat) (bs : Raw) : Option (Raw × Raw) := do
  let tag :: rest := bs | none
  guard (tag = i)
  vector rest

private def requireSection (i : Nat) (expected bs : Raw) : Option Raw := do
  let (payload, rest) ← takeSection i bs
  guard (payload = expected)
  return rest

private def host (field : String) (index : Nat) : Raw :=
  [3,101,110,118,(ascii field).length] ++ ascii field ++ [0,index]

private def imports : Raw :=
  [7] ++ host "spx_add" 0 ++ host "spx_sub" 0 ++ host "spx_mul" 0 ++
  host "spx_div" 0 ++ host "spx_rem" 0 ++ host "spx_neg" 1 ++ host "spx_contract_fail" 2

def symbol := ascii "spx_scalar_6166662e6669727374"

-- Private shadow stack, live call units and sticky exceeded flag.
private def globals : Raw :=
  [3,127,1,65,128,128,4,11,127,1,65,0,11,127,1,65,0,11]

private def hi : Raw := [255,255,255,255,255,255,255,255,255,0]
private def lo : Raw := [128,128,128,128,128,128,128,128,128,127]

-- The skipped arms are still checked down to the import and unreachable.
private def arithmetic (status target : Nat) (a b : Raw) : Raw :=
  [0x20,3,0x41,status,0x46,0x04,0x40,0x42] ++ a ++ [0x42] ++ b ++
  [0x10,target,0x1a,0,0x0b]

private def traps : Raw :=
  [0x20,3,0x41,127,0x46,0x04,0x40,0,0x0b] ++
  arithmetic 1 0 hi [1] ++ arithmetic 2 1 lo [1] ++ arithmetic 3 2 hi [2] ++
  arithmetic 4 3 [1] [0] ++ arithmetic 5 3 lo [127] ++
  arithmetic 6 4 [1] [0] ++ arithmetic 7 4 lo [127] ++
  [0x20,3,0x41,8,0x46,0x04,0x40,0x42] ++ lo ++ [0x10,5,0x1a,0,0x0b] ++
  [0x20,3,0x45,0x04,0x40,0x05,0x20,3,0x10,6,0,0x0b]

private def wrapper : Raw :=
  [2,3,127,1,126,                          -- old, base, status, result
   0x23,0,0x22,1,0x41,8,0x49,0x04,0x40,0,0x0b,
   0x20,1,0x41,8,0x6b,0x22,2,0x24,0,
   0x20,0,0x20,2,0x10,7,0x21,3,0x20,1,0x24,0] ++ traps ++
  [0x20,2,0x29,3,0,0x21,4,0x20,4,0x0b]

/-- A successful return records the private globals after execution. -/
structure Answer where
  value : BitVec 64
  stack : BitVec 32
  depth : BitVec 32
  sticky : BitVec 32
  mem : Bytes

-- False means a branch requiring a trap or a host call. None of those
-- branches is interpreted here. Do not assign a numeric result to a trap.
private def fallsThrough (status : BitVec 32) : Bool :=
  !(status == -1) && !(status == 1) && !(status == 2) && !(status == 3) &&
  !(status == 4) && !(status == 5) && !(status == 6) && !(status == 7) &&
  !(status == 8) && status == 0

/-- Signature of the internal status-returning worker. Each closed profile
    selects its own interpreter for the actual body returned by scan. -/
abbrev Worker := Raw → Bytes → BitVec 64 → BitVec 32 → BitVec 32 → BitVec 32 →
  BitVec 32 → Option CopyWorker.Returned

/-- Semantics of the single admitted wrapper block. The i32 subtraction
    follows the unsigned trap test. The load uses the saved base, even after
    global 0 is restored. The guarded call receives the actual worker bytes. -/
def invoke (step : Worker) (code : Raw) (m : Bytes) (x : BitVec 64)
    (old depth sticky : BitVec 32) : Option Answer :=
  if 8 ≤ old.toNat then
    let base := old - 8
    (step code m x base base depth sticky).bind fun t =>
      if fallsThrough t.status then
        (load 1 ⟨⟨base.toNat, old.toNat⟩, base, 0⟩ t.mem).bind fun value =>
          some ⟨value, old, t.depth, t.sticky, t.mem⟩
      else none
  else none

/-- Only the 16 worker bytes and 8 result bytes may have changed. -/
def Isolated (m after : Bytes) : Prop :=
  ∀ i, i < 65512 ∨ 65536 ≤ i → after i = m i

/-- The wrapper reads its result only after the actual worker has returned
    success. Transfer its preservation property without changing the memory. -/
theorem invoke_first (step : Worker) (code : Raw) (m : Bytes) (x : BitVec 64)
    (preserved : Bytes → Prop)
    (first : ∃ t : CopyWorker.Returned, step code m x 65528 65528 0 0 = some t ∧
      t.stack = 65528 ∧ t.depth = 0 ∧ t.sticky = 0 ∧ t.status = 0 ∧
      load 1 CopyWorker.resultSlot t.mem = some x)
    (isolation : ∀ t : CopyWorker.Returned, step code m x 65528 65528 0 0 = some t →
      preserved t.mem) :
    ∃ finalMem, invoke step code m x 65536 0 0 =
      some ⟨x,65536,0,0,finalMem⟩ ∧ preserved finalMem := by
  obtain ⟨t, reached, _, depth, sticky, status, loaded⟩ := first
  have base : (65536 : BitVec 32) - 8 = 65528 := by decide
  have room : 8 ≤ (65536 : BitVec 32).toNat := by decide
  have slot : (⟨⟨(65528 : BitVec 32).toNat, (65536 : BitVec 32).toNat⟩,65528,0⟩ : Slot) =
      CopyWorker.resultSlot := by rfl
  have ok : fallsThrough 0 = true := by decide
  refine ⟨t.mem, ?_, isolation t reached⟩
  simp only [invoke, ite_eq_left room, Option.bind_some, base, reached, status, ite_eq_left ok,
    slot, loaded, depth, sticky]

/-- Exact, closed source projection. Only the value of the parameter varies. -/
def source := ascii (
  "module aff.core;\n\n@id(\"aff.pair\")\nrecord Pair {\n    @id(\"aff.pair.left\")\n" ++
  "    left: i64,\n}\n\n@id(\"aff.first\")\nfn first(value: i64) -> i64\n{\n" ++
  "    let pair = Pair { left: value };\n    pair.left\n}\n\n" ++
  "@id(\"aff.main\")\nfn main() -> i64\n{\n    0\n}\n")

-- Type ids 0,1,2 serve the seven imports. The worker takes an i64 and
-- a hidden i32 pointer (3). The main worker takes only a pointer (4).
-- Both return i32 status. The two wrappers return i64 (5 and 1).
private def types : Raw :=
  [6,96,2,126,126,1,126,96,1,126,1,126,96,1,127,0,
   96,2,126,127,1,127,96,1,127,1,127,96,0,1,126]
private def functions : Raw := [4,3,4,5,1]

-- Pin the two uncalled bodies as opaque bytes, with no execution claim.
private def closedMain : Raw :=
  [6,1,127,1,127,1,127,1,126,1,126,1,126,35,0,33,1,32,1,65,0,107,34,2,
   36,0,65,0,33,3,2,64,35,1,65,1,106,36,1,35,1,65,128,2,75,4,64,65,
   1,36,2,65,18,33,3,12,1,11,66,0,33,6,32,6,33,5,32,5,33,4,32,0,
   32,4,55,3,0,11,35,1,65,1,107,36,1,32,1,36,0,32,3,11]
private def closedMainEntry : Raw :=
  [3,1,127,1,127,1,127,35,0,34,0,65,8,73,4,64,0,11,32,0,65,8,107,34,
   1,36,0,32,1,16,8,33,2,32,0,36,0,32,2,65,127,70,4,64,0,11,32,2,
   65,1,70,4,64,66,255,255,255,255,255,255,255,255,255,0,66,1,16,0,26,0,11,32,
   2,65,2,70,4,64,66,128,128,128,128,128,128,128,128,128,127,66,1,16,1,26,0,11,
   32,2,65,3,70,4,64,66,255,255,255,255,255,255,255,255,255,0,66,2,16,2,26,0,
   11,32,2,65,4,70,4,64,66,1,66,0,16,3,26,0,11,32,2,65,5,70,4,64,
   66,128,128,128,128,128,128,128,128,128,127,66,127,16,3,26,0,11,32,2,65,6,70,4,
   64,66,1,66,0,16,4,26,0,11,32,2,65,7,70,4,64,66,128,128,128,128,128,128,
   128,128,128,127,66,127,16,4,26,0,11,32,2,65,8,70,4,64,66,128,128,128,128,128,
   128,128,128,128,127,16,5,26,0,11,32,2,69,4,64,5,32,2,16,6,0,11,32,1,
   41,3,0,11]

/-- Only the wrapper and worker are reachable. The two main bodies are checked
    byte-for-byte but have no semantics in this model. -/
def scan (raw : Raw) : Option Raw := do
  guard (raw.length ≤ 4096 && raw.all (fun n => n < 256))
  let 0 :: 97 :: 115 :: 109 :: 1 :: 0 :: 0 :: 0 :: bs := raw | none
  let bs ← requireSection 1 types bs
  let bs ← requireSection 2 imports bs
  let bs ← requireSection 3 functions bs
  let bs ← requireSection 5 [1,0,1] bs
  let bs ← requireSection 6 globals bs
  let bs ← requireSection 7 ([1,symbol.length] ++ symbol ++ [0,10]) bs
  let (4 :: bodies, []) ← takeSection 10 bs | none
  let (worker, bodies) ← vector bodies
  let (mainBody, bodies) ← vector bodies
  let (mainEntry, bodies) ← vector bodies
  let (entry, []) ← vector bodies | none
  guard (mainBody = closedMain ∧ mainEntry = closedMainEntry ∧ entry = wrapper)
  return worker

def check (text raw name : Raw) : Bool :=
  decide (text = source) && decide (name = symbol) && decide (scan raw = some CopyWorker.workerBody)

def run (raw : Raw) (m : Bytes) (x : BitVec 64) : Option Answer := do
  let worker ← scan raw
  invoke CopyWorker.run worker m x 65536 0 0

theorem agrees {text raw name : Raw} (checked : check text raw name = true) :
    text = source ∧ name = symbol ∧
    ∀ (m : Bytes) (x : BitVec 64), ∃ finalMem, run raw m x =
      some ⟨x,65536,0,0,finalMem⟩ ∧ Isolated m finalMem := by
  simp only [check, Bool.and_eq_true, decide_eq_true_eq] at checked
  obtain ⟨⟨textEq, nameEq⟩, scanned⟩ := checked
  refine ⟨textEq, nameEq, ?_⟩
  intro m x
  simp only [run, scanned, Option.bind_eq_bind, Option.bind_some]
  exact invoke_first CopyWorker.run CopyWorker.workerBody m x (Isolated m)
    (CopyWorker.first m x) (CopyWorker.isolation m x)

/-- Source values of the one record in the exact spelling above. This
    representation has no addresses and no dependency on the Wasm layout. -/
structure Pair where
  left : BitVec 64

/-- Denotation of this one function. Bind its parameter to the named field
    of a fresh record, then project that field from the local binding. -/
def sourceFirst (value : BitVec 64) : BitVec 64 :=
  let pair : Pair := { left := value }
  pair.left

/-- A closed source and export relation for one fresh call. This says
    nothing about other record programs or the receipt's semantic graph. -/
def Certified (text raw name : Raw) : Prop :=
  text = source ∧ name = symbol ∧
  ∀ (m : Bytes) (x : BitVec 64), ∃ finalMem, run raw m x =
    some ⟨sourceFirst x,65536,0,0,finalMem⟩ ∧ Isolated m finalMem

theorem certifies {text raw name : Raw} (checked : check text raw name = true) :
    Certified text raw name := by
  exact agrees checked

#print axioms agrees
#print axioms certifies
end FrameMemory.CopyExport
