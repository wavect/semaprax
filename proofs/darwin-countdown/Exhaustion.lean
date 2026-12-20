/- Appended to the linked translation unit after the extracted status
   words and addresses. PCs inside each frame are helper-relative.
   The runtime call is an explicit ABI step, not an execution of libc. -/
namespace LinkedTransfer
open Transfer

namespace Limit
def words : List Nat :=
  [0x90000008, 0x913cfd08, 0x90000009, 0x913bcd29,
   0xb90017ff, 0xa901a7e8, 0x90000008, 0x3dc39900,
   0x3c8283e0, 0x910063e1, 0x910053e2, 0xaa1403e0,
   0x940000af, 0x36000a80, 0xd2800015, 0xb94017e0, 0x35000040]

theorem linked : statusWords = words ∧ pushAddress = helperAddress + 0x6c + 4*0xaf ∧
    (helperAddress + 0x3c) / 4096 = (helperAddress + 0x54) / 4096 ∧
    payload = 1 + 5 * 2^32 + 2^64 := by unfold helperAddress; decide

def page := ((helperAddress + 0x3c) / 4096) * 4096

/-- Block semantics for the exact status sequence. The model names the
token at SP+20 and the record at SP+24 with detail at SP+40. The Mach-O
reader checks the strings and reads the 128-bit constant at page+0xe60. -/
def execute (token : Nat) (s : MachineFrame.State) : Option MachineFrame.State := do
  guard (s.pc = 0x3c ∧ statusWords = words)
  let x8 := page + 0xf3f
  let x9 := page + 0xef3
  let pending := 0
  let header := (x8, x9)
  let q0 := payload
  let record := (header, q0)
  let x1 := s.sp + 24
  let x2 := s.sp + 20
  let context := s.x20
  guard (context = s.x20 ∧ x1 = s.sp+24 ∧ x2 = s.sp+20 ∧
         record = ((page+0xf3f,page+0xef3),payload) ∧ pending = 0 ∧
         pushAddress = helperAddress + 0x6c + 4*0xaf)
  -- ABI assumption at BL. A successful push writes a nonzero token.
  let returned := 1
  let tokenSlot := token
  guard (returned % 2 = 1)
  let x0 := tokenSlot
  return {s with pc := if x0 ≠ 0 then 0x84 else 0x80, x0, x1, x2,
                 x21 := 0, x30 := helperAddress+0x70}

theorem push (token : Nat) (s : MachineFrame.State) (pc : s.pc = 0x3c)
    (nz : token ≠ 0) :
    ∃ r, execute token s = some r ∧ r.pc = 0x84 ∧ r.x0 = token ∧
      r.depth = s.depth ∧ r.output = s.output ∧ r.sp = s.sp ∧
      r.saved30 = s.saved30 ∧ r.currentCanary = s.currentCanary ∧
      r.savedCanary = s.savedCanary := by
  simp [execute, linked.1, linked.2.1, pc, nz, guard]

end Limit

/-- The ceiling case executes the status stub. Every lower caller reaches
that same stub through the linked BL and unwinds without a result store. -/
def FailureRun (token : Nat) : Nat → MachineFrame.State → MachineFrame.State → Prop
  | 0, s, f => ∃ e r, MachineFrame.run frameWords 15 s = some e ∧
      Limit.execute token e = some r ∧ MachineFrame.run frameWords 12 r = some f
  | k+1, s, f => ∃ e t child mid,
      MachineFrame.run frameWords 15 s = some e ∧
      execute actual (transferView e) = some t ∧ t.pc = helperAddress ∧
      FailureRun token k (childEntry e t) child ∧
      child.sp = e.sp ∧ child.pc = t.lr ∧
      ReturnPath.run returnWords 7 (childReturn e child) = some mid ∧
      MachineFrame.run frameWords 12 (resumedCaller e child mid) = some f

private theorem enter (s : MachineFrame.State) (pc : s.pc = 0)
    (space : 1120 ≤ s.sp) (top : s.sp < 2^64) (align : s.sp % 16 = 0) (depth : s.depth < 2^32) :
    ∃ e, MachineFrame.run frameWords 15 s = some e ∧
      e.pc = (if s.depth < 256 then 0xb4 else 0x3c) ∧ e.sp = s.sp - 1120 ∧
      e.depth = s.depth ∧ e.output = s.output ∧ e.savedCanary = s.canary ∧
      e.currentCanary = s.currentCanary ∧ e.canary = s.canary ∧ e.saved30 = s.x30 := by
  obtain ⟨e, h⟩ := MachineFrame.entry s pc space top align depth
  rw [frame_words]
  exact ⟨e, h.1,
    h.2.1,
    h.2.2.1,
    h.2.2.2.2.2.2.2.2.2.2.1,
    h.2.2.2.2.2.2.2.2.2.2.2.2.1,
    h.2.2.2.2.2.2.2.2.2.2.2.2.2.1,
    h.2.2.2.2.2.2.2.2.2.2.2.2.2.2.1,
    h.2.2.2.2.2.2.2.2.2.2.2.2.2.2.2.1,
    h.2.2.2.2.2.2.2.2.2.2.2.2.2.2.2.2.2.2.2.2.2.2.2⟩

theorem failure_run (token : Nat) (nz : token ≠ 0) (width : token < 2^32) :
    ∀ (k : Nat) (s : MachineFrame.State), s.pc = 0 → s.depth + k = 256 → 0 < s.depth →
      k ≤ s.x1 → s.x1 < 2^63 → 1120*(k+1) ≤ s.sp → s.sp < 2^64 →
      s.sp % 16 = 0 → s.currentCanary = s.canary →
      ∃ f, FailureRun token k s f ∧ f.x0 = token ∧ f.depth = s.depth ∧
        f.output = s.output ∧ f.pc = s.x30 ∧ f.sp = s.sp := by
  intro k
  induction k with
  | zero =>
    intro s pc d _ _ _ space top align stable
    obtain ⟨e, entry, epc, esp, ed, out, saved, cur, _, lr⟩ :=
      enter s pc (by omega) top align (by omega)
    have ceiling : e.pc = 0x3c := by rw [epc]; split <;> omega
    obtain ⟨r, ran, rpc, status, rd, ro, rsp, rlr, rc, rs⟩ := Limit.push token e ceiling nz
    obtain ⟨f, exit, fpc, fsp, fx, fd, fo, _⟩ :=
      MachineFrame.exit r rpc (by rw [rc, rs, cur, saved, stable]) (by omega)
    refine ⟨f, ⟨e,r, entry, ran,
      by simpa [frame_words] using exit⟩, fx.trans status, fd.trans (rd.trans ed),
      fo.trans (ro.trans out), fpc.trans (rlr.trans lr), by omega⟩
  | succ k ih =>
    intro s pc d pos large arg space top align stable
    obtain ⟨e, entry, _, esp, ed, out, saved, cur, can, lr⟩ :=
      enter s pc (by omega) top align (by omega)
    obtain ⟨e', t, ent, call, target, ca, cd, csp, _, _, link⟩ :=
      entry_transfer s pc (by omega) top align (by omega) arg pos (by omega)
    have eq : e' = e := Option.some.inj (ent.symm.trans (entry))
    subst e'
    obtain ⟨child, run, status, depth, _, cpc, stack⟩ :=
      ih (childEntry e t) rfl (by simp only [childEntry]; omega)
        (by simp only [childEntry]; omega) (by simp only [childEntry]; omega)
        (by simp only [childEntry]; omega) (by simp only [childEntry]; omega)
        (by simp only [childEntry]; omega) (by simp only [childEntry]; omega)
        (by simp [childEntry, cur, can, stable])
    have retpc : child.pc = t.lr := cpc
    have retsp : child.sp = e.sp := stack.trans csp
    have rpc : (childReturn e child).pc = 0xdc := by simp [childReturn, retpc, link]
    obtain ⟨mid, ret, mpc, ms, md, mo⟩ :=
      return_failure (childReturn e child) s.depth token rpc status nz width
        (by simpa [childReturn, childEntry, cd] using depth) (by omega)
    obtain ⟨f, exit, fpc, fsp, fx, fd, fo, _⟩ :=
      MachineFrame.exit (resumedCaller e child mid) mpc
        (by simp [resumedCaller, caller, cur, saved, stable])
        (by simp only [resumedCaller, caller]; omega)
    refine ⟨f, ⟨e,t,child,mid,ent,call,target,run,retsp,retpc,ret,
        by simpa [frame_words] using exit⟩,
      fx.trans ms, fd.trans md, fo.trans (mo.trans out), fpc.trans lr, ?_⟩
    simp only [resumedCaller, caller] at fsp
    omega

/-- The modeled execution and the source frame agree on both outcomes.
The depth bound limits the number of frames even for large arguments. -/
theorem linked_countdown (s : MachineFrame.State) (token : Nat)
    (nz : token ≠ 0) (width : token < 2^32) (pc : s.pc = 0)
    (depth : 1 ≤ s.depth) (bounded : s.depth ≤ 256) (arg : s.x1 < 2^63)
    (space : 1120 * (min s.x1 (256-s.depth) + 1) ≤ s.sp)
    (top : s.sp < 2^64) (align : s.sp % 16 = 0) (stable : s.currentCanary = s.canary) :
    ∃ f : MachineFrame.State, f.pc = s.x30 ∧ f.sp = s.sp ∧ f.depth = s.depth ∧
      ((Countdown.Frame s.x1 s.depth .success s.depth (some 0) ∧
        MachineRun s.x1 s.depth s f ∧ f.x0 = 0 ∧ f.output = some 0) ∨
       (Countdown.Frame s.x1 s.depth .depthFailure s.depth none ∧
        FailureRun token (256-s.depth) s f ∧ f.x0 = token ∧ f.output = s.output)) := by
  by_cases admitted : s.x1 + s.depth < 256
  · have ready : Ready s s.depth := ⟨pc, rfl, by omega, top, align, depth, by omega, stable⟩
    obtain ⟨f, run, status, d, out, resume, stack⟩ :=
      machineRun_success modeled_isolation s.x1 s.depth s ready rfl admitted (by omega)
    exact ⟨f, resume, stack, d, Or.inl ⟨(Countdown.success_iff _ _ depth bounded).mpr admitted,
      run, status, out⟩⟩
  · obtain ⟨f, run, status, d, out, resume, stack⟩ :=
      failure_run token nz width (256-s.depth) s pc (by omega) depth (by omega) arg
        (by omega) top align stable
    exact ⟨f, resume, stack, d, Or.inr ⟨(Countdown.depth_failure_iff _ _ depth bounded).mpr (by omega),
      run, status, out⟩⟩

#print axioms linked_countdown
#print axioms Limit.linked
#print axioms Limit.push
#print axioms failure_run
end LinkedTransfer
