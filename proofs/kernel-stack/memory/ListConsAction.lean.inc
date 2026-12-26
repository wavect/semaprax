namespace FrameMemory.ListExport

local infixr:65 " ⨟ " => chain

-- Preserve the exact nesting of the worker's chains. In particular a
-- taken failure leaves the block before the next guard or any store.
private def consWrites :=
  linear ([0x23,3,0x20,7,0x37,3,0, 0x23,3] ++ lengthCode ++
    [0x41,1,0x6a,0x36,2,8, 0x23,3,0x20,8,0x36,2,12,
     0x23,3,0x21,6,0x23,3,0x41,16,0x6a,0x24,3])

private def consGrowth :=
  branch 0x7f (linear [0x41,1,0x40,0,0x41,127,0x46]) (some (linear [0x41,0]))

private def consCapacity :=
  linear growthCode ⨟ consGrowth ⨟ failIf 20 ⨟ consWrites

private def consCursor :=
  linear [0x23,3,0x41,112,0x4f] ⨟ failIf 20 ⨟ consCapacity

private def consCore :=
  linear (lengthCode ++ [0x41,128,192,0,0x4f]) ⨟ failIf 19 ⨟ consCursor

-- Fragment equality binds both the bytes and their action. Only the
-- initial literal operands are supplied by the closed caller.
private theorem allocate_factor :
    allocate = (linear [0x42,42,0x21,7,0x41,0,0x21,8] ⨟ consCore) := rfl

private theorem cons_size : consCore.code.length = 113 := by decide

private def consLength (ws : List Write) (q : Nat) : Nat :=
  if q = 0 then 0 else readLE ws 4 (q + 8)

-- Reload after the head store. Equality of the two length observations
-- requires the separate argument that the tail lies below the cursor.
private def consLog (ws : List Write) (c x q : Nat) : List Write :=
  let first := ⟨c, 8, x⟩ :: ws
  ⟨c + 12, 4, q⟩ :: ⟨c + 8, 4, (consLength first q + 1) % 4294967296⟩ :: first

section

set_option maxRecDepth 16384
set_option maxHeartbeats 6000000

variable (grant : Bool) (a0 a1 a2 a3 a4 a5 a6 x q : Nat) (rest : Raw)
  (g0 g1 g2 c : Nat) (more : Raw) (pages : Nat) (ws : List Write) (grows : Nat)

private theorem cons_length_action (loadable : q + 12 ≤ pages * 65536)
    (limit : 8192 ≤ consLength ws q) :
    consCore.act grant
      ⟨a0 :: a1 :: a2 :: a3 :: a4 :: a5 :: a6 :: x :: q :: rest, [],
        g0 :: g1 :: g2 :: c :: more, pages, ws, grows, false⟩ =
      some ⟨a0 :: a1 :: a2 :: 19 :: a4 :: a5 :: a6 :: x :: q :: rest, [],
        g0 :: g1 :: g2 :: c :: more, pages, ws, grows, true⟩ := by
  have ne : q ≠ 0 := by
    intro nil
    simp [consLength, nil] at limit
  simp [consLength, ne] at limit
  have status : 3 < rest.length + 9 := by omega
  simp (disch := omega) [consCore, lengthCode, chain, failIf, stopBlock, branch,
    linear, walk, push, binary, accessMem, guard, List.getElem?_cons_zero, List.set,
    Nat.add_assoc, loadable, ne, limit, status]

-- Reduce just the current test. A zero flag makes the void failure
-- branch a no-op, independently of the size of the continuation.
private theorem pass_guard (test cont : Fragment) (status : Nat) (s : State)
    (active : s.exited = false) (passed : test.act grant s = some (push s 0)) :
    (test ⨟ failIf status ⨟ cont).act grant s = cont.act grant s := by
  simp [chain, passed, push, active, failIf, branch]

private theorem pass_length (loadable : q + 12 ≤ pages * 65536)
    (short : consLength ws q < 8192) :
    consCore.act grant
      ⟨a0 :: a1 :: a2 :: a3 :: a4 :: a5 :: a6 :: x :: q :: rest, [],
        g0 :: g1 :: g2 :: c :: more, pages, ws, grows, false⟩ =
    consCursor.act grant
      ⟨a0 :: a1 :: a2 :: a3 :: a4 :: a5 :: a6 :: x :: q :: rest, [],
        g0 :: g1 :: g2 :: c :: more, pages, ws, grows, false⟩ := by
  unfold consCore
  apply pass_guard
  · rfl
  by_cases nil : q = 0
  · subst q
    simp [linear, lengthCode, walk, push, binary, accessMem, guard,
      List.getElem?_cons_zero, show 12 ≤ pages * 65536 by omega]
  · have below : ¬ 8192 ≤ readLE ws 4 (q + 8) := by
      simpa [consLength, nil] using Nat.not_le.mpr short
    simp [linear, lengthCode, walk, push, binary, accessMem, guard,
      List.getElem?_cons_zero, Nat.add_assoc, loadable, nil, below]

private theorem cons_cursor_action (loadable : q + 12 ≤ pages * 65536)
    (short : consLength ws q < 8192) (limit : 4294967280 ≤ c) :
    consCore.act grant
      ⟨a0 :: a1 :: a2 :: a3 :: a4 :: a5 :: a6 :: x :: q :: rest, [],
        g0 :: g1 :: g2 :: c :: more, pages, ws, grows, false⟩ =
      some ⟨a0 :: a1 :: a2 :: 20 :: a4 :: a5 :: a6 :: x :: q :: rest, [],
        g0 :: g1 :: g2 :: c :: more, pages, ws, grows, true⟩ := by
  rw [pass_length grant a0 a1 a2 a3 a4 a5 a6 x q rest g0 g1 g2 c more pages ws grows loadable short]
  have status : 3 < rest.length + 9 := by omega
  simp [consCursor, chain, failIf, stopBlock, branch, linear, walk, push, binary,
    guard, List.getElem?_cons_zero, List.set, Nat.add_assoc, limit, status]

private theorem pass_cursor (safe : c < 4294967280) :
    consCursor.act grant
      ⟨a0 :: a1 :: a2 :: a3 :: a4 :: a5 :: a6 :: x :: q :: rest, [],
        g0 :: g1 :: g2 :: c :: more, pages, ws, grows, false⟩ =
    consCapacity.act grant
      ⟨a0 :: a1 :: a2 :: a3 :: a4 :: a5 :: a6 :: x :: q :: rest, [],
        g0 :: g1 :: g2 :: c :: more, pages, ws, grows, false⟩ := by
  unfold consCursor
  apply pass_guard
  · rfl
  simp [linear, walk, push, binary, List.getElem?_cons_zero, Nat.not_le.mpr safe]

private theorem pass_capacity (aligned : c % 16 = 0) (room : c + 16 ≤ pages * 65536) :
    consCapacity.act grant
      ⟨a0 :: a1 :: a2 :: a3 :: a4 :: a5 :: a6 :: x :: q :: rest, [],
        g0 :: g1 :: g2 :: c :: more, pages, ws, grows, false⟩ =
    consWrites.act grant
      ⟨a0 :: a1 :: a2 :: a3 :: a4 :: a5 :: a6 :: x :: q :: rest, [],
        g0 :: g1 :: g2 :: c :: more, pages, ws, grows, false⟩ := by
  have fits : ¬ (c >>> 16 ≥ pages) := by
    have result := growth_exact c pages aligned
    change some [if c >>> 16 ≥ pages then 1 else 0] = _ at result
    intro miss
    simp [miss, Nat.not_lt.mpr room] at result
  have probe : (linear growthCode).act grant
      ⟨a0 :: a1 :: a2 :: a3 :: a4 :: a5 :: a6 :: x :: q :: rest, [],
        g0 :: g1 :: g2 :: c :: more, pages, ws, grows, false⟩ =
      some ⟨a0 :: a1 :: a2 :: a3 :: a4 :: a5 :: a6 :: x :: q :: rest, [0],
        g0 :: g1 :: g2 :: c :: more, pages, ws, grows, false⟩ := by
    change some (State.mk (a0 :: a1 :: a2 :: a3 :: a4 :: a5 :: a6 :: x :: q :: rest)
      [if c >>> 16 ≥ pages then 1 else 0] (g0 :: g1 :: g2 :: c :: more) pages ws grows false) = _
    rw [ite_eq_right fits]
  unfold consCapacity
  rw [chain]
  dsimp only
  rw [probe] <;> rfl

-- The grow branch is unreachable here. Its machine rule is restricted
-- to the first growth from a single page in the closed export.
private theorem cons_store_action (loadable : q + 12 ≤ pages * 65536)
    (short : consLength ws q < 8192) (safe : c < 4294967280)
    (aligned : c % 16 = 0) (room : c + 16 ≤ pages * 65536) :
    consCore.act grant
      ⟨a0 :: a1 :: a2 :: a3 :: a4 :: a5 :: a6 :: x :: q :: rest, [],
        g0 :: g1 :: g2 :: c :: more, pages, ws, grows, false⟩ =
      some ⟨a0 :: a1 :: a2 :: a3 :: a4 :: a5 :: c :: x :: q :: rest, [],
        g0 :: g1 :: g2 :: (c + 16) :: more, pages, consLog ws c x q, grows, false⟩ := by
  rw [pass_length grant a0 a1 a2 a3 a4 a5 a6 x q rest g0 g1 g2 c more pages ws grows loadable short,
    pass_cursor grant a0 a1 a2 a3 a4 a5 a6 x q rest g0 g1 g2 c more pages ws grows safe,
    pass_capacity grant a0 a1 a2 a3 a4 a5 a6 x q rest g0 g1 g2 c more pages ws grows aligned room]
  have next : (c + 16) % 4294967296 = c + 16 := Nat.mod_eq_of_lt (by omega)
  have localSlot : 6 < rest.length + 9 := by omega
  have globalSlot : 3 < more.length + 4 := by omega
  have store (n : Nat) (size : n ≤ 16) : c + n ≤ pages * 65536 := by omega
  have zero : 12 ≤ pages * 65536 := by omega
  by_cases nil : q = 0 <;>
    simp (disch := omega) [consWrites, lengthCode, linear, walk, push, binary,
      accessMem, guard, List.getElem?_cons_zero, List.set, consLog, consLength,
      Nat.add_assoc, localSlot, globalSlot, nil, loadable, next, store, zero]

end

#print axioms allocate_factor
#print axioms cons_size
#print axioms cons_length_action
#print axioms cons_cursor_action
#print axioms cons_store_action

end FrameMemory.ListExport
