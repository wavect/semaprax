import Std

/-! Return-path A64 subset. PCs are helper-relative offsets; each step fetches
from the supplied linked words. The modeled memory fields name disjoint live
locations. Other paths fail closed and remain outside these theorems. -/
namespace ReturnPath

structure State where
  pc : Nat
  x1 : Nat
  status : Nat
  depth : Nat
  w8 : Nat
  x21 : Nat
  slot : Nat
  output : Option Nat
  deriving Repr

def words : List (Nat × Nat) :=
  [(0xc0,0xb40006a1), (0xdc,0x35000540), (0xe0,0xf9400ff5),
   (0xe4,0xb4000655), (0x184,0xd2800015), (0x188,0xb9405288),
   (0x18c,0x35000088), (0x194,0x52800000), (0x198,0xd2800015),
   (0x19c,0x51000508), (0x1a0,0xb9005288), (0x1a4,0x35fff700),
   (0x1a8,0x17ffffb6), (0x1ac,0x52800000), (0x1b0,0xb9405288),
   (0x1b4,0x35ffff48), (0x80,0xf9000275)]

def fetch (code : List (Nat × Nat)) (pc : Nat) : Option Nat :=
  (code.find? (fun p => p.1 == pc)).map Prod.snd

def step (s : State) (w : Nat) : Option State :=
  if s.pc = 0xc0 ∧ w = 0xb40006a1 then
    some {s with pc := if s.x1 = 0 then 0x194 else 0xc4}
  else if s.pc = 0xdc ∧ w = 0x35000540 then
    some {s with pc := if s.status ≠ 0 then 0x184 else 0xe0}
  else if s.pc = 0xe0 ∧ w = 0xf9400ff5 then
    some {s with pc := 0xe4, x21 := s.slot}
  else if s.pc = 0xe4 ∧ w = 0xb4000655 then
    some {s with pc := if s.x21 = 0 then 0x1ac else 0xe8}
  else if s.pc = 0x184 ∧ w = 0xd2800015 then
    some {s with pc := 0x188, x21 := 0}
  else if s.pc = 0x188 ∧ w = 0xb9405288 then
    some {s with pc := 0x18c, w8 := s.depth}
  else if s.pc = 0x18c ∧ w = 0x35000088 then
    if s.w8 ≠ 0 then some {s with pc := 0x19c} else none
  else if s.pc = 0x194 ∧ w = 0x52800000 then
    some {s with pc := 0x198, status := 0}
  else if s.pc = 0x198 ∧ w = 0xd2800015 then
    some {s with pc := 0x19c, x21 := 0}
  else if s.pc = 0x19c ∧ w = 0x51000508 then
    if s.w8 ≠ 0 then some {s with pc := 0x1a0, w8 := s.w8 - 1} else none
  else if s.pc = 0x1a0 ∧ w = 0xb9005288 then
    some {s with pc := 0x1a4, depth := s.w8}
  else if s.pc = 0x1a4 ∧ w = 0x35fff700 then
    some {s with pc := if s.status ≠ 0 then 0x84 else 0x1a8}
  else if s.pc = 0x1a8 ∧ w = 0x17ffffb6 then
    some {s with pc := 0x80}
  else if s.pc = 0x1ac ∧ w = 0x52800000 then
    some {s with pc := 0x1b0, status := 0}
  else if s.pc = 0x1b0 ∧ w = 0xb9405288 then
    some {s with pc := 0x1b4, w8 := s.depth}
  else if s.pc = 0x1b4 ∧ w = 0x35ffff48 then
    if s.w8 ≠ 0 then some {s with pc := 0x19c} else none
  else if s.pc = 0x80 ∧ w = 0xf9000275 then
    some {s with pc := 0x84, output := some s.x21}
  else none

def run (code : List (Nat × Nat)) : Nat → State → Option State
  | 0, s => some s
  | n+1, s => do
    let w ← fetch code s.pc
    let t ← step s w
    run code n t

theorem zero (s : State) (d : Nat) (pc : s.pc = 0xc0) (x : s.x1 = 0)
    (w : s.w8 = d+1) (_bound : d < 256) :
    ∃ t, run words 8 s = some t ∧ t.pc = 0x84 ∧ t.status = 0 ∧
      t.depth = d ∧ t.output = some 0 := by
  simp [run, fetch, words, step, pc, x, w]

theorem childSuccess (s : State) (d : Nat) (pc : s.pc = 0xdc)
    (status : s.status = 0) (slot : s.slot = 0) (depth : s.depth = d+1) (_bound : d < 256) :
    ∃ t, run words 11 s = some t ∧ t.pc = 0x84 ∧ t.status = 0 ∧
      t.depth = d ∧ t.output = some 0 := by
  simp [run, fetch, words, step, pc, status, slot, depth]

theorem childFailure (s : State) (d token : Nat) (pc : s.pc = 0xdc)
    (status : s.status = token) (nonzero : token ≠ 0) (_statusBound : token < 2^32) (depth : s.depth = d+1) (_bound : d < 256) :
    ∃ t, run words 7 s = some t ∧ t.pc = 0x84 ∧ t.status = token ∧
      t.depth = d ∧ t.output = s.output := by
  simp [run, fetch, words, step, pc, status, nonzero, depth]

#print axioms zero
#print axioms childSuccess
#print axioms childFailure
end ReturnPath
