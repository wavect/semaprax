/- Appended after the linked countdown proof and the extracted _main words.
   The entry uses absolute image PCs. The callee uses helper-relative PCs.
   This block models the live fields at BL and assumes the loader-provided
   guard and disjoint, aligned stack regions. No runtime call occurs here. -/
namespace LinkedEntry
open LinkedTransfer

def expected : List Nat :=
  [0xa9bd57f6, 0xa9014ff4, 0xa9027bfd, 0x910083fd, 0xd12743ff,
   0x90000028, 0xf9400508, 0xf9400108, 0xf81d83a8, 0x6f00e400,
   0xad0103e0, 0xad0203e0, 0x3d801be0, 0xa9077fff, 0x528b0868,
   0x72aa6a08, 0xb90023e8, 0x52800028, 0x4e080d01, 0x3c8283e1,
   0x910203e9, 0xf9001fe9, 0xb90043e8, 0x3c8443e0, 0x3c8543e0,
   0xb90073e8, 0x910083e0, 0x9101e3e2, 0x52800001 + argument*32, 0x94000095]

def immediate (i shift width : Nat) := (code.getD i 0) / 2^shift % 2^width
def target := address + 116 + 4 * immediate 29 0 26
def guardPage := ((address+20)/4096 + 4) * 4096
def stackCost := (128 - immediate 0 15 7) * 8 + immediate 4 10 12
def literal := immediate 28 5 16

theorem linked :
    code = expected ∧ address % 4 = 0 ∧ address + 120 < 2^64 ∧
    0 < argument ∧ argument < 65536 ∧ literal = argument ∧
    target = helperAddress ∧ guardPage + 8 = guardSlot ∧
    stackCost = 2560 ∧ immediate 17 5 16 = 1 ∧
    immediate 20 10 12 = 128 ∧ immediate 26 10 12 = 32 ∧ immediate 27 10 12 = 120 := by
  unfold helperAddress
  decide

structure Context where
  frame : MachineFrame.State
  magic : Nat
  quota : Nat
  version : Nat
  arena : Nat
  capacity : Nat
  count : Nat
  callerGuard : Nat
  callerLR : Nat

/-- Block semantics for the exact entry sequence. The first STP and SUB
allocate the stack. The zero stores clear offsets 32–127 before the word
and vector stores. The arena count at +68 is cleared again by STUR Q0.
The helper may write its result at +120. -/
def initial (s : MachineFrame.State) : Context :=
  let sp := s.sp - stackCost
  let q0 := 0
  let magic := immediate 14 5 16 + 65536 * immediate 15 5 16
  let w8 := immediate 17 5 16
  let q1 := (w8,w8)
  let x9 := sp + immediate 20 10 12
  let x0 := sp + immediate 26 10 12
  let x2 := sp + immediate 27 10 12
  let x30 := address + 116 + 4
  let frame := {s with pc := if target = helperAddress then 0 else target - helperAddress, sp, x0, x1 := literal, x2,
                       x8 := w8, x9, x29 := s.sp - 16, x30, depth := w8,
                       gotPage := guardPage, output := some 0}
  {frame, magic, quota := q1.1, version := q1.2, arena := x9,
   capacity := w8, count := q0, callerGuard := s.canary, callerLR := s.x30}

def execute (s : MachineFrame.State) : Option Context :=
  if s.pc = address ∧ code = expected then some (initial s) else none

theorem handoff (s : MachineFrame.State) (pc : s.pc = address)
    (space : 2560 ≤ s.sp) (top : s.sp < 2^64) (aligned : s.sp % 16 = 0) :
    execute s = some (initial s) ∧ (initial s).frame.pc = 0 ∧
    (initial s).frame.sp = s.sp - 2560 ∧ (initial s).frame.sp % 16 = 0 ∧
    (initial s).frame.x0 = (initial s).frame.sp + 32 ∧
    (initial s).frame.x1 = argument ∧ (initial s).frame.x2 = (initial s).frame.sp + 120 ∧
    (initial s).frame.x30 = address + 120 ∧ (initial s).frame.depth = 1 ∧
    (initial s).frame.output = some 0 ∧ (initial s).capacity = 1 ∧ (initial s).count = 0 ∧
    (initial s).arena = (initial s).frame.sp + 128 ∧
    (initial s).arena + 0x548 ≤ s.sp - 56 ∧
    (initial s).magic = 0x53505843 ∧ (initial s).quota = 1 ∧ (initial s).version = 1 ∧
    (initial s).callerGuard = s.canary ∧ (initial s).callerLR = s.x30 := by
  obtain ⟨words, _, _, _, _, arg, jump, _, cost, one, arena, ctx, out⟩ := linked
  have magic : immediate 14 5 16 + 65536 * immediate 15 5 16 = 0x53505843 := by decide
  simp [execute, pc, words, initial, jump, cost, arg, one, arena, ctx, out, magic]
  omega

theorem arena_ready (s : MachineFrame.State) (pc : s.pc = address)
    (space : 2560 ≤ s.sp) (top : s.sp < 2^64) (aligned : s.sp % 16 = 0) :
    (initial s).capacity = 1 ∧ (initial s).count = 0 ∧ (initial s).arena ≠ 0 := by
  obtain ⟨_, _, _, _, _, _, _, _, _, _, cap, count, arena, _⟩ :=
    handoff s pc space top aligned
  exact ⟨cap, count, by rw [arena]; omega⟩

private theorem specialize (e : MachineFrame.State) (token n returnPC sp : Nat)
    (nz : token ≠ 0) (width : token < 2^32) (epc : e.pc = 0)
    (esp : e.sp = sp) (ealign : e.sp % 16 = 0)
    (arg : e.x1 = n) (lr : e.x30 = returnPC) (depth : e.depth = 1)
    (out : e.output = some 0) (small : n < 65536)
    (space : 1120 * (min n 255 + 1) ≤ sp) (top : sp < 2^64)
    (stable : e.currentCanary = e.canary) :
    ∃ f : MachineFrame.State, f.pc = returnPC ∧ f.sp = sp ∧ f.depth = 1 ∧
      ((Countdown.Frame n 1 .success 1 (some 0) ∧
        MachineRun n 1 e f ∧ f.x0 = 0 ∧ f.output = some 0) ∨
       (Countdown.Frame n 1 .depthFailure 1 none ∧
        FailureRun token 255 e f ∧ f.x0 = token ∧ f.output = some 0)) := by
  have run := linked_countdown e token nz width epc
    (by omega) (by omega) (by omega) (by rw [arg, depth, esp]; omega)
    (by omega) ealign stable
  rw [arg, depth, esp, lr, out] at run
  exact run

theorem countdown (s : MachineFrame.State) (token : Nat) (nz : token ≠ 0)
    (width : token < 2^32) (pc : s.pc = address)
    (space : 2560 + 1120 * (min argument 255 + 1) ≤ s.sp)
    (top : s.sp < 2^64) (align : s.sp % 16 = 0)
    (stable : s.currentCanary = s.canary) :
    ∃ f : MachineFrame.State, f.pc = address + 120 ∧ f.sp = s.sp - 2560 ∧ f.depth = 1 ∧
      ((Countdown.Frame argument 1 .success 1 (some 0) ∧
        MachineRun argument 1 (initial s).frame f ∧ f.x0 = 0 ∧ f.output = some 0) ∨
       (Countdown.Frame argument 1 .depthFailure 1 none ∧
        FailureRun token 255 (initial s).frame f ∧ f.x0 = token ∧ f.output = some 0)) := by
  have lower : 2560 ≤ s.sp := by omega
  have avail : 1120 * (min argument 255 + 1) ≤ s.sp-2560 := by omega
  have upper : s.sp-2560 < 2^64 := by omega
  have h := handoff s pc lower top align
  have small : argument < 65536 := linked.2.2.2.2.1
  exact specialize (initial s).frame token argument (address+120) (s.sp-2560)
    nz width h.2.1 h.2.2.1 h.2.2.2.1 h.2.2.2.2.2.1 h.2.2.2.2.2.2.2.1
    h.2.2.2.2.2.2.2.2.1 h.2.2.2.2.2.2.2.2.2.1 small avail upper stable

#print axioms linked
#print axioms handoff
#print axioms arena_ready
#print axioms countdown
end LinkedEntry
