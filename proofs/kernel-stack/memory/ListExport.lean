import Frame
import ListCell

/-!
  One fresh, validated memory32 instance, exclusive access, sufficient engine
  stack, no outside writes or re-entry. No data segments. The first page and
  any newly acquired page are zero-filled. The grow answer is an input.
  Stop at the terminal import, without assuming how the host reports it.

  The accepted file is the canonical encoding of the closed program below.
  Types are statically fixed by that program. The partial machine represents
  stack values by unsigned bits. No malformed-file execution, unrelated
  source, receipt graph, repeated entry or external engine refinement claim.
-/
namespace FrameMemory.ListExport

set_option maxRecDepth 16384
set_option maxHeartbeats 6000000

abbrev Raw := List Nat
private def ascii (s : String) : Raw := s.toList.map Char.toNat

def source : Raw := ascii (
  "module aff.core;\n\n@id(\"aff.main\")\nfn main() -> i64\n{\n" ++
  "    let list = list_cons(42, list_nil());\n" ++
  "    match list_uncons(list) { ListStep::Nil {} => 0, ListStep::Cons { head, tail } => head, }\n}\n")

def symbol : Raw := ascii "semaprax_main"

/-- Source denotation in list values, independent of addresses and tags. -/
def sourceMain : BitVec 64 :=
  let items : List (BitVec 64) := 42 :: []
  match items with
  | [] => 0
  | head :: _ => head

-- A finite write log over zero bytes. Newest first, widths in bytes.
structure Write where
  addr : Nat
  width : Nat
  value : Nat
  deriving DecidableEq

private def byteAt : List Write → Nat → Nat
  | [], _ => 0
  | w :: ws, i =>
    if w.addr ≤ i ∧ i < w.addr + w.width then
      (w.value / 256 ^ (i - w.addr)) % 256
    else byteAt ws i

def memory (ws : List Write) : Bytes := fun i =>
  ⟨byteAt ws i % 256, Nat.mod_lt _ (by decide)⟩

private def readLE (ws : List Write) : Nat → Nat → Nat
  | 0, _ => 0
  | n + 1, i => (memory ws i).val + 256 * readLE ws n (i + 1)

private structure State where
  locals : Raw
  stack : Raw
  globals : Raw
  pages : Nat
  writes : List Write
  grows : Nat
  exited : Bool

private def push (s : State) (n : Nat) : State := { s with stack := n :: s.stack }

private def binary (s : State) (f : Nat → Nat → Nat) : Option State := do
  let y :: x :: tail := s.stack | none
  return { s with stack := f x y :: tail }

private def accessMem (s : State) (storeOp : Bool) (width align off : Nat) : Option State := do
  guard (2 ^ align ≤ width)
  if storeOp then
    let x :: p :: tail := s.stack | none
    guard (p + off + width ≤ s.pages * 65536)
    return { s with stack := tail, writes := ⟨p + off, width, x⟩ :: s.writes }
  else
    let p :: tail := s.stack | none
    guard (p + off + width ≤ s.pages * 65536)
    return { s with stack := readLE s.writes width (p + off) :: tail }

-- All indices and memargs in these fragments occupy one byte. Only
-- the specific encodings of larger and negative constants below occur.
private def walk (grant : Bool) : Raw → State → Option State
  | [], s => some s
  | 0x20 :: i :: rest, s => do
    let x ← s.locals[i]?
    walk grant rest (push s x)
  | 0x21 :: i :: rest, s => do
    let x :: tail := s.stack | none
    guard (i < s.locals.length)
    walk grant rest { s with stack := tail, locals := s.locals.set i x }
  | 0x22 :: i :: rest, s => do
    let x :: _ := s.stack | none
    guard (i < s.locals.length)
    walk grant rest { s with locals := s.locals.set i x }
  | 0x23 :: i :: rest, s => do
    let x ← s.globals[i]?
    walk grant rest (push s x)
  | 0x24 :: i :: rest, s => do
    let x :: tail := s.stack | none
    guard (i < s.globals.length)
    walk grant rest { s with stack := tail, globals := s.globals.set i x }
  | 0x41 :: 128 :: 128 :: 4 :: rest, s => walk grant rest (push s 65536)
  | 0x41 :: 128 :: 192 :: 0 :: rest, s => walk grant rest (push s 8192)
  | 0x41 :: 128 :: 2 :: rest, s => walk grant rest (push s 256)
  | 0x41 :: 112 :: rest, s => walk grant rest (push s 4294967280)
  | 0x41 :: 127 :: rest, s => walk grant rest (push s 4294967295)
  | 0x41 :: n :: rest, s | 0x42 :: n :: rest, s => do
    guard (n < 64)
    walk grant rest (push s n)
  | 0x45 :: rest, s => do
    let x :: tail := s.stack | none
    walk grant rest { s with stack := (if x = 0 then 1 else 0) :: tail }
  | 0x46 :: rest, s => (binary s fun a b => if a = b then 1 else 0).bind (walk grant rest)
  | 0x49 :: rest, s => (binary s fun a b => if a < b then 1 else 0).bind (walk grant rest)
  | 0x4b :: rest, s => (binary s fun a b => if a > b then 1 else 0).bind (walk grant rest)
  | 0x4f :: rest, s => (binary s fun a b => if a ≥ b then 1 else 0).bind (walk grant rest)
  | 0x6a :: rest, s => (binary s fun a b => (a + b) % 4294967296).bind (walk grant rest)
  | 0x6b :: rest, s => (binary s fun a b => (a + 4294967296 - b) % 4294967296).bind (walk grant rest)
  | 0x72 :: rest, s => (binary s (· ||| ·)).bind (walk grant rest)
  | 0x76 :: rest, s => (binary s fun a b => a >>> (b % 32)).bind (walk grant rest)
  | 0x1b :: rest, s => do
    let c :: y :: x :: tail := s.stack | none
    walk grant rest { s with stack := (if c = 0 then y else x) :: tail }
  | 0x28 :: a :: o :: rest, s => (accessMem s false 4 a o).bind (walk grant rest)
  | 0x29 :: a :: o :: rest, s => (accessMem s false 8 a o).bind (walk grant rest)
  | 0x36 :: a :: o :: rest, s => (accessMem s true 4 a o).bind (walk grant rest)
  | 0x37 :: a :: o :: rest, s => (accessMem s true 8 a o).bind (walk grant rest)
  | 0x3f :: 0 :: rest, s => walk grant rest (push s s.pages)
  | 0x40 :: 0 :: rest, s => do
    let 1 :: tail := s.stack | none
    -- The allocator requests exactly one page, and the final-cursor
    -- guard precludes a request at the memory32 maximum. With a bounded
    -- write history the newly exposed page already reads as zero.
    guard (0 < s.pages ∧ s.pages < 65536)
    let answer := if grant then s.pages else 4294967295
    let pages := if grant then s.pages + 1 else s.pages
    walk grant rest { s with stack := answer :: tail, pages := pages, grows := s.grows + 1 }
  | _, _ => none
termination_by structural code => code

-- Pair each control construct's encoding with its action. The only br 1
-- appears in an if directly inside the worker's void block.
private structure Fragment where
  code : Raw
  act : Bool → State → Option State

private def linear (code : Raw) : Fragment := ⟨code, fun grant => walk grant code⟩

private def chain (a b : Fragment) : Fragment :=
  ⟨a.code ++ b.code, fun g s => do
    let t ← a.act g s
    if t.exited then return t else b.act g t⟩

local infixr:65 " ⨟ " => chain

private def branch (ty : Nat) (yes : Fragment) (no : Option Fragment := none) : Fragment :=
  let other := match no with
    | none => []
    | some alt => 0x05 :: alt.code
  ⟨[0x04,ty] ++ yes.code ++ other ++ [0x0b], fun g s => do
    let flag :: tail := s.stack | none
    let t := { s with stack := tail }
    if flag = 0 then
      match no with
      | none => some t
      | some alt => alt.act g t
    else yes.act g t⟩

private def stopBlock : Fragment :=
  ⟨[0x0c,1], fun _ s => do
    guard s.stack.isEmpty
    return { s with exited := true }⟩

private def failIf (status : Nat) : Fragment :=
  branch 0x40 (linear [0x41,status,0x21,3] ⨟ stopBlock)

private def enter := linear [0x23,0,0x21,1, 0x20,1,0x41,32,0x6b,0x22,2,0x24,0, 0x41,0,0x21,3]
private def leave := linear [0x23,1,0x41,1,0x6b,0x24,1, 0x20,1,0x24,0, 0x20,3]
private def admission :=
  linear [0x23,1,0x41,1,0x6a,0x24,1,0x23,1,0x41,128,2,0x4b,0x20,2,0x20,1,0x4b,0x72] ⨟
  branch 0x40 (linear [0x41,1,0x24,2,0x41,18,0x21,3] ⨟ stopBlock)

-- Compare the page index of the aligned cell with memory.size. Avoid
-- converting 65536 pages to a byte count in a wrapping i32.
private def growthCode : Raw := [0x23,3,0x41,16,0x76,0x3f,0,0x4f]

/-- Run the allocator's actual straight-line fragment, with the heap cursor
    in global 3. No pages are allocated by the probe. -/
def growthProbe (cursor pages : Nat) : Option Raw := do
  let s ← walk true growthCode ⟨[], [], [0,0,0,cursor], pages, [], 0, false⟩
  return s.stack

/-- After the separate final-address guard, growth is requested exactly
    when the full cell will not fit, even at the memory32 maximum. -/
theorem growth_exact (cursor pages : Nat) (aligned : cursor % 16 = 0) :
    growthProbe cursor pages = some [if cursor + 16 > pages * 65536 then 1 else 0] := by
  have step : growthProbe cursor pages = some [if cursor >>> 16 ≥ pages then 1 else 0] := by
    rfl
  rw [step, Nat.shiftRight_eq_div_pow]
  have width : 2 ^ 16 = 65536 := by decide
  rw [width]
  split <;> split <;> first | rfl | omega

example : growthProbe 65520 1 = some [0] := by decide
example : growthProbe 65536 1 = some [1] := by decide
example : growthProbe 4294967264 65536 = some [0] := by decide
-- The former left shift loses the high bit at full capacity.
example : (65536 * 65536) % 4294967296 = 0 := by decide

private def lengthCode : Raw := [0x41,0,0x20,8,0x28,2,8,0x20,8,0x45,0x1b]
private def allocate :=
  linear [0x42,42,0x21,7,0x41,0,0x21,8] ⨟
  linear (lengthCode ++ [0x41,128,192,0,0x4f]) ⨟ failIf 19 ⨟
  linear [0x23,3,0x41,112,0x4f] ⨟ failIf 20 ⨟
  linear growthCode ⨟
  branch 0x7f (linear [0x41,1,0x40,0,0x41,127,0x46]) (some (linear [0x41,0])) ⨟
  failIf 20 ⨟
  linear ([0x23,3,0x20,7,0x37,3,0, 0x23,3] ++ lengthCode ++
    [0x41,1,0x6a,0x36,2,8, 0x23,3,0x20,8,0x36,2,12,
     0x23,3,0x21,6,0x23,3,0x41,16,0x6a,0x24,3])

private def uncons :=
  linear [0x20,6,0x21,9,0x20,9,0x21,11,
    0x20,2,0x42,0,0x37,0,8, 0x20,2,0x42,0,0x37,0,16, 0x20,2,0x42,0,0x37,0,24,0x20,11] ⨟
  branch 0x40 (linear [0x20,2,0x41,8,0x6a,0x41,1,0x36,2,0,
    0x20,2,0x41,8,0x6a,0x20,11,0x29,3,0,0x37,3,8,
    0x20,2,0x41,8,0x6a,0x20,11,0x28,2,12,0x36,2,16])

private def tag : Raw := [0x20,2,0x41,8,0x6a,0x28,2,0]
private def matchStep :=
  linear (tag ++ [0x41,2,0x4f]) ⨟ failIf 127 ⨟
  linear (tag ++ [0x41,0,0x46]) ⨟
  branch 0x40 (linear [0x42,0,0x21,12,0x20,12,0x21,10])
    (some (linear (tag ++ [0x41,1,0x46]) ⨟
      branch 0x40 (linear [0x20,2,0x41,16,0x6a,0x29,3,0,0x21,13,
        0x20,2,0x41,24,0x6a,0x28,2,0,0x21,14,0x20,13,0x21,15,0x20,15,0x21,10])
        (some (linear [0])))) ⨟
  linear [0x20,10,0x21,5,0x20,5,0x21,4,0x20,0,0x20,4,0x37,3,0]

private def blockBody := admission ⨟ allocate ⨟ uncons ⨟ matchStep
private def workerTypes : Raw := [127,127,127,126,126,127,126,127,127,126,127,126,126,127,126]
private def worker : Raw :=
  [workerTypes.length] ++ workerTypes.flatMap (fun t => [1,t]) ++ enter.code ++
  [0x02,0x40] ++ blockBody.code ++ [0x0b] ++ leave.code ++ [0x0b]

private def wrapperStart :=
  linear [0x41,128,128,4,0x24,3,0x23,0,0x22,0,0x41,8,0x49] ⨟
  branch 0x40 (linear [0]) ⨟
  linear [0x20,0,0x41,8,0x6b,0x22,1,0x24,0,0x20,1]
private def wrapperReturn := linear [0x21,2,0x20,0,0x24,0]
private def readResult := linear [0x20,1,0x29,3,0]

-- Arithmetic failures would call other imports. Their bytes are checked
-- even though neither resource outcome can select one of these arms.
private def hi : Raw := [255,255,255,255,255,255,255,255,255,0]
private def lo : Raw := [128,128,128,128,128,128,128,128,128,127]
private def arithmetic (status target : Nat) (a b : Raw) : Fragment :=
  linear [0x20,2,0x41,status,0x46] ⨟
  branch 0x40 (linear ([0x42] ++ a ++ [0x42] ++ b ++ [0x10,target,0x1a,0]))
private def traps :=
  linear [0x20,2,0x41,127,0x46] ⨟ branch 0x40 (linear [0]) ⨟
  arithmetic 1 0 hi [1] ⨟ arithmetic 2 1 lo [1] ⨟ arithmetic 3 2 hi [2] ⨟
  arithmetic 4 3 [1] [0] ⨟ arithmetic 5 3 lo [127] ⨟
  arithmetic 6 4 [1] [0] ⨟ arithmetic 7 4 lo [127] ⨟
  linear [0x20,2,0x41,8,0x46] ⨟ branch 0x40 (linear ([0x42] ++ lo ++ [0x10,5,0x1a,0])) ⨟
  linear [0x20,2,0x45]

private def wrapper : Raw :=
  [3,1,127,1,127,1,127] ++ wrapperStart.code ++ [0x10,7] ++ wrapperReturn.code ++
  traps.code ++ [0x04,0x40,0x05,0x20,2,0x10,6,0,0x0b] ++ readResult.code ++ [0x0b]

-- Independent section construction. Only the closed code section and its
-- two bodies require two-byte unsigned lengths. No other sections allowed.
private def vec (xs : Raw) : Raw :=
  if xs.length < 128 then xs.length :: xs
  else (128 + xs.length % 128) :: xs.length / 128 :: xs

private def host (field : String) (index : Nat) : Raw :=
  vec (ascii "env") ++ vec (ascii field) ++ [0,index]

private def imports : Raw :=
  [7] ++ host "spx_add" 0 ++ host "spx_sub" 0 ++ host "spx_mul" 0 ++
  host "spx_div" 0 ++ host "spx_rem" 0 ++ host "spx_neg" 1 ++ host "spx_contract_fail" 2

private def types : Raw :=
  [5,0x60,2,126,126,1,126, 0x60,1,126,1,126, 0x60,1,127,0,
   0x60,1,127,1,127, 0x60,0,1,126]

private def globalInit (v : Raw) := [127,1,0x41] ++ v ++ [0x0b]
private def globals : Raw :=
  [4] ++ globalInit [128,128,4] ++ globalInit [0] ++ globalInit [0] ++ globalInit [128,128,4]

def moduleBytes : Raw :=
  [0,97,115,109,1,0,0,0,1] ++ vec types ++ [2] ++ vec imports ++
  [3] ++ vec [2,3,4] ++ [5] ++ vec [1,0,1] ++ [6] ++ vec globals ++
  [7] ++ vec ([1] ++ vec symbol ++ [0,8]) ++ [10] ++ vec ([2] ++ vec worker ++ vec wrapper)

def check (text raw name : Raw) : Bool :=
  decide (text = source) && decide (raw = moduleBytes) && decide (name = symbol)

inductive Observation where
  | returned (x : Nat)
  | contractFail (status : Nat)
  deriving DecidableEq

structure Answer where
  observation : Observation
  globals : Raw
  pages : Nat
  writes : List Write
  grows : Nat
  deriving DecidableEq

private def callWorker (g : Bool) (caller : State) : Option State := do
  let [ptr] := caller.stack | none
  let w ← enter.act g { caller with locals := ptr :: List.replicate workerTypes.length 0, stack := [] }
  let t ← blockBody.act g w
  guard t.stack.isEmpty
  let u ← leave.act g { t with exited := false }
  let [status] := u.stack | none
  return { u with locals := caller.locals, stack := [status] }

private def invoke (g : Bool) : Option Answer := do
  let init : State := ⟨[0,0,0], [], [65536,0,0,65536], 1, [], 0, false⟩
  let caller ← wrapperStart.act g init
  let back ← callWorker g caller
  let restored ← wrapperReturn.act g back
  let checked ← traps.act g restored
  let [isSuccess] := checked.stack | none
  let clean := { checked with stack := [] }
  if isSuccess = 0 then
    -- Else arm: local.get 2, call 6, unreachable. No result load.
    let arg ← walk g [0x20,2] clean
    let [status] := arg.stack | none
    return ⟨.contractFail status, arg.globals, arg.pages, arg.writes, arg.grows⟩
  else
    let done ← readResult.act g clean
    let [x] := done.stack | none
    return ⟨.returned x, done.globals, done.pages, done.writes, done.grows⟩

def run (raw : Raw) (grant : Bool) : Option Answer :=
  if raw = moduleBytes then invoke grant else none

/-- Full successful write trace, most recent first. Includes the worker's
    three private clears, initializer, head and tail extraction, and result. -/
def writes : List Write :=
  [⟨65528,8,42⟩, ⟨65520,4,0⟩, ⟨65512,8,42⟩, ⟨65504,4,1⟩,
   ⟨65520,8,0⟩, ⟨65512,8,0⟩, ⟨65504,8,0⟩,
   ⟨65548,4,0⟩, ⟨65544,4,1⟩, ⟨65536,8,42⟩]

theorem grow_success : invoke true =
    some ⟨.returned sourceMain.toNat, [65536,0,0,65552], 2, writes, 1⟩ := by decide +kernel

theorem grow_denied : invoke false =
    some ⟨.contractFail 20, [65536,0,0,65536], 1, [], 1⟩ := by decide +kernel

def finalHeap : ListCell.Heap := ⟨memory writes, 2, 65536, 65552⟩

-- Compare the two real i32 writes against the independent packed-word
-- model, including the zero tail. Frame writes below 65536 are retained.
def Related : Prop :=
  ListCell.Valid finalHeap ∧ ListCell.ListAt finalHeap 65536 [42] ∧
  ∃ h, ListCell.cons (ListCell.reset (memory []) 2 65536) 42 0 = (.allocated 65536, h) ∧
    h.next = finalHeap.next ∧ ListCell.readCell h 65536 = ListCell.readCell finalHeap 65536

theorem cell : Related := by
  have observed : ListCell.readCell finalHeap 65536 = some (42,1,0) := by decide +kernel
  obtain ⟨h, alloc, _, next, _, _, read, _, _⟩ :=
    ListCell.load_after_publish (h := ListCell.reset (memory []) 2 65536)
      (q := 0) (xs := []) (by decide) (by decide) rfl (by decide) 42
  refine ⟨by decide, ?_, h, alloc, next, read.trans observed.symm⟩
  exact ⟨by decide, by decide, 0, by decide, observed, rfl⟩

theorem no_capacity :
    ListCell.cons (ListCell.reset (memory []) 1 65536) 42 0 =
      (.exhausted, ListCell.reset (memory []) 1 65536) :=
  ListCell.exhaustion (xs := []) (by decide) rfl (by decide) (by decide) 42

def Certified (text raw name : Raw) : Prop :=
  text = source ∧ raw = moduleBytes ∧ name = symbol ∧
  (run raw true = some ⟨.returned sourceMain.toNat, [65536,0,0,65552], 2, writes, 1⟩ ∧ Related) ∧
  (run raw false = some ⟨.contractFail 20, [65536,0,0,65536], 1, [], 1⟩ ∧
    ListCell.cons (ListCell.reset (memory []) 1 65536) 42 0 =
      (.exhausted, ListCell.reset (memory []) 1 65536))

theorem certifies {text raw name : Raw} (checked : check text raw name = true) :
    Certified text raw name := by
  simp only [check, Bool.and_eq_true, decide_eq_true_eq] at checked
  obtain ⟨⟨rfl, rfl⟩, rfl⟩ := checked
  refine ⟨rfl, rfl, rfl, ⟨?_, cell⟩, ⟨?_, no_capacity⟩⟩
  · rw [run, ite_eq_left rfl, grow_success]
  · rw [run, ite_eq_left rfl, grow_denied]

#print axioms growth_exact
#print axioms grow_success
#print axioms grow_denied
#print axioms cell
#print axioms no_capacity
#print axioms certifies

end FrameMemory.ListExport
