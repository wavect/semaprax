namespace FrameMemory.ListExport

-- Appended to the checked machine and shared log definitions in one Lean
-- translation unit. Execute the local copies and clears as well as the
-- branch. No disjointness is needed here: loads observe the preceding
-- writes, including when a frame overwrites its own input cell.
set_option maxRecDepth 16384 in
set_option maxHeartbeats 6000000 in
private theorem uncons_action (grant : Bool)
    (a0 a1 base a3 a4 a5 p a7 a8 a9 a10 a11 : Nat) (rest stack globals : Raw)
    (pages : Nat) (ws : List Write) (grows : Nat)
    (frame : base + 8 + 24 ≤ pages * 65536) (small : pages * 65536 < 4294967296)
    (cell : p = 0 ∨ p + 16 ≤ pages * 65536) :
    uncons.act grant
      ⟨a0 :: a1 :: base :: a3 :: a4 :: a5 :: p :: a7 :: a8 :: a9 :: a10 :: a11 :: rest,
        stack, globals, pages, ws, grows, false⟩ =
      some ⟨a0 :: a1 :: base :: a3 :: a4 :: a5 :: p :: a7 :: a8 :: p :: a10 :: p :: rest,
        stack, globals, pages, resultLog ws (base + 8) p, grows, false⟩ := by
  -- The clears use memarg offsets from local 2. Only the nonempty
  -- branch uses i32.add to obtain the same result base.
  have addr : (base + 8) % 4294967296 = base + 8 := Nat.mod_eq_of_lt (by omega)
  have room (n : Nat) (fits : n ≤ 32) : base + n ≤ pages * 65536 := by omega
  have loads (n : Nat) (fits : n ≤ 16) : p + n ≤ pages * 65536 := by omega
  have localSlot (n : Nat) (fits : n < 12) : n < rest.length + 12 := by omega
  by_cases nil : p = 0 <;>
    simp (disch := omega) [uncons, chain, branch, linear, walk, push, binary,
      accessMem, guard, List.set, resultLog, headLog, tagLog, emptyLog,
      Nat.add_assoc, addr, room, loads, localSlot, nil]

#print axioms uncons_action

end FrameMemory.ListExport
