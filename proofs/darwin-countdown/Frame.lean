import Std

/-! Linked helper entry and guard/return subset. PCs are helper-relative;
stack saves and the canary/GOT are explicit disjoint modeled locations. -/
namespace MachineFrame

structure State where
  pc : Nat
  sp : Nat
  x0 : Nat
  x1 : Nat
  x2 : Nat
  x8 : Nat
  x9 : Nat
  x18 : Nat
  x19 : Nat
  x20 : Nat
  x21 : Nat
  x22 : Nat
  x27 : Nat
  x28 : Nat
  x29 : Nat
  x30 : Nat
  depth : Nat
  slot : Nat
  output : Option Nat
  canary : Nat
  currentCanary : Nat
  gotPage : Nat
  guardPointer : Nat
  savedCanary : Nat
  saved19 : Nat
  saved20 : Nat
  saved21 : Nat
  saved22 : Nat
  saved27 : Nat
  saved28 : Nat
  saved29 : Nat
  saved30 : Nat
  flag : Bool
  deriving Repr

def words : List (Nat × Nat) :=
  [(0x0,0xa9bc6ffc), (0x4,0xa90157f6), (0x8,0xa9024ff4),
   (0xc,0xa9037bfd), (0x10,0x9100c3fd), (0x14,0xd11083ff),
   (0x18,0xaa0203f3), (0x1c,0xaa0003f4), (0x20,0x90000028),
   (0x24,0xf9400508), (0x28,0xf9400108), (0x2c,0xf81c83a8),
   (0x30,0xb9405008), (0x34,0x7104011f), (0x38,0x540003e3),
   (0x84,0xf85c83a8), (0x88,0x90000029), (0x8c,0xf9400529),
   (0x90,0xf9400129), (0x94,0xeb08013f), (0x98,0x54000921),
   (0x9c,0x911083ff), (0xa0,0xa9437bfd), (0xa4,0xa9424ff4),
   (0xa8,0xa94157f6), (0xac,0xa8c46ffc), (0xb0,0xd65f03c0)]

def fetch (code : List (Nat × Nat)) (pc : Nat) : Option Nat :=
  (code.find? (fun p => p.1 == pc)).map Prod.snd

def step (s : State) (w : Nat) : Option State :=
  if s.pc = 0x0 ∧ w = 0xa9bc6ffc then
    some {s with pc := 4, sp := s.sp - 64, saved28 := s.x28, saved27 := s.x27}
  else if s.pc = 4 ∧ w = 0xa90157f6 then
    some {s with pc := 8, saved22 := s.x22, saved21 := s.x21}
  else if s.pc = 8 ∧ w = 0xa9024ff4 then
    some {s with pc := 12, saved20 := s.x20, saved19 := s.x19}
  else if s.pc = 12 ∧ w = 0xa9037bfd then
    some {s with pc := 16, saved29 := s.x29, saved30 := s.x30}
  else if s.pc = 16 ∧ w = 0x9100c3fd then
    some {s with pc := 20, x29 := s.sp + 48}
  else if s.pc = 20 ∧ w = 0xd11083ff then
    some {s with pc := 24, sp := s.sp - 1056}
  else if s.pc = 24 ∧ w = 0xaa0203f3 then
    some {s with pc := 28, x19 := s.x2}
  else if s.pc = 28 ∧ w = 0xaa0003f4 then
    some {s with pc := 32, x20 := s.x0}
  else if s.pc = 32 ∧ w = 0x90000028 then
    some {s with pc := 36, x8 := s.gotPage}
  else if s.pc = 36 ∧ w = 0xf9400508 then
    some {s with pc := 40, x8 := s.guardPointer}
  else if s.pc = 40 ∧ w = 0xf9400108 then
    some {s with pc := 44, x8 := s.canary}
  else if s.pc = 44 ∧ w = 0xf81c83a8 then
    some {s with pc := 48, savedCanary := s.x8}
  else if s.pc = 48 ∧ w = 0xb9405008 then
    some {s with pc := 52, x8 := s.depth}
  else if s.pc = 52 ∧ w = 0x7104011f then
    some {s with pc := 56, flag := decide (s.x8 < 256)}
  else if s.pc = 56 ∧ w = 0x540003e3 then
    some {s with pc := if s.flag then 0xb4 else 0x3c}
  else if s.pc = 0x84 ∧ w = 0xf85c83a8 then
    some {s with pc := 0x88, x8 := s.savedCanary}
  else if s.pc = 0x88 ∧ w = 0x90000029 then
    some {s with pc := 0x8c, x9 := s.gotPage}
  else if s.pc = 0x8c ∧ w = 0xf9400529 then
    some {s with pc := 0x90, x9 := s.guardPointer}
  else if s.pc = 0x90 ∧ w = 0xf9400129 then
    some {s with pc := 0x94, x9 := s.currentCanary}
  else if s.pc = 0x94 ∧ w = 0xeb08013f then
    some {s with pc := 0x98, flag := decide (s.x9 = s.x8)}
  else if s.pc = 0x98 ∧ w = 0x54000921 then
    some {s with pc := if s.flag then 0x9c else 0x1bc}
  else if s.pc = 0x9c ∧ w = 0x911083ff then
    some {s with pc := 0xa0, sp := s.sp + 1056}
  else if s.pc = 0xa0 ∧ w = 0xa9437bfd then
    some {s with pc := 0xa4, x29 := s.saved29, x30 := s.saved30}
  else if s.pc = 0xa4 ∧ w = 0xa9424ff4 then
    some {s with pc := 0xa8, x20 := s.saved20, x19 := s.saved19}
  else if s.pc = 0xa8 ∧ w = 0xa94157f6 then
    some {s with pc := 0xac, x22 := s.saved22, x21 := s.saved21}
  else if s.pc = 0xac ∧ w = 0xa8c46ffc then
    some {s with pc := 0xb0, sp := s.sp + 64, x28 := s.saved28, x27 := s.saved27}
  else if s.pc = 0xb0 ∧ w = 0xd65f03c0 then
    some {s with pc := s.x30}
  else none

def run (code : List (Nat × Nat)) : Nat → State → Option State
  | 0, s => some s
  | n+1, s => do
      let w ← fetch code s.pc
      let t ← step s w
      run code n t

theorem entry (s : State) (pc : s.pc = 0) (stack : 1120 ≤ s.sp)
    (_top : s.sp < 2^64) (_align : s.sp % 16 = 0) (_depth : s.depth < 2^32) :
    ∃ t, run words 15 s = some t ∧
      t.pc = (if s.depth < 256 then 0xb4 else 0x3c) ∧
      t.sp = s.sp - 1120 ∧ t.x1 = s.x1 ∧ t.x0 = s.x0 ∧ t.x2 = s.x2 ∧
      t.x19 = s.x2 ∧ t.x20 = s.x0 ∧ t.x18 = s.x18 ∧ t.x8 = s.depth ∧
      t.depth = s.depth ∧ t.slot = s.slot ∧ t.output = s.output ∧ t.savedCanary = s.canary ∧
      t.currentCanary = s.currentCanary ∧ t.canary = s.canary ∧
      t.saved19 = s.x19 ∧ t.saved20 = s.x20 ∧ t.saved21 = s.x21 ∧
      t.saved22 = s.x22 ∧ t.saved27 = s.x27 ∧ t.saved28 = s.x28 ∧
      t.saved29 = s.x29 ∧ t.saved30 = s.x30 := by
  simp [run, fetch, words, step, pc]
  omega

theorem mismatch (s : State) (pc : s.pc = 0x84)
    (changed : s.currentCanary ≠ s.savedCanary) :
    ∃ t, run words 6 s = some t ∧ t.pc = 0x1bc ∧ t.sp = s.sp ∧ t.x0 = s.x0 := by
  simp [run, fetch, words, step, pc, changed]

theorem exit (s : State) (pc : s.pc = 0x84)
    (guard : s.currentCanary = s.savedCanary) (_top : s.sp + 1120 < 2^64) :
    ∃ t, run words 12 s = some t ∧ t.pc = s.saved30 ∧ t.sp = s.sp + 1120 ∧
      t.x0 = s.x0 ∧ t.depth = s.depth ∧ t.output = s.output ∧
      t.x18 = s.x18 ∧ t.x19 = s.saved19 ∧ t.x20 = s.saved20 ∧
      t.x21 = s.saved21 ∧ t.x22 = s.saved22 ∧ t.x27 = s.saved27 ∧ t.x28 = s.saved28 ∧
      t.x29 = s.saved29 ∧ t.x30 = s.saved30 := by
  simp [run, fetch, words, step, pc, guard]

#print axioms entry
#print axioms mismatch
#print axioms exit
end MachineFrame
