import Frame
import TextPool

/-!
  One fresh invocation of semaprax_main. Assume a validated, instantiated
  module, the indicated eleven imports linked at their declared types, and
  an engine implementing the modeled Wasm operations with enough stack.
  No import is called on the proved path. Assume exclusive access from
  initialization through return (no re-entry or asynchronous writes, even
  via __spx_byte_memory). Neither that memory export nor later calls have
  a certificate. No graph, general string decoder or host token is modeled.
-/
namespace FrameMemory.LiteralExport

abbrev Raw := List Nat
private def ascii (s : String) : Raw := s.toList.map Char.toNat

-- U+00E9 occupies two UTF-8 bytes. The escape in the source spelling
-- contributes one zero byte to the value, followed by ASCII x.
private def acute : TextPool.Octets := [0xc3, 0xa9]
def source : Raw :=
  ascii "module aff.core;\n\n@id(\"aff.main\")\nfn main() -> i64\n{\n    string_len(str\"" ++
  acute.map Fin.val ++ ascii "\\u{0}x\")\n}\n"
def literal : TextPool.Octets := acute ++ [0, 120]
def sourceMain : BitVec 64 := BitVec.ofNat 64 literal.length
def symbol := ascii "semaprax_main"

-- Canonical one- and two-byte vector lengths suffice for this module.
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

private def sectionBytes (tag : Nat) (bs : Raw) : Option (Raw × Raw) := do
  let b :: tail := bs | none
  guard (b = tag)
  vector tail

private def requireSection (tag : Nat) (expected bs : Raw) : Option Raw := do
  let (data, tail) ← sectionBytes tag bs
  guard (data = expected)
  return tail

private def host (field : String) (index : Nat) : Raw :=
  [3,101,110,118,(ascii field).length] ++ ascii field ++ [0,index]

private def imports : Raw :=
  [11] ++ host "spx_add" 0 ++ host "spx_sub" 0 ++ host "spx_mul" 0 ++
  host "spx_div" 0 ++ host "spx_rem" 0 ++ host "spx_neg" 1 ++ host "spx_contract_fail" 2 ++
  host "spx_bytes_copy" 1 ++ host "spx_bytes_get" 3 ++ host "spx_bytes_drop" 4 ++
  host "spx_bytes_as_slice" 1

-- The worker takes an out-pointer and returns i32 status. The exported
-- wrapper has no arguments and returns i64.
private def types : Raw :=
  [7,96,2,126,126,1,126,96,1,126,1,126,96,1,127,0,96,2,126,126,1,127,
   96,1,126,0,96,1,127,1,127,96,0,1,126]

private def globals : Raw :=
  [3,127,1,65,128,128,8,11,127,1,65,0,11,127,1,65,0,11]

private def exports : Raw :=
  [2,symbol.length] ++ symbol ++ [0,12,17] ++ ascii "__spx_byte_memory" ++ [2,0]

private def hi : Raw := [255,255,255,255,255,255,255,255,255,0]
private def lo : Raw := [128,128,128,128,128,128,128,128,128,127]
private def arithmetic (status target : Nat) (a b : Raw) : Raw :=
  [0x20,2,0x41,status,0x46,0x04,0x40,0x42] ++ a ++ [0x42] ++ b ++
  [0x10,target,0x1a,0,0x0b]

-- Check every arm even though the successful worker bypasses all imports.
private def traps : Raw :=
  [0x20,2,0x41,127,0x46,0x04,0x40,0,0x0b] ++
  arithmetic 1 0 hi [1] ++ arithmetic 2 1 lo [1] ++ arithmetic 3 2 hi [2] ++
  arithmetic 4 3 [1] [0] ++ arithmetic 5 3 lo [127] ++
  arithmetic 6 4 [1] [0] ++ arithmetic 7 4 lo [127] ++
  [0x20,2,0x41,8,0x46,0x04,0x40,0x42] ++ lo ++ [0x10,5,0x1a,0,0x0b] ++
  [0x20,2,0x45,0x04,0x40,0x05,0x20,2,0x10,6,0,0x0b]

private def wrapper : Raw :=
  [3,1,127,1,127,1,127,
   0x23,0,0x22,0,0x41,8,0x49,0x04,0x40,0,0x0b,
   0x20,0,0x41,8,0x6b,0x22,1,0x24,0,
   0x20,1,0x10,11,0x21,2,0x20,0,0x24,0] ++ traps ++
  [0x20,1,0x29,3,0,0x0b]

private def prologue : Raw :=
  [7,1,127,1,127,1,127,1,126,1,126,1,126,1,126,
   0x23,0,0x21,1,0x20,1,0x41,8,0x6b,0x22,2,0x24,0,0x41,0,0x21,3,
   0x02,0x40,0x23,1,0x41,1,0x6a,0x24,1,0x23,1,0x41,128,2,0x4b,
   0x20,2,0x20,1,0x4b,0x72,0x04,0x40,0x41,1,0x24,2,0x41,18,0x21,3,0x0c,1,0x0b,
   0x42]

private def finish : Raw :=
  [0x21,7,0x20,7,0xa7,0xad,0x21,6,0x20,6,0x21,5,0x20,5,0x21,4,
   0x20,0,0x20,4,0x37,3,0,0x0b,
   0x23,1,0x41,1,0x6b,0x24,1,0x20,1,0x24,0,0x20,3,0x0b]

-- Exactly eight signed LEB bytes ending with a positive group. Their
-- low seven bits, least significant first, are the actual i64.const.
private def groups : Raw → Nat
  | [] => 0
  | b :: rest => b % 128 + 128 * groups rest

private def decodeWorker (body : Raw) : Option (BitVec 64) := do
  let imm := (body.drop prologue.length).take 8
  guard (body = prologue ++ imm ++ finish)
  guard (imm.length = 8 ∧ (imm.take 7).all (fun n => decide (128 ≤ n)) = true)
  let last ← imm.getLast?
  guard (0 < last ∧ last < 64)
  return BitVec.ofNat 64 (groups imm)

/-- Consume all sections. The active data segment uses memory 0 and
    i32.const 196608. Its entire payload must equal the decoded literal. -/
def scan (raw : Raw) : Option (BitVec 64) := do
  guard (raw.length ≤ 4096 && raw.all (fun n => n < 256))
  let 0 :: 97 :: 115 :: 109 :: 1 :: 0 :: 0 :: 0 :: bs := raw | none
  let bs ← requireSection 1 types bs
  let bs ← requireSection 2 imports bs
  let bs ← requireSection 3 [2,5,6] bs
  let bs ← requireSection 5 [1,1,4,4] bs
  let bs ← requireSection 6 globals bs
  let bs ← requireSection 7 exports bs
  let (2 :: bodies, bs) ← sectionBytes 10 bs | none
  let (worker, bodies) ← vector bodies
  let (entry, []) ← vector bodies | none
  guard (entry = wrapper)
  let bs ← requireSection 11 ([1,0,0x41,128,128,12,11,literal.length] ++ literal.map Fin.val) bs
  let [] ← requireSection 0 ([23] ++ ascii "semaprax.host-memory.v1") bs | none
  decodeWorker worker

def pool : TextPool.Pool := ⟨196608, literal.length⟩
def carrier := TextPool.pack 196608 4

def check (text raw name : Raw) : Bool :=
  decide (text = source) && decide (name = symbol) && decide (scan raw = some carrier)

/-- Apply the checked active segment to arbitrary prior contents. -/
def install (m : Bytes) : Bytes := fun i =>
  if pool.base ≤ i then literal[i - pool.base]?.getD (m i) else m i

theorem initialized (m : Bytes) : TextPool.read 4 pool (install m) carrier = some literal := by
  rfl

structure Answer where
  value : BitVec 64
  stack : BitVec 32
  depth : BitVec 32
  sticky : BitVec 32
  mem : Bytes

structure Returned where
  status : BitVec 32
  stack : BitVec 32
  depth : BitVec 32
  sticky : BitVec 32
  mem : Bytes

private def resultSlot (p : BitVec 32) : Slot := ⟨⟨p.toNat, p.toNat + 8⟩, p, 0⟩
private def slot := resultSlot 131064

-- i32.wrap_i64 followed by i64.extend_i32_u. The instructions extract a
-- word without reading memory. The proof below relates it to the pool.
def extracted (word : BitVec 64) : BitVec 64 :=
  BitVec.ofNat 64 (BitVec.ofNat 32 word.toNat).toNat

theorem extracted_length {m : Bytes} {bs : TextPool.Octets} {word : BitVec 64}
    (seen : TextPool.read 4 pool m word = some bs) :
    extracted word = BitVec.ofNat 64 bs.length := by
  rw [TextPool.read_length seen]
  rfl

/-- Block semantics of the exact worker above. The admission failure skips
    the store but takes the same depth and stack epilogue. -/
private def workerStep (word : BitVec 64) (m : Bytes)
    (out old depth sticky : BitVec 32) : Option Returned :=
  let base := old - 8
  let live := depth + 1
  if live.toNat > 256 ∨ base.toNat > old.toNat then
    some ⟨18, old, live - 1, 1, m⟩
  else
    let local7 := word
    let local6 := extracted local7
    let local5 := local6
    let local4 := local5
    let written := store 4 (resultSlot out) local4 m
    if written.1 then some ⟨0, old, live - 1, sticky, written.2⟩ else none

private def fallsThrough (status : BitVec 32) : Bool :=
  !(status == -1) && !(status == 1) && !(status == 2) && !(status == 3) &&
  !(status == 4) && !(status == 5) && !(status == 6) && !(status == 7) &&
  !(status == 8) && status == 0

/-- The wrapper restores global 0 before testing status. Only a fall-through
    reaches the load. A trap or an unsupported import path has no answer. -/
private def invoke (word : BitVec 64) (m : Bytes) (old depth sticky : BitVec 32) :
    Option Answer :=
  if 8 ≤ old.toNat then
    let base := old - 8
    (workerStep word m base base depth sticky).bind fun t =>
      if fallsThrough t.status then
        (load 4 (resultSlot base) t.mem).bind fun value =>
          some ⟨value, old, t.depth, t.sticky, t.mem⟩
      else none
  else none

-- Keep the output symbolic while reducing the two control-flow blocks.
-- The result is recovered by the frame load/store theorem, without
-- expanding the individual byte writes during definitional equality.
private theorem worker_first (word : BitVec 64) (m : Bytes) :
    workerStep word m 131064 131064 0 0 =
      some ⟨0,131064,0,0,(store 4 slot (extracted word) m).2⟩ := by
  have safe : ¬(((0 : BitVec 32) + 1).toNat > 256 ∨
      ((131064 : BitVec 32) - 8).toNat > (131064 : BitVec 32).toNat) := by decide
  have restored : ((0 : BitVec 32) + 1) - 1 = 0 := by decide
  have written := (load_store (pages := 4) (a := resultSlot 131064)
    (by decide) (extracted word) m).1
  simp only [workerStep, ite_eq_right safe, written, ↓reduceIte, restored, slot]

private theorem invoke_first (word : BitVec 64) (m : Bytes) :
    invoke word m 131072 0 0 =
      some ⟨extracted word,131072,0,0,(store 4 slot (extracted word) m).2⟩ := by
  have room : 8 ≤ (131072 : BitVec 32).toNat := by decide
  have base : (131072 : BitVec 32) - 8 = 131064 := by decide
  have ok : fallsThrough 0 = true := by decide
  have loaded := (load_store (pages := 4) (a := resultSlot 131064)
    (by decide) (extracted word) m).2
  simp only [invoke, ite_eq_left room, base, worker_first, Option.bind_some,
    ite_eq_left ok, slot, loaded]

def run (raw : Raw) (m : Bytes) : Option Answer :=
  (scan raw).bind fun word => invoke word (install m) 131072 0 0

def Isolated (before after : Bytes) : Prop :=
  ∀ i, i < 131064 ∨ 131072 ≤ i → after i = before i

/-- One successful return with the three initial globals restored. Only the
    wrapper's result slot can change after data initialization. -/
def Certified (text raw name : Raw) : Prop :=
  text = source ∧ name = symbol ∧
  ∀ m : Bytes, ∃ after, run raw m = some ⟨sourceMain,131072,0,0,after⟩ ∧
    Isolated (install m) after ∧ TextPool.read 4 pool after carrier = some literal

theorem certifies {text raw name : Raw} (checked : check text raw name = true) :
    Certified text raw name := by
  simp only [check, Bool.and_eq_true, decide_eq_true_eq] at checked
  obtain ⟨⟨spelled, named⟩, scanned⟩ := checked
  refine ⟨spelled, named, ?_⟩
  intro m
  let before := install m
  let after := (store 4 slot (extracted carrier) before).2
  have fits : Fits 4 slot := by decide
  refine ⟨after, ?_, ?_, ?_⟩
  · have length : sourceMain = extracted carrier := (extracted_length (initialized m)).symm
    simp only [run, scanned, Option.bind_some, length]
    exact invoke_first carrier before
  · intro i away
    exact byte_isolation fits (extracted carrier) before i away
  · have apart : pool.base + pool.size ≤ slot.frame.first ∨ slot.frame.stop ≤ pool.base := by decide
    exact (TextPool.read_after_store fits apart (extracted carrier) before carrier).trans
      (initialized m)

#print axioms initialized
#print axioms extracted_length
#print axioms certifies

end FrameMemory.LiteralExport
