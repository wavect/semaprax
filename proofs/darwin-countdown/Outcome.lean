/- Complete the two modeled continuations of the production entry point.
The native observable is the return from main under the imported call ABI. -/
namespace LinkedExit
open LinkedEntry LinkedTransfer

def expectedResult (s : MachineFrame.State) : Result :=
  if argument < 255 then ⟨s.x30, s.sp, 0, "0\n", ""⟩
  else ⟨s.x30, s.sp, 73, "", depthMessage⟩

theorem observable (s : MachineFrame.State) (pc : s.pc = address)
    (space : 2560 + 1120 * (min argument 255 + 1) + 80 ≤ s.sp)
    (top : s.sp < 2^64) (align : s.sp % 16 = 0)
    (stable : s.currentCanary = s.canary) :
    LinkedEntry.execute s = some (initial s) ∧
    ∃ f : MachineFrame.State, f.pc = address + 120 ∧ f.sp = s.sp - 2560 ∧ f.depth = 1 ∧
      ((Countdown.Frame argument 1 .success 1 (some 0) ∧
        MachineRun argument 1 (initial s).frame f ∧
        run s f none = some (expectedResult s)) ∨
       (Countdown.Frame argument 1 .depthFailure 1 none ∧
        ∃ record, publish s = some record ∧ record.count = 1 ∧ record.tokenSlot = 1 ∧
        FailureRun record.tokenSlot 255 (initial s).frame f ∧
        run s f (some record) = some (expectedResult s))) := by
  obtain ⟨init, f, resume, stack, depth, cases⟩ := runtime s pc space top align stable
  have room : 2560 ≤ s.sp := by omega
  refine ⟨init, f, resume, stack, depth, ?_⟩
  rcases cases with ⟨source, trace, status, out⟩ |
    ⟨source, r, pub, _, count, token, trace, status, _⟩
  · have bound := (Countdown.success_iff argument 1 (by decide) (by decide)).mp source
    have small : argument < 255 := by omega
    refine Or.inl ⟨source, trace, ?_⟩
    simp [expectedResult, small]
    exact success s f pc room top align stable resume stack depth status out
  · have bound := (Countdown.depth_failure_iff argument 1 (by decide) (by decide)).mp source
    have big : ¬ argument < 255 := by omega
    refine Or.inr ⟨source, r, pub, count, token, trace, ?_⟩
    simp [expectedResult, big]
    exact failure s f pc room top align stable resume stack depth r pub status

#print axioms observable
end LinkedExit
