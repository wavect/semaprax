/- Append after Source.lean. A non-reentrant host can throw or return.
   Neither response can write the depth global or call back into Wasm. -/
namespace SelectorHost
open Reachable (W32 W64 decodeInstr)
open SelectorModule (Bytes readSection sized u32)
open SelectorStatus (Site Outcome)

inductive Response where
  | throws | returns
  deriving DecidableEq

structure Event where
  site : Site
  index : Nat
  code : W32
  depth : W32
  deriving DecidableEq

inductive Terminal where
  | returned (value : W64)
  | hostException
  | wasmTrap
  deriving DecidableEq

structure Trace where
  events : List Event
  depth : W32
  terminal : Terminal
  deriving DecidableEq

-- The original decoder compresses a complete conditional into one opcode.
-- Invert that decoding before using the bytes following the import.
theorem guard_bytes (bytes rest : Bytes)
    (decoded : decodeInstr bytes = some (.guard, rest)) :
    bytes = [0x04, 0x40, 0x41, 18, 0x10, 6, 0x00, 0x0b] ++ rest := by
  unfold Reachable.decodeInstr at decoded
  split at decoded <;> simp_all

-- Revisit both prologues in the same file. SelectorSource.accepts owns
-- section contents, signatures and body admission. No supplied offsets.
def guards (file : Bytes) : Option (Bytes × Bytes) := do
  let (_, r1) ← readSection 1 (file.drop 8)
  let (_, r2) ← readSection 2 r1
  let (_, r3) ← readSection 3 r2
  let (_, r4) ← readSection 6 r3
  let (_, r5) ← readSection 7 r4
  let (code, _) ← readSection 10 r5
  let (_, bodies) ← u32 code
  let (helper, afterHelper) ← sized bodies
  let (caller, _) ← sized afterHelper
  return ((caller.drop 16).take 8, (helper.drop 16).take 8)

def decoded (file : Bytes) : Bool :=
  match guards file with
  | none => false
  | some (c, h) => decodeInstr c == some (.guard, []) && decodeInstr h == some (.guard, [])

-- A throw does not resume the caller. A normal host return resumes at
-- the instruction immediately after call 6. Only unreachable; end is admitted.
def invoke (mode : Response) (event : Event) (bytes : Bytes) : Option Trace := do
  let 4 :: 64 :: 65 :: code :: 16 :: index :: suffix := bytes | none
  if index != event.index || BitVec.ofNat 32 code != event.code then none else
  let stop ← match mode with
    | .throws => some Terminal.hostException
    | .returns => match suffix with
      | [0, 11] => some Terminal.wasmTrap
      | _ => none
  return ⟨[event], event.depth, stop⟩

def run (file : Bytes) (mode : Response) (depth : W32) : Option Trace := do
  let status ← SelectorStatus.run file depth
  let (caller, helper) ← guards file
  match status with
  | .returned value d => return ⟨[], d, .returned value⟩
  | .failed site index code d =>
    invoke mode ⟨site, index, code, d⟩ (match site with
      | .caller => caller
      | .helper => helper)

def failure (mode : Response) (site : Site) (d : W32) : Trace :=
  ⟨[⟨site, 6, 18, d⟩], d, match mode with
    | .throws => .hostException
    | .returns => .wasmTrap⟩

def expected (answer : W64) (mode : Response) (d : W32) : Trace :=
  if d.toNat < 255 ∨ d.toNat = 4294967295 then ⟨[], d, .returned answer⟩
  else if d.toNat = 255 then failure mode .helper 257
  else failure mode .caller (d + 1)

theorem refused (file : Bytes) (mode : Response) (d : W32)
    (invalid : SelectorModule.extract file = none) : run file mode d = none := by
  simp [run, SelectorStatus.run, invalid]

theorem bound (source file : Bytes) (g : GraphExpr.Expr) (a b : Nat)
    (admitted : SelectorSource.accepts source file g a b = true)
    (blocks : decoded file = true) (mode : Response) (d : W32) :
    run file mode d = some (expected
      (GraphExpr.evaluate g (BitVec.ofNat 64 a) (BitVec.ofNat 64 b)) mode d) := by
  have status := (SelectorSource.bound source file g a b admitted 0 0 d).2.2.2.1
  rw [SelectorStatus.partition] at status
  unfold decoded at blocks
  cases lookup : guards file with
  | none => simp [lookup] at blocks
  | some pair =>
    obtain ⟨caller, helper⟩ := pair
    simp only [lookup, Bool.and_eq_true, beq_iff_eq] at blocks
    have hc := guard_bytes _ _ blocks.1
    have hh := guard_bytes _ _ blocks.2
    rw [hc, hh] at lookup
    by_cases ok : d.toNat < 255 ∨ d.toNat = 4294967295
    · rw [ite_eq_left ok] at status
      simp [run, status, lookup, expected, ok]
    · rw [ite_eq_right ok] at status
      by_cases last : d.toNat = 255
      · rw [ite_eq_left last] at status
        cases mode <;> simp [run, status, lookup, expected, last, invoke, failure]
      · rw [ite_eq_right last] at status
        cases mode <;> simp [run, status, lookup, expected, ok, last, invoke, failure]

example : decodeInstr [4, 64, 65, 18, 16, 6, 1, 11] = none := by decide
example : invoke .returns ⟨.caller, 6, 18, 257⟩ [4, 64, 65, 18, 16, 6, 1, 11] =
    none := by decide

#print axioms guard_bytes
#print axioms refused
#print axioms bound
end SelectorHost
