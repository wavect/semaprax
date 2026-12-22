"""Bind fresh linked recursive-transfer words to kernel-checked Lean proofs."""

from pathlib import Path
import subprocess

import review
import arena
import entry
import exit_path
from macho import require

HERE = Path(__file__).resolve().parent
HELPER = "_spx_decl_6c69622e646f776e"
START = 0xB4
COUNT = 10
RETURN_OFFSETS = (
    0xC0,
    0xDC,
    0xE0,
    0xE4,
    0x184,
    0x188,
    0x18C,
    0x194,
    0x198,
    0x19C,
    0x1A0,
    0x1A4,
    0x1A8,
    0x1AC,
    0x1B0,
    0x1B4,
    0x80,
)

FRAME_OFFSETS = tuple(range(0, 0x3C, 4)) + tuple(range(0x84, 0xB4, 4))


def document(image):
    helper = image.symbols[HELPER]
    require(
        image.text_start <= helper
        and helper + max(START + COUNT * 4, max(RETURN_OFFSETS) + 4) <= image.text_end,
        "transfer outside text",
    )
    words = [image.word(helper + START + 4 * i) for i in range(COUNT)]
    returns = [(offset, image.word(helper + offset)) for offset in RETURN_OFFSETS]
    frames = [(offset, image.word(helper + offset)) for offset in FRAME_OFFSETS]
    prefix = (
        (HERE / "Countdown.lean").read_text()
        + "\n"
        + (HERE / "Transfer.lean").read_text().removeprefix("import Std\n")
        + "\n"
        + (HERE / "Return.lean").read_text().removeprefix("import Std\n")
        + "\n"
        + (HERE / "Frame.lean").read_text().removeprefix("import Std\n")
    )
    literal = ", ".join(str(w) for w in words)
    generated = (
        """
set_option maxRecDepth 8192
namespace LinkedTransfer
open Transfer

def actual : List Nat := [WORDS]
def returnWords : List (Nat × Nat) := [RETURNS]
def frameWords : List (Nat × Nat) := [FRAMES]
theorem frame_words : frameWords = MachineFrame.words := by decide
theorem return_words : returnWords = ReturnPath.words := by decide
@[irreducible] def helperAddress : Nat := ADDRESS
theorem helper_valid : helperAddress % 4 = 0 ∧ helperAddress + 0x1b8 < 2^64 := by unfold helperAddress; decide
theorem actual_words : actual = Transfer.words := by decide

theorem linked (s : State) (helper : Nat)
    (pc : s.pc = helper + 0xb4)
    (argPos : 0 < s.x1) (argBound : s.x1 < 2^63)
    (depthBound : s.w8 < 256) (stackBound : s.sp + 24 < 2^64) :
    ∃ t, execute actual s = some t ∧ t.pc = helper ∧ t.lr = helper + 0xdc ∧
      t.x1 = s.x1 - 1 ∧ t.x22 = s.x1 ∧ t.x0 = s.x20 ∧
      t.x2 = s.sp + 24 ∧ t.slot = 0 ∧ t.depth = s.w8 + 1 ∧
      t.sp = s.sp ∧ t.x20 = s.x20 := by
  rw [actual_words]
  exact Transfer.transfer s helper pc argPos argBound depthBound stackBound

theorem frame_step (x d : Nat) (positive : 0 < x) (depthPos : 1 ≤ d)
    (admitted : d < 256) (outcome : Countdown.Outcome)
    (child : Countdown.Frame (x - 1) (d + 1) outcome (d + 1)
      (Countdown.publication outcome)) :
    Countdown.Frame x d outcome d (Countdown.publication outcome) := by
  have h := Countdown.Frame.step (x - 1) d depthPos admitted outcome child
  have eq : x - 1 + 1 = x := by omega
  rw [eq] at h
  exact h

theorem specialized (s : State)
    (pc : s.pc = helperAddress + 0xb4)
    (argPos : 0 < s.x1) (argBound : s.x1 < 2^63)
    (depthBound : s.w8 < 256) (stackBound : s.sp + 24 < 2^64) :
    ∃ t, execute actual s = some t ∧ t.pc = helperAddress ∧
      t.x1 = s.x1 - 1 ∧ t.depth = s.w8 + 1 := by
  obtain ⟨t, run, next, _, arg, _, _, _, _, depth, _, _⟩ :=
    linked s helperAddress pc argPos argBound depthBound stackBound
  exact ⟨t, run, next, arg, depth⟩

theorem composed (s : State) (outcome : Countdown.Outcome)
    (pc : s.pc = helperAddress + 0xb4)
    (argPos : 0 < s.x1) (argBound : s.x1 < 2^63)
    (depthPos : 1 ≤ s.w8) (depthBound : s.w8 < 256)
    (stackBound : s.sp + 24 < 2^64)
    (child : ∀ t, execute actual s = some t →
      Countdown.Frame t.x1 t.depth outcome t.depth (Countdown.publication outcome)) :
    ∃ t, execute actual s = some t ∧ t.pc = helperAddress ∧
      Countdown.Frame s.x1 s.w8 outcome s.w8 (Countdown.publication outcome) := by
  obtain ⟨t, run, next, arg, depth⟩ :=
    specialized s pc argPos argBound depthBound stackBound
  have ih := child t run
  rw [arg, depth] at ih
  exact ⟨t, run, next, frame_step s.x1 s.w8 argPos depthPos depthBound outcome ih⟩

theorem return_zero (s : ReturnPath.State) (d : Nat)
    (pc : s.pc = 0xc0) (x : s.x1 = 0) (w : s.w8 = d+1) (bound : d < 256) :
    ∃ t, ReturnPath.run returnWords 8 s = some t ∧ t.pc = 0x84 ∧
      t.status = 0 ∧ t.depth = d ∧ t.output = some 0 := by
  rw [return_words]
  exact ReturnPath.zero s d pc x w bound

theorem return_success (s : ReturnPath.State) (d : Nat)
    (pc : s.pc = 0xdc) (status : s.status = 0) (slot : s.slot = 0)
    (depth : s.depth = d+1) (bound : d < 256) :
    ∃ t, ReturnPath.run returnWords 11 s = some t ∧ t.pc = 0x84 ∧
      t.status = 0 ∧ t.depth = d ∧ t.output = some 0 := by
  rw [return_words]
  exact ReturnPath.childSuccess s d pc status slot depth bound

theorem return_failure (s : ReturnPath.State) (d token : Nat)
    (pc : s.pc = 0xdc) (status : s.status = token) (nonzero : token ≠ 0)
    (statusBound : token < 2^32) (depth : s.depth = d+1) (bound : d < 256) :
    ∃ t, ReturnPath.run returnWords 7 s = some t ∧ t.pc = 0x84 ∧
      t.status = token ∧ t.depth = d ∧ t.output = s.output := by
  rw [return_words]
  exact ReturnPath.childFailure s d token pc status nonzero statusBound depth bound

theorem total_outcome (s : State)
    (pc : s.pc = helperAddress + 0xb4)
    (argPos : 0 < s.x1) (argBound : s.x1 < 2^63)
    (depthPos : 1 ≤ s.w8) (depthBound : s.w8 < 256)
    (stackBound : s.sp + 24 < 2^64) :
    ∃ t outcome, execute actual s = some t ∧ t.pc = helperAddress ∧
      Countdown.Frame s.x1 s.w8 outcome s.w8 (Countdown.publication outcome) := by
  obtain ⟨t, run, next, _, _⟩ := specialized s pc argPos argBound depthBound stackBound
  obtain ⟨outcome, frame⟩ := Countdown.frame_total s.x1 s.w8 depthPos (by omega)
  exact ⟨t, outcome, run, next, frame⟩

-- The caller of this theorem supplies the recursive callee's frame and its
-- actual ABI response. No callee execution is silently assumed.
theorem recursive_return (s : State) (outcome : Countdown.Outcome)
    (pc : s.pc = helperAddress + 0xb4)
    (argPos : 0 < s.x1) (argBound : s.x1 < 2^63)
    (depthPos : 1 ≤ s.w8) (depthBound : s.w8 < 256)
    (stackBound : s.sp + 24 < 2^64)
    (child : ∀ t, execute actual s = some t →
      ∃ r : ReturnPath.State, r.pc = 0xdc ∧ r.depth = t.depth ∧ r.status < 2^32 ∧
        Countdown.Frame t.x1 t.depth outcome t.depth (Countdown.publication outcome) ∧
        ((outcome = .success ∧ r.status = 0 ∧ r.slot = 0) ∨
         (outcome = .depthFailure ∧ r.status ≠ 0))) :
    ∃ t r final, execute actual s = some t ∧ t.pc = helperAddress ∧
      r.pc = 0xdc ∧ r.depth = t.depth ∧ r.status < 2^32 ∧
      Countdown.Frame s.x1 s.w8 outcome s.w8 (Countdown.publication outcome) ∧
      ((outcome = .success ∧ ReturnPath.run returnWords 11 r = some final ∧
          final.pc = 0x84 ∧ final.depth = s.w8 ∧ final.status = 0 ∧ final.output = some 0) ∨
       (outcome = .depthFailure ∧ r.status ≠ 0 ∧ ReturnPath.run returnWords 7 r = some final ∧
          final.pc = 0x84 ∧ final.depth = s.w8 ∧ final.status = r.status ∧ final.output = r.output)) := by
  obtain ⟨t, run, next, arg, depth⟩ := specialized s pc argPos argBound depthBound stackBound
  obtain ⟨r, rpc, rdepth, statusBound, ih, cases⟩ := child t run
  rw [arg, depth] at ih
  have parent := frame_step s.x1 s.w8 argPos depthPos depthBound outcome ih
  have rd : r.depth = s.w8 + 1 := rdepth.trans depth
  rcases cases with ⟨eq, status, slot⟩ | ⟨eq, nonzero⟩
  · obtain ⟨final, ran, endpc, endstatus, enddepth, out⟩ := return_success r s.w8 rpc status slot rd depthBound
    exact ⟨t, r, final, run, next, rpc, rdepth, statusBound, parent, Or.inl ⟨eq, ran, endpc, enddepth, endstatus, out⟩⟩
  · obtain ⟨final, ran, endpc, endstatus, enddepth, out⟩ := return_failure r s.w8 r.status rpc rfl nonzero statusBound rd depthBound
    exact ⟨t, r, final, run, next, rpc, rdepth, statusBound, parent, Or.inr ⟨eq, nonzero, ran, endpc, enddepth, endstatus, out⟩⟩

def transferView (s : MachineFrame.State) : Transfer.State :=
  { pc := helperAddress + s.pc, x0 := s.x0, x1 := s.x1, x2 := s.x2,
    x20 := s.x20, x22 := s.x22, sp := s.sp, w8 := s.x8,
    depth := s.depth, slot := s.slot, lr := s.x30 }

theorem entry_transfer (s : MachineFrame.State)
    (pc : s.pc = 0) (stack : 1120 ≤ s.sp) (top : s.sp < 2^64)
    (align : s.sp % 16 = 0) (positive : 0 < s.x1) (argBound : s.x1 < 2^63)
    (_depthPos : 1 ≤ s.depth) (admitted : s.depth < 256) :
    ∃ entered child, MachineFrame.run frameWords 15 s = some entered ∧
      execute actual (transferView entered) = some child ∧ child.pc = helperAddress ∧
      child.x1 = s.x1 - 1 ∧ child.depth = s.depth + 1 ∧
      child.sp = entered.sp ∧ child.x0 = entered.x20 ∧ child.x2 = entered.sp + 24 ∧ child.lr = helperAddress + 0xdc := by
  have db : s.depth < 2^32 := by omega
  obtain ⟨e, run, next, esp, ex1, _, _, _, _, _, ex8, _⟩ :=
    MachineFrame.entry s pc stack top align db
  have entryRun : MachineFrame.run frameWords 15 s = some e := by
    rw [frame_words]
    exact run
  have epc : e.pc = 0xb4 := by simpa [admitted] using next
  have viewpc : (transferView e).pc = helperAddress + 0xb4 := by simp [transferView, epc]
  have vp : 0 < (transferView e).x1 := by simpa [transferView, ex1] using positive
  have va : (transferView e).x1 < 2^63 := by simpa [transferView, ex1] using argBound
  have vd : (transferView e).w8 < 256 := by simpa [transferView, ex8] using admitted
  have vs : (transferView e).sp + 24 < 2^64 := by
    simp only [transferView]
    omega
  obtain ⟨child, runChild, nextChild, clr, arg, _, cx0, cx2, _, childDepth, csp, _⟩ := linked (transferView e) helperAddress viewpc vp va vd vs
  exact ⟨e, child, entryRun, runChild, nextChild, by simpa [transferView, ex1] using arg,
    by simpa [transferView, ex8] using childDepth, by simpa [transferView] using csp,
    by simpa [transferView] using cx0, by simpa [transferView] using cx2, clr⟩

theorem success_return_exit (frame : MachineFrame.State) (r : ReturnPath.State) (d : Nat)
    (_samePC : frame.pc = r.pc) (_sameDepth : frame.depth = r.depth)
    (_sameStatus : frame.x0 = r.status) (rpc : r.pc = 0xdc)
    (status : r.status = 0) (slot : r.slot = 0) (depth : r.depth = d+1)
    (bound : d < 256) (guard : frame.currentCanary = frame.savedCanary)
    (top : frame.sp + 1120 < 2^64) :
    ∃ mid final,
      ReturnPath.run returnWords 11 r = some mid ∧ mid.output = some 0 ∧ mid.depth = d ∧
      MachineFrame.run frameWords 12 {frame with pc := mid.pc, depth := mid.depth, x0 := mid.status, output := mid.output} = some final ∧
      final.pc = frame.saved30 ∧ final.sp = frame.sp + 1120 ∧ final.x0 = 0 ∧
      final.depth = d ∧ final.output = some 0 ∧ final.x18 = frame.x18 ∧ final.x19 = frame.saved19 ∧ final.x20 = frame.saved20 ∧
      final.x21 = frame.saved21 ∧ final.x22 = frame.saved22 ∧ final.x27 = frame.saved27 ∧
      final.x28 = frame.saved28 ∧ final.x29 = frame.saved29 ∧ final.x30 = frame.saved30 := by
  obtain ⟨mid, ran, endpc, endstatus, enddepth, out⟩ := return_success r d rpc status slot depth bound
  let resumed : MachineFrame.State := {frame with pc := mid.pc, depth := mid.depth, x0 := mid.status, output := mid.output}
  have rp : resumed.pc = 0x84 := by simp [resumed, endpc]
  have rg : resumed.currentCanary = resumed.savedCanary := by simpa [resumed] using guard
  have rt : resumed.sp + 1120 < 2^64 := by simpa [resumed] using top
  obtain ⟨final, erun, target, sp, x0, finalDepth, finalOutput, x18, x19, x20, x21, x22, x27, x28, x29, x30⟩ :=
    MachineFrame.exit resumed rp rg rt
  have linkedRun : MachineFrame.run frameWords 12 resumed = some final := by
    rw [frame_words]
    exact erun
  exact ⟨mid, final, ran, out, enddepth, linkedRun, by simpa [resumed] using target,
    by simpa [resumed] using sp, by simpa [resumed, endstatus] using x0,
    by simpa [resumed, enddepth] using finalDepth, by simpa [resumed, out] using finalOutput,
    by simpa [resumed] using x18, by simpa [resumed] using x19, by simpa [resumed] using x20,
    by simpa [resumed] using x21, by simpa [resumed] using x22, by simpa [resumed] using x27,
    by simpa [resumed] using x28, by simpa [resumed] using x29, by simpa [resumed] using x30⟩

#print axioms success_return_exit
def returnView (t : Transfer.State) (out : Option Nat) : ReturnPath.State :=
  { pc := t.pc - helperAddress, x1 := t.x1, status := t.x0, depth := t.depth,
    w8 := t.w8, x21 := t.x22, slot := t.slot, output := out }

/-- The admitted zero-input execution, without a child-call hypothesis. -/
theorem zero_entry_return (s : MachineFrame.State)
    (pc : s.pc = 0) (stack : 1120 ≤ s.sp) (top : s.sp < 2^64)
    (align : s.sp % 16 = 0) (x : s.x1 = 0)
    (_depthPos : 1 ≤ s.depth) (admitted : s.depth < 256)
    (stable : s.currentCanary = s.canary) :
    ∃ entered midstate after final,
      MachineFrame.run frameWords 15 s = some entered ∧
      execute (actual.take 3) (transferView entered) = some midstate ∧
      ReturnPath.run returnWords 8 (returnView midstate entered.output) = some after ∧
      MachineFrame.run frameWords 12 {entered with pc := after.pc, depth := after.depth, x0 := after.status, output := after.output} = some final ∧
      final.pc = s.x30 ∧ final.sp = s.sp ∧ final.x0 = 0 ∧ final.depth = s.depth ∧
      final.output = some 0 ∧ final.x18 = s.x18 ∧ final.x19 = s.x19 ∧
      final.x20 = s.x20 ∧ final.x21 = s.x21 ∧ final.x22 = s.x22 ∧
      final.x27 = s.x27 ∧ final.x28 = s.x28 ∧ final.x29 = s.x29 ∧ final.x30 = s.x30 := by
  have db : s.depth < 2^32 := by omega
  obtain ⟨e, run, next, esp, ex1, _, _, _, _, _, ex8, _, _, _, savedGuard,
    current, _, save19, save20, save21, save22, save27, save28, save29, save30⟩ :=
    MachineFrame.entry s pc stack top align db
  have erun : MachineFrame.run frameWords 15 s = some e := by rw [frame_words]; exact run
  have epc : e.pc = 0xb4 := by simpa [admitted] using next
  have vpc : (transferView e).pc = helperAddress + 0xb4 := by simp [transferView, epc]
  have vx : (transferView e).x1 = 0 := by simpa [transferView, ex1] using x
  have vd : (transferView e).w8 < 256 := by simpa [transferView, ex8] using admitted
  obtain ⟨t, trun, tpc, tx, _, tw⟩ := Transfer.zeroPrefix (transferView e) helperAddress vpc vx vd
  have atrun : execute (actual.take 3) (transferView e) = some t := by rw [actual_words]; exact trun
  have rpc : (returnView t e.output).pc = 0xc0 := by simp [returnView, tpc]
  have rx : (returnView t e.output).x1 = 0 := by simpa [returnView] using tx
  have rw8 : (returnView t e.output).w8 = s.depth + 1 := by simpa [returnView, transferView, ex8] using tw
  obtain ⟨r, rrun, endpc, endstatus, enddepth, out⟩ := return_zero (returnView t e.output) s.depth rpc rx rw8 admitted
  let resumed : MachineFrame.State := {e with pc := r.pc, depth := r.depth, x0 := r.status, output := r.output}
  have rcp : resumed.pc = 0x84 := by simp [resumed, endpc]
  have rg : resumed.currentCanary = resumed.savedCanary := by simp [resumed, current, savedGuard, stable]
  have rt : resumed.sp + 1120 < 2^64 := by simp only [resumed]; omega
  obtain ⟨final, er, target, sp, status, dep, output, x18, x19, x20, x21, x22, x27, x28, x29, x30⟩ :=
    MachineFrame.exit resumed rcp rg rt
  have linkedExit : MachineFrame.run frameWords 12 resumed = some final := by rw [frame_words]; exact er
  refine ⟨e, t, r, final, erun, atrun, rrun, linkedExit, ?_, ?_, ?_, ?_, ?_, ?_, ?_, ?_, ?_, ?_, ?_, ?_, ?_, ?_⟩
  all_goals simp_all [resumed]

#print axioms zero_entry_return
theorem entry_saved (s : MachineFrame.State) (pc : s.pc = 0)
    (stack : 1120 ≤ s.sp) (top : s.sp < 2^64) (align : s.sp % 16 = 0)
    (depth : s.depth < 2^32) :
    ∃ e, MachineFrame.run frameWords 15 s = some e ∧ e.sp = s.sp - 1120 ∧ e.saved30 = s.x30 := by
  obtain ⟨e, run, _, esp, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, saved⟩ :=
    MachineFrame.entry s pc stack top align depth
  exact ⟨e, by simpa [frame_words] using run, esp, saved⟩

attribute [irreducible] MachineFrame.run ReturnPath.run Transfer.execute actual frameWords returnWords

/-- Admissible per-frame facts; stack separation between a parent and its
child is represented by distinct immutable frame states in the relation. -/
structure Ready (s : MachineFrame.State) (d : Nat) : Prop where
  pc : s.pc = 0
  depth : s.depth = d
  stack : 1120 ≤ s.sp
  top : s.sp < 2^64
  align : s.sp % 16 = 0
  positive : 1 ≤ d
  admitted : d < 256
  guard : s.currentCanary = s.canary

def zeroTrace (s f : MachineFrame.State) : Prop :=
  ∃ e t r, MachineFrame.run frameWords 15 s = some e ∧
    execute (actual.take 3) (transferView e) = some t ∧
    ReturnPath.run returnWords 8 (returnView t e.output) = some r ∧
    MachineFrame.run frameWords 12 {e with pc := r.pc, depth := r.depth, x0 := r.status, output := r.output} = some f

def childEntry (e : MachineFrame.State) (t : Transfer.State) : MachineFrame.State :=
  {e with pc := 0, sp := t.sp, x0 := t.x0, x1 := t.x1, x2 := t.x2, x22 := t.x22, x30 := t.lr, depth := t.depth, output := none}

def childReturn (e child : MachineFrame.State) : ReturnPath.State :=
  {pc := if child.pc = helperAddress + 0xdc then 0xdc else child.pc - helperAddress, x1 := 0, status := child.x0, depth := child.depth,
    w8 := 0, x21 := 0, slot := child.output.getD 0, output := e.output}

def caller (e child : MachineFrame.State) : MachineFrame.State :=
  {e with pc := (childReturn e child).pc, x0 := child.x0, depth := child.depth}

def resumedCaller (e child : MachineFrame.State) (r : ReturnPath.State) : MachineFrame.State :=
  {caller e child with pc := r.pc, x0 := r.status, depth := r.depth, output := r.output}

inductive MachineRun : Nat → Nat → MachineFrame.State → MachineFrame.State → Prop where
  | zero (s f : MachineFrame.State) (d : Nat) (ready : Ready s d)
      (arg : s.x1 = 0) (trace : zeroTrace s f) : MachineRun 0 d s f
  | step (s e : MachineFrame.State) (t : Transfer.State)
      (child midFinal : MachineFrame.State) (mid : ReturnPath.State) (n d : Nat)
      (ready : Ready s d) (arg : s.x1 = n+1) (bound : n+1+d < 256)
      (entry : MachineFrame.run frameWords 15 s = some e)
      (transfer : execute actual (transferView e) = some t)
      (childArg : t.x1 = n) (childDepth : t.depth = d+1)
      (childLR : t.lr = helperAddress + 0xdc) (childSP : t.sp = e.sp)
      (childRun : MachineRun n (d+1) (childEntry e t) child)
      (isolatedGuard : e.currentCanary = e.savedCanary)
      (isolatedStack : e.sp + 1120 < 2^64)
      (ret : ReturnPath.run returnWords 11 (childReturn e child) = some mid)
      (exit : MachineFrame.run frameWords 12 (resumedCaller e child mid) = some midFinal) :
      MachineRun (n+1) d s midFinal

/-- For every finite linked execution, the recursive child's success is
obtained from the inductive hypothesis, not assumed as an ABI outcome. -/
theorem machineRun_sound {n d s f} (run : MachineRun n d s f) :
    f.x0 = 0 ∧ f.depth = d ∧ f.output = some 0 ∧ f.pc = s.x30 ∧ f.sp = s.sp := by
  induction run with
  | zero s f d ready arg trace =>
      obtain ⟨e, t, r, entry, transfer, ret, exit⟩ := trace
      have bound : s.depth < 256 := by simpa [ready.depth] using ready.admitted
      obtain ⟨e', t', r', f', entry', transfer', ret', exit', finalPC, finalSP, status, depth, output, _⟩ :=
        zero_entry_return s ready.pc ready.stack ready.top ready.align arg (by simpa [ready.depth] using ready.positive) bound ready.guard
      have he : e = e' := Option.some.inj (entry.symm.trans entry')
      subst e'
      have ht : t = t' := Option.some.inj (transfer.symm.trans transfer')
      subst t'
      have hr : r = r' := Option.some.inj (ret.symm.trans ret')
      subst r'
      have hf : f = f' := Option.some.inj (exit.symm.trans exit')
      subst f'
      exact ⟨status, by simpa [ready.depth] using depth, output, finalPC, finalSP⟩
  | step s e t child final mid n d ready arg bound entry transfer childArg childDepth childLR childSP childRun guard stack ret exit ih =>
      rcases ih with ⟨childStatus, childFinalDepth, childOutput, childPC, _⟩
      have dBound : d < 256 := by omega
      have childReturnPC : child.pc = helperAddress + 0xdc := by simpa [childEntry, childLR] using childPC
      have rpc : (childReturn e child).pc = 0xdc := by simp [childReturn, childReturnPC]
      have status : (childReturn e child).status = 0 := by simpa [childReturn] using childStatus
      have slot : (childReturn e child).slot = 0 := by simp [childReturn, childOutput]
      have depth : (childReturn e child).depth = d+1 := by simpa [childReturn] using childFinalDepth
      obtain ⟨r', f', ret', output, depth', exit', finalPC, finalSP, finalStatus, finalDepth, finalOutput, _⟩ :=
        success_return_exit (caller e child) (childReturn e child) d rfl rfl rfl rpc status slot depth dBound (by simpa [caller] using guard) (by simpa [caller] using stack)
      have hm : mid = r' := Option.some.inj (ret.symm.trans ret')
      subst r'
      have hf : final = f' := Option.some.inj (exit.symm.trans (by simpa [resumedCaller, caller] using exit'))
      subst f'
      obtain ⟨e', actualEntry, esp, esaved30⟩ :=
        entry_saved s ready.pc ready.stack ready.top ready.align (by rw [ready.depth]; omega)
      have ee : e = e' := Option.some.inj (entry.symm.trans actualEntry)
      subst e'
      have stackMin := ready.stack
      exact ⟨finalStatus, finalDepth, finalOutput, by simpa [caller, esaved30] using finalPC,
        by simp only [caller] at finalSP; omega⟩

/-- A frame allocator and memory-isolation contract supplies a ready child and
retains the parent frame; it does not assert a child result or execution. -/
def FrameIsolation : Prop :=
  ∀ (n d : Nat) (s e : MachineFrame.State) (t : Transfer.State),
    Ready s d → s.x1 = n+1 → n+1+d < 256 →
    1120 * (n+2) ≤ s.sp → MachineFrame.run frameWords 15 s = some e →
    execute actual (transferView e) = some t →
    Ready (childEntry e t) (d+1) ∧
      1120 * (n+1) ≤ (childEntry e t).sp ∧
      e.currentCanary = e.savedCanary ∧ e.sp + 1120 < 2^64

/-- Construct the isolation contract from this model's immutable disjoint
frame fields and the concrete entry/transfer state equations. -/
theorem modeled_isolation : FrameIsolation := by
  intro n d s e t ready arg bound enough entry transfer
  have argPos : 0 < s.x1 := by omega
  have argBound : s.x1 < 2^63 := by omega
  have admitted : s.depth < 256 := by simpa [ready.depth] using ready.admitted
  obtain ⟨e', t', entry', transfer', _, _, td, tsp, _, _, _⟩ :=
    entry_transfer s ready.pc ready.stack ready.top ready.align argPos argBound (by simpa [ready.depth] using ready.positive) admitted
  have ee : e = e' := Option.some.inj (entry.symm.trans entry')
  subst e'
  have tt : t = t' := Option.some.inj (transfer.symm.trans transfer')
  subst t'
  obtain ⟨e', entryRaw, _, esp, _, _, _, _, _, _, _, _, _, _, saved, current, canary, _⟩ :=
    MachineFrame.entry s ready.pc ready.stack ready.top ready.align (by rw [ready.depth]; omega)
  have ee : e = e' := Option.some.inj (entry.symm.trans (by simpa [frame_words] using entryRaw))
  subst e'
  have childDepth : (childEntry e t).depth = d+1 := by simpa [childEntry, ready.depth] using td
  have childSP : (childEntry e t).sp = s.sp - 1120 := by simp [childEntry, tsp, esp]
  have childGuard : (childEntry e t).currentCanary = (childEntry e t).canary := by
    simp [childEntry, current, canary, ready.guard]
  have parentGuard : e.currentCanary = e.savedCanary := by simp [current, saved, ready.guard]
  have stackTop := ready.top
  have stackAlign := ready.align
  have stackMin := ready.stack
  constructor
  · refine ⟨rfl, childDepth, ?_, ?_, ?_, by omega, by omega, childGuard⟩
    · rw [childSP]; omega
    · rw [childSP]; omega
    · rw [childSP]; omega
  constructor
  · rw [childSP]; omega
  exact ⟨parentGuard, by rw [esp]; omega⟩

#print axioms modeled_isolation

/-- Every input below the depth ceiling has a finite linked execution under
that constructive child-frame and preserved-parent contract. -/
theorem machineRun_total (isolation : FrameIsolation) :
    ∀ n d s, Ready s d → s.x1 = n → n+d < 256 →
      1120 * (n+1) ≤ s.sp → ∃ f, MachineRun n d s f := by
  intro n
  induction n with
  | zero =>
      intro d s ready arg _ _
      have bound : s.depth < 256 := by simpa [ready.depth] using ready.admitted
      obtain ⟨e, t, r, f, entry, transfer, ret, exit, _⟩ :=
        zero_entry_return s ready.pc ready.stack ready.top ready.align arg (by simpa [ready.depth] using ready.positive) bound ready.guard
      exact ⟨f, MachineRun.zero s f d ready arg ⟨e, t, r, entry, transfer, ret, exit⟩⟩
  | succ n ih =>
      intro d s ready arg bound enough
      have argPos : 0 < s.x1 := by omega
      have argBound : s.x1 < 2^63 := by omega
      have admitted : s.depth < 256 := by simpa [ready.depth] using ready.admitted
      obtain ⟨e, t, entry, transfer, _, tArg, tDepth, childSP, _, _, childLR⟩ :=
        entry_transfer s ready.pc ready.stack ready.top ready.align argPos argBound (by simpa [ready.depth] using ready.positive) admitted
      have ta : t.x1 = n := by omega
      have td : t.depth = d+1 := by simpa [ready.depth] using tDepth
      obtain ⟨childReady, childSpace, guard, stack⟩ :=
        isolation n d s e t ready arg bound enough entry transfer
      have childBound : n + (d+1) < 256 := by omega
      have childArg : (childEntry e t).x1 = n := by simpa [childEntry] using ta
      obtain ⟨child, childRun⟩ := ih (d+1) (childEntry e t) childReady childArg childBound childSpace
      obtain ⟨childStatus, childFinalDepth, childOutput, childPC, _⟩ := machineRun_sound childRun
      have dBound : d < 256 := by omega
      have childReturnPC : child.pc = helperAddress + 0xdc := by simpa [childEntry, childLR] using childPC
      have rpc : (childReturn e child).pc = 0xdc := by simp [childReturn, childReturnPC]
      have status : (childReturn e child).status = 0 := by simpa [childReturn] using childStatus
      have slot : (childReturn e child).slot = 0 := by simp [childReturn, childOutput]
      have depth : (childReturn e child).depth = d+1 := by simpa [childReturn] using childFinalDepth
      obtain ⟨mid, f, ret, _, _, exit, _⟩ :=
        success_return_exit (caller e child) (childReturn e child) d rfl rfl rfl rpc status slot depth dBound (by simpa [caller] using guard) (by simpa [caller] using stack)
      have exit' : MachineFrame.run frameWords 12 (resumedCaller e child mid) = some f := by
        simpa [resumedCaller, caller] using exit
      exact ⟨f, MachineRun.step s e t child f mid n d ready arg bound entry transfer ta td childLR childSP childRun guard stack ret exit'⟩

theorem machineRun_success (isolation : FrameIsolation) (n d : Nat) (s : MachineFrame.State)
    (ready : Ready s d) (arg : s.x1 = n) (bound : n+d < 256)
    (space : 1120 * (n+1) ≤ s.sp) :
    ∃ f, MachineRun n d s f ∧ f.x0 = 0 ∧ f.depth = d ∧ f.output = some 0 ∧ f.pc = s.x30 ∧ f.sp = s.sp := by
  obtain ⟨f, run⟩ := machineRun_total isolation n d s ready arg bound space
  exact ⟨f, run, machineRun_sound run⟩

theorem machineRun_closed (n d : Nat) (s : MachineFrame.State)
    (ready : Ready s d) (arg : s.x1 = n) (bound : n+d < 256)
    (space : 1120 * (n+1) ≤ s.sp) :
    ∃ f, MachineRun n d s f ∧ f.x0 = 0 ∧ f.depth = d ∧ f.output = some 0 ∧ f.pc = s.x30 ∧ f.sp = s.sp :=
  machineRun_success modeled_isolation n d s ready arg bound space

#print axioms machineRun_closed
#print axioms machineRun_success
#print axioms machineRun_total
#print axioms machineRun_sound
#print axioms frame_words
#print axioms entry_transfer
#print axioms total_outcome
#print axioms recursive_return
#print axioms return_words
#print axioms return_zero
#print axioms return_success
#print axioms return_failure
#print axioms actual_words
#print axioms helper_valid
#print axioms linked
#print axioms frame_step
#print axioms specialized
#print axioms composed
end LinkedTransfer
""".replace("WORDS", literal)
        .replace("RETURNS", ", ".join(f"({a}, {b})" for a, b in returns))
        .replace("FRAMES", ", ".join(f"({a}, {b})" for a, b in frames))
        .replace("ADDRESS", str(helper))
    )
    status = [(i, image.word(helper + i)) for i in range(0x3C, 0x80, 4)]
    push = image.symbols.get("_spx_status_arena_push")
    require(
        type(push) is int and image.text_start <= push < image.text_end,
        "missing status runtime",
    )
    page = (helper + 0x3C) & ~4095
    for offset, expected in [
        (0xF3F, b"semaprax.status.v1\0"),
        (0xEF3, b"semaprax.runtime.v1\0"),
    ]:
        require(
            image.read(page + offset, len(expected)) == expected,
            "linked status string drift",
        )
    payload = int.from_bytes(image.read(page + 0xE60, 16), "little")
    constants = f"""
namespace LinkedTransfer
def statusWords : List Nat := {[word for _, word in status]}
def pushAddress : Nat := {push}
def payload : Nat := {payload}
end LinkedTransfer
"""
    doc = prefix + generated + constants + (HERE / "Exhaustion.lean").read_text()
    return doc.encode(), words, returns, frames, status


def runtime_document(image, n):
    doc, words, returns, frames, status = document(image)
    arena_text, publication = arena.document(image)
    entry_text, initial = entry.document(image, n)
    suffix = "\n".join((arena_text, entry_text, (HERE / "Runtime.lean").read_text()))
    return doc + suffix.encode(), words, returns, frames, status, publication, initial


def check(image, lean, work, *, argument=None):
    # Direct instruction mutation tests have no source. The production study
    # always supplies the independently parsed source literal.
    if argument is None:
        argument = (image.word(image.entry + 112) >> 5) & 0xFFFF
    doc, words, returns, frames, status, publication, initial = runtime_document(
        image, argument
    )
    continuation, final = exit_path.document(image)
    doc += (continuation + "\n" + (HERE / "Outcome.lean").read_text()).encode()
    path = work / "linked-transfer.lean"
    path.write_bytes(doc)
    result = subprocess.run(
        [str(lean), "-j1", "-M1800", "-T500000", str(path)],
        cwd=work,
        env={"LC_ALL": "C", "TMPDIR": str(work), "PATH": "/usr/bin:/bin"},
        stdin=subprocess.DEVNULL,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        timeout=60,
    )
    output = result.stdout.decode("utf-8")
    required = (
        *exit_path.REQUIRED,
        "'LinkedExit.observable' depends on axioms: [propext, Classical.choice, Quot.sound]",
        *entry.REQUIRED,
        *arena.REQUIRED,
        "'LinkedEntry.runtime' depends on axioms: [propext, Classical.choice, Quot.sound]",
        "'LinkedTransfer.Limit.linked' does not depend on any axioms",
        "'LinkedTransfer.Limit.push' depends on axioms: [propext, Quot.sound]",
        "'LinkedTransfer.failure_run' depends on axioms: [propext, Classical.choice, Quot.sound]",
        "'LinkedTransfer.linked_countdown' depends on axioms: [propext, Classical.choice, Quot.sound]",
        "'Transfer.transfer' depends on axioms: [propext, Quot.sound]",
        "'Transfer.zeroPrefix' depends on axioms: [propext, Quot.sound]",
        "'MachineFrame.entry' depends on axioms: [propext, Classical.choice, Quot.sound]",
        "'MachineFrame.mismatch' depends on axioms: [propext, Classical.choice, Quot.sound]",
        "'MachineFrame.exit' depends on axioms: [propext, Classical.choice, Quot.sound]",
        "'LinkedTransfer.frame_words' does not depend on any axioms",
        "'LinkedTransfer.entry_transfer' depends on axioms: [propext, Classical.choice, Quot.sound]",
        "'LinkedTransfer.success_return_exit' depends on axioms: [propext, Classical.choice, Quot.sound]",
        "'LinkedTransfer.zero_entry_return' depends on axioms: [propext, Classical.choice, Quot.sound]",
        "'LinkedTransfer.machineRun_sound' depends on axioms: [propext, Classical.choice, Quot.sound]",
        "'LinkedTransfer.machineRun_total' depends on axioms: [propext, Classical.choice, Quot.sound]",
        "'LinkedTransfer.machineRun_success' depends on axioms: [propext, Classical.choice, Quot.sound]",
        "'LinkedTransfer.modeled_isolation' depends on axioms: [propext, Classical.choice, Quot.sound]",
        "'LinkedTransfer.machineRun_closed' depends on axioms: [propext, Classical.choice, Quot.sound]",
        "'LinkedTransfer.actual_words' does not depend on any axioms",
        "'LinkedTransfer.return_words' does not depend on any axioms",
        "'LinkedTransfer.total_outcome' depends on axioms: [propext, Quot.sound]",
        "'LinkedTransfer.recursive_return' depends on axioms: [propext, Classical.choice, Quot.sound]",
        "'LinkedTransfer.return_zero' depends on axioms: [propext, Classical.choice, Quot.sound]",
        "'LinkedTransfer.return_success' depends on axioms: [propext, Classical.choice, Quot.sound]",
        "'LinkedTransfer.return_failure' depends on axioms: [propext, Classical.choice, Quot.sound]",
        "'LinkedTransfer.linked' depends on axioms: [propext, Quot.sound]",
        "'LinkedTransfer.helper_valid' does not depend on any axioms",
        "'LinkedTransfer.specialized' depends on axioms: [propext, Quot.sound]",
        "'LinkedTransfer.composed' depends on axioms: [propext, Quot.sound]",
        "'LinkedTransfer.frame_step' depends on axioms: [propext, Quot.sound]",
    )
    require(
        result.returncode == 0
        and path.read_bytes() == doc
        and not result.stderr
        and "sorryAx" not in output
        and "warning:" not in output
        and all(line in output.splitlines() for line in required),
        "linked Lean proof refused",
    )
    return {
        "helper": image.symbols[HELPER],
        "block_offset": START,
        "arena": publication,
        "initial": initial,
        "exit": final,
        "words": words,
        "return_words": returns,
        "frame_words": frames,
        "status_words": status,
        "theorem_source": review.digest(doc),
        "lean_output": review.digest(result.stdout),
    }
