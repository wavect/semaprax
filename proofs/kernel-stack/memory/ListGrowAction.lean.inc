namespace FrameMemory.ListExport

section

set_option maxRecDepth 16384
set_option maxHeartbeats 6000000

-- At the physical frontier the page-number comparison selects memory.grow.
-- The result flag compares the *old* page count or -1 against -1. The
-- machine keeps its write log on both paths. Interpreting the new page
-- as zero requires a separate bound on the history of earlier writes.
private theorem grow_frontier (grant : Bool) (locals : Raw)
    (g0 g1 g2 c : Nat) (more : Raw) (pages : Nat) (ws : List Write) (grows : Nat)
    (frontier : c = pages * 65536) (positive : 0 < pages) (below : pages < 65536) :
    consCapacity.act grant
      ⟨locals, [], g0 :: g1 :: g2 :: c :: more, pages, ws, grows, false⟩ =
    (chain (failIf 20) consWrites).act grant
      ⟨locals, [if grant then 0 else 1], g0 :: g1 :: g2 :: c :: more,
        if grant then pages + 1 else pages, ws, grows + 1, false⟩ := by
  have full : c >>> 16 ≥ pages := by
    rw [Nat.shiftRight_eq_div_pow, show 2 ^ 16 = 65536 by decide]
    omega
  have probe : (linear growthCode).act grant
      ⟨locals, [], g0 :: g1 :: g2 :: c :: more, pages, ws, grows, false⟩ =
      some ⟨locals, [1], g0 :: g1 :: g2 :: c :: more, pages, ws, grows, false⟩ := by
    change some (State.mk locals [if c >>> 16 ≥ pages then 1 else 0]
      (g0 :: g1 :: g2 :: c :: more) pages ws grows false) = _
    rw [ite_eq_left full]
  have answer : consGrowth.act grant
      ⟨locals, [1], g0 :: g1 :: g2 :: c :: more, pages, ws, grows, false⟩ =
      some ⟨locals, [if grant then 0 else 1], g0 :: g1 :: g2 :: c :: more,
        if grant then pages + 1 else pages, ws, grows + 1, false⟩ := by
    have old : pages ≠ 4294967295 := by omega
    cases grant <;> simp [consGrowth, branch, linear, walk, push, guard, binary,
      positive, below, old]
  rw [consCapacity, chain]
  dsimp only
  rw [probe]
  change (chain consGrowth (chain (failIf 20) consWrites)).act grant
    ⟨locals, [1], g0 :: g1 :: g2 :: c :: more, pages, ws, grows, false⟩ = _
  rw [chain]
  dsimp only
  rw [answer] <;> rfl

variable (a0 a1 a2 a3 a4 a5 a6 x q : Nat) (rest : Raw)
  (g0 g1 g2 c : Nat) (more : Raw) (pages : Nat) (ws : List Write) (grows : Nat)

private theorem cons_denied_action (can : q + 12 ≤ pages * 65536)
    (short : consLength ws q < 8192) (safe : c < 4294967280)
    (frontier : c = pages * 65536) (positive : 0 < pages) (below : pages < 65536) :
    consCore.act false
      ⟨a0 :: a1 :: a2 :: a3 :: a4 :: a5 :: a6 :: x :: q :: rest, [],
        g0 :: g1 :: g2 :: c :: more, pages, ws, grows, false⟩ =
      some ⟨a0 :: a1 :: a2 :: 20 :: a4 :: a5 :: a6 :: x :: q :: rest, [],
        g0 :: g1 :: g2 :: c :: more, pages, ws, grows + 1, true⟩ := by
  rw [pass_length false a0 a1 a2 a3 a4 a5 a6 x q rest g0 g1 g2 c more pages ws grows can short,
    pass_cursor false a0 a1 a2 a3 a4 a5 a6 x q rest g0 g1 g2 c more pages ws grows safe,
    grow_frontier false _ g0 g1 g2 c more pages ws grows frontier positive below]
  have status : 3 < rest.length + 9 := by omega
  simp [chain, failIf, stopBlock, branch, linear, walk, push, guard, List.set,
    Nat.add_assoc, status]

private theorem cons_granted_action (can : q + 12 ≤ pages * 65536)
    (short : consLength ws q < 8192) (safe : c < 4294967280)
    (frontier : c = pages * 65536) (positive : 0 < pages) (below : pages < 65536) :
    consCore.act true
      ⟨a0 :: a1 :: a2 :: a3 :: a4 :: a5 :: a6 :: x :: q :: rest, [],
        g0 :: g1 :: g2 :: c :: more, pages, ws, grows, false⟩ =
      some ⟨a0 :: a1 :: a2 :: a3 :: a4 :: a5 :: c :: x :: q :: rest, [],
        g0 :: g1 :: g2 :: (c + 16) :: more, pages + 1, consLog ws c x q, grows + 1, false⟩ := by
  rw [pass_length true a0 a1 a2 a3 a4 a5 a6 x q rest g0 g1 g2 c more pages ws grows can short,
    pass_cursor true a0 a1 a2 a3 a4 a5 a6 x q rest g0 g1 g2 c more pages ws grows safe,
    grow_frontier true _ g0 g1 g2 c more pages ws grows frontier positive below]
  change consWrites.act true
    ⟨a0 :: a1 :: a2 :: a3 :: a4 :: a5 :: a6 :: x :: q :: rest, [],
      g0 :: g1 :: g2 :: c :: more, pages + 1, ws, grows + 1, false⟩ = _
  have aligned : c % 16 = 0 := by omega
  have room : c + 16 ≤ (pages + 1) * 65536 := by omega
  have still := Nat.le_trans can (Nat.mul_le_mul_right 65536 (Nat.le_succ pages))
  have done := cons_store_action true a0 a1 a2 a3 a4 a5 a6 x q rest g0 g1 g2 c more
    (pages + 1) ws (grows + 1) still short safe aligned room
  rw [pass_length true a0 a1 a2 a3 a4 a5 a6 x q rest g0 g1 g2 c more
        (pages + 1) ws (grows + 1) still short,
    pass_cursor true a0 a1 a2 a3 a4 a5 a6 x q rest g0 g1 g2 c more
        (pages + 1) ws (grows + 1) safe,
    pass_capacity true a0 a1 a2 a3 a4 a5 a6 x q rest g0 g1 g2 c more
        (pages + 1) ws (grows + 1) aligned room] at done
  exact done

end

#print axioms cons_denied_action
#print axioms cons_granted_action

end FrameMemory.ListExport
