/- The linked bridge is generated after the helper, arena and entry units.
The extra 80 bytes cover push's own stack frame. Imported implementations
must supply their ordinary ABI and any further stack requirements. -/
namespace LinkedEntry
open LinkedTransfer

def publish (s : MachineFrame.State) : Option Arena.Published :=
  Arena.push (initial s).capacity (initial s).count (decide ((initial s).arena ≠ 0))

theorem runtime (s : MachineFrame.State) (pc : s.pc = address)
    (space : 2560 + 1120 * (min argument 255 + 1) + 80 ≤ s.sp)
    (top : s.sp < 2^64) (align : s.sp % 16 = 0)
    (stable : s.currentCanary = s.canary) :
    execute s = some (initial s) ∧
    ∃ f : MachineFrame.State, f.pc = address + 120 ∧ f.sp = s.sp - 2560 ∧ f.depth = 1 ∧
      ((Countdown.Frame argument 1 .success 1 (some 0) ∧
        MachineRun argument 1 (initial s).frame f ∧ f.x0 = 0 ∧ f.output = some 0) ∨
       (Countdown.Frame argument 1 .depthFailure 1 none ∧
        ∃ record, publish s = some record ∧ record.returned = 1 ∧
        record.count = 1 ∧ record.tokenSlot = 1 ∧
        FailureRun record.tokenSlot 255 (initial s).frame f ∧
        f.x0 = record.tokenSlot ∧ f.output = (initial s).frame.output)) := by
  have room : 2560 ≤ s.sp := by omega
  have init := handoff s pc room top align
  obtain ⟨capacity, count, live⟩ := arena_ready s pc room top align
  have pub : publish s = Arena.push 1 0 true := by
    simp [publish, capacity, count, live]
  obtain ⟨f, lr, stack, depth, cases⟩ :=
    countdown s Arena.token (by rw [Arena.token_eq]; decide)
      (by rw [Arena.token_eq]; decide) pc (by omega) top align stable
  refine ⟨init.1, f, lr, stack, depth, ?_⟩
  rcases cases with success | ⟨failure, run, status, out⟩
  · exact Or.inl success
  · rw [Arena.token_eq] at run status
    have output := init.2.2.2.2.2.2.2.2.2.1
    exact Or.inr ⟨failure, _, pub.trans Arena.committed, rfl, rfl, rfl, run, status, out.trans output.symm⟩

#print axioms runtime
end LinkedEntry
