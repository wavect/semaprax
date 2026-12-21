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

-- A left inverse on the image of decodeInstr. The synthetic body marker
-- and unsupported immediates never occur in a successful decode.
private def encoding : Reachable.Instr → Bytes
  | .getGlobal => [35, 0]
  | .setGlobal => [36, 0]
  | .const32 n => if n == 256 then [65, 128, 2] else [65, n.toNat]
  | .add32 => [106]
  | .sub32 => [107]
  | .gtU32 => [75]
  | .guard => [4, 64, 65, 18, 16, 6, 0, 11]
  | .getArg second => [32, if second then 1 else 0]
  | .setTmp => [33, 2]
  | .getTmp => [32, 2]
  | .body => []

private theorem instruction_bytes {bytes rest : Bytes} {i : Reachable.Instr}
    (parsed : decodeInstr bytes = some (i, rest)) :
    bytes = encoding i ++ rest := by
  unfold Reachable.decodeInstr at parsed
  split at parsed <;> simp_all <;> rw [← parsed.1] <;> rfl

private theorem program_bytes {fuel : Nat} {bytes : Bytes} {ops : List Reachable.Instr}
    (parsed : Reachable.decodeOps fuel bytes = some ops) :
    bytes = ops.flatMap encoding := by
  induction fuel generalizing bytes ops with
  | zero => cases bytes <;> simp_all [Reachable.decodeOps]
  | succ fuel ih =>
    cases bytes with
    | nil =>
      rw [Reachable.decodeOps] at parsed
      cases Option.some.inj parsed
      rfl
    | cons b bs =>
      rw [Reachable.decodeOps] at parsed <;> try simp
      obtain ⟨⟨op, rest⟩, first, tail⟩ := Option.bind_eq_some_iff.mp parsed
      obtain ⟨more, next, result⟩ := Option.bind_eq_some_iff.mp tail
      cases Option.some.inj result
      rw [instruction_bytes first, ih next]
      rfl

private theorem main_guard {main : Bytes} {a b : Nat}
    (parsed : SelectorModule.decodeMain main = some (a, b)) :
    (main.drop 16).take 8 = encoding .guard := by
  unfold SelectorModule.decodeMain at parsed
  split at parsed
  · contradiction
  obtain ⟨pre, entry, ok⟩ := Option.bind_eq_some_iff.mp parsed
  split at ok
  · split at ok
    · contradiction
    · rename_i valid
      simp at valid
      rw [valid.1.1.1] at entry
      have bytes := congrArg (List.drop 13) (program_bytes entry)
      rw [List.drop_take, List.drop_drop] at bytes
      exact bytes
  · contradiction

private theorem checked_section {tag : Nat} {payload input rest : Bytes}
    (ok : SelectorModule.expect tag payload input = some rest) :
    readSection tag input = some (payload, rest) := by
  unfold SelectorModule.expect at ok
  obtain ⟨⟨actual, tail⟩, sectionRead, ok⟩ := Option.bind_eq_some_iff.mp ok
  split at ok <;> simp_all

-- Follow the very same section and body reads as extract. The caller
-- prologue follows from decoding main, the helper from translation.
theorem decoded_of_translation {file : Bytes} {g : GraphExpr.Expr} {a b : Nat}
    (accepted : SelectorTranslation.accepts file g a b = true) :
    decoded file = true := by
  simp only [SelectorTranslation.accepts, Bool.and_eq_true, beq_iff_eq] at accepted
  have parsed := accepted.2
  unfold SelectorModule.extract at parsed
  split at parsed
  · contradiction
  split at parsed
  · contradiction
  obtain ⟨r1, t, parsed⟩ := Option.bind_eq_some_iff.mp parsed
  obtain ⟨r2, i, parsed⟩ := Option.bind_eq_some_iff.mp parsed
  obtain ⟨r3, f, parsed⟩ := Option.bind_eq_some_iff.mp parsed
  obtain ⟨r4, gl, parsed⟩ := Option.bind_eq_some_iff.mp parsed
  obtain ⟨r5, e, parsed⟩ := Option.bind_eq_some_iff.mp parsed
  obtain ⟨⟨code, beyond⟩, c, parsed⟩ := Option.bind_eq_some_iff.mp parsed
  obtain ⟨⟨count, bodies⟩, n, parsed⟩ := Option.bind_eq_some_iff.mp parsed
  dsimp only at parsed
  split at parsed
  · contradiction
  obtain ⟨⟨helper, afterHelper⟩, h, parsed⟩ := Option.bind_eq_some_iff.mp parsed
  obtain ⟨⟨main, afterMain⟩, m, parsed⟩ := Option.bind_eq_some_iff.mp parsed
  obtain ⟨⟨wrapper, rest⟩, _, parsed⟩ := Option.bind_eq_some_iff.mp parsed
  obtain ⟨⟨x, y⟩, call, parsed⟩ := Option.bind_eq_some_iff.mp parsed
  dsimp only at parsed
  split at parsed
  · contradiction
  have helperEq := (Prod.mk.inj (Prod.mk.inj (Option.some.inj parsed)).2).1
  have helperGuard : (helper.drop 16).take 8 = encoding .guard := by
    rw [helperEq, SelectorRoundTrip.helper, List.append_assoc]
    rfl
  simp [decoded, guards, checked_section t, checked_section i, checked_section f,
    checked_section gl, checked_section e, c, n, h, m, main_guard call, helperGuard]
  decide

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

-- A malformed helper can survive section extraction but never executes.
theorem undecodable (file : Bytes) (mode : Response) (d : W32)
    (invalid : (SelectorModule.extract file).bind
      (fun p => SelectorStack.decode p.1 p.2.1) = none) : run file mode d = none := by
  cases parsed : SelectorModule.extract file with
  | none => exact refused file mode d parsed
  | some parts =>
    obtain ⟨wrapper, helper, x, y⟩ := parts
    simp [parsed] at invalid
    simp [run, SelectorStatus.run, parsed, invalid]

theorem bound (source file : Bytes) (g : GraphExpr.Expr) (a b : Nat)
    (admitted : SelectorSource.accepts source file g a b = true)
    (mode : Response) (d : W32) :
    run file mode d = some (expected
      (GraphExpr.evaluate g (BitVec.ofNat 64 a) (BitVec.ofNat 64 b)) mode d) := by
  have status := (SelectorSource.bound source file g a b admitted 0 0 d).2.2.2.1
  have blocks := decoded_of_translation (Bool.and_eq_true_iff.mp admitted).2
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
#print axioms decoded_of_translation
#print axioms refused
#print axioms undecodable
#print axioms bound
end SelectorHost
