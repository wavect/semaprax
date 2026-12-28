namespace CoreBytes.StackProof

-- The final available frame leaves every other part of the state intact.
-- One more entry appends exactly one limit event to the prior trace.
theorem depthBoundary (m : Image) (s : State) (fuel : Nat) :
    execute m (fuel + 2) enter {s with depth := 255} = some (.next {s with depth := 256}) ∧
    execute m (fuel + 2) enter {s with depth := 256} =
      some (.stop ⟨.depthLimit, 257, s.history.reverse ++ [⟨6,[18],none⟩]⟩) ∧
    Bridge.Limit ⟨.depthLimit, 257, s.history.reverse ++ [⟨6,[18],none⟩]⟩ := by
  constructor
  · rw [guard_result]
    rfl
  constructor
  · rw [guard_result]
    rfl
  · simp [Bridge.Limit]

-- Call the generated body directly, since the export resets depth to zero.
-- Preserve the caller's live stack, local, and earlier host event on return.
-- In the failing case the following trap cannot replace the selected limit.
theorem depthCallControl :
    let m := Bridge.Build.image [⟨[], .int, .intLit 42, [], []⟩] 0
    let history : List Event := [⟨0,[2,3],some 5⟩]
    let s : State := ⟨[.i64 4], [.i64 5], 255, history⟩
    execute m 3 [.call 7] s =
      some (.next ⟨[.i64 4], [.i64 42, .i64 5], 255, history⟩) ∧
    execute m 3 [.call 7, .simple 0] {s with depth := 256} =
      some (.stop ⟨.depthLimit, 257, [⟨0,[2,3],some 5⟩, ⟨6,[18],none⟩]⟩) ∧
    execute m 2 [.call 7] {s with depth := 256} = none := by decide

#print axioms depthBoundary
#print axioms depthCallControl
end CoreBytes.StackProof
