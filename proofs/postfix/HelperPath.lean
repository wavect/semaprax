-- Copyright 2026 Anthropic PBC
-- SPDX-License-Identifier: Apache-2.0
-- A continuation-based connection between the checked success path and return.
import HelperJoined

set_option maxHeartbeats 1500000
namespace HelperPath
open X86 X86.User X86.User.Linux WpEnv X86.Insn HelperEpilogue HelperSuccess

-- A mapped saved frame in the *post-store* memory. In particular, Restarts
-- is explicit: it is not inferred from its pre-store counterpart.
structure Frame (s : WpEnv) (x : InstrState)
    (p0 p1 p2 p3 p4 : U64) (v0 v1 v2 v3 target : U64) : Prop where
  plain : Plain x.saved.user
  restarts : s.Restarts x
  align0 : p0.toNat % 8 = 0
  align1 : p1.toNat % 8 = 0
  align2 : p2.toNat % 8 = 0
  align3 : p3.toNat % 8 = 0
  align4 : p4.toNat % 8 = 0
  low0 : p0.toNat < 2 ^ 47
  low1 : p1.toNat < 2 ^ 47
  low2 : p2.toNat < 2 ^ 47
  low3 : p3.toNat < 2 ^ 47
  low4 : p4.toNat < 2 ^ 47
  targetLow : target.toNat < 2 ^ 47
  step01 : p0 + 8#64 = p1
  step12 : p1 + 8#64 = p2
  step23 : p2 + 8#64 = p3
  step34 : p3 + 8#64 = p4
  slot0 : PointsTo s.space s.footprint x.mem .read p0.toNat v0.toBytes
  slot1 : PointsTo s.space s.footprint x.mem .read p1.toNat v1.toBytes
  slot2 : PointsTo s.space s.footprint x.mem .read p2.toNat v2.toBytes
  slot3 : PointsTo s.space s.footprint x.mem .read p3.toNat v3.toBytes
  slot4 : PointsTo s.space s.footprint x.mem .read p4.toNat target.toBytes

-- This name keeps the seven-instruction tail opaque at the prefix boundary.
def ReturnContinuation (s : WpEnv) (a : IntRegs) (x : InstrState) (base : U64)
    (p4 v0 v1 v2 v3 target : U64) : Prop :=
  s.Computes movStatus {a with rip := base + 587#64} x fun b mb =>
    s.Computes skipScratch {b with rip := base + 591#64} {x with mem := mb} fun c mc =>
      s.Computes (Demo.pop .rbx) {c with rip := base + 592#64} {x with mem := mc} fun d md =>
        s.Computes (Demo.pop .r14) {d with rip := base + 594#64} {x with mem := md} fun e me =>
          s.Computes (Demo.pop .r15) {e with rip := base + 596#64} {x with mem := me} fun f mf =>
            s.Computes (Demo.pop .rbp) {f with rip := base + 597#64} {x with mem := mf} fun g mg =>
              s.Computes returnInsn {g with rip := base + 598#64} {x with mem := mg} fun h mem =>
                h.gpr.get .rax = 0#64 ∧ h.gpr.get .rbx = v0 ∧ h.gpr.get .r14 = v1 ∧
                h.gpr.get .r15 = v2 ∧ h.gpr.get .rbp = v3 ∧ h.gpr.get .rsp = p4 + 8#64 ∧
                h.rip = target ∧ mem = x.mem

theorem returnContinuation {s : WpEnv} {a : IntRegs} {x : InstrState} {base : U64}
    {p0 p1 p2 p3 p4 v0 v1 v2 v3 target : U64}
    (frame : Frame s x p0 p1 p2 p3 p4 v0 v1 v2 v3 target)
    (rsp : a.gpr.get .rsp + 8#64 = p0) (status : a.gpr.get .rbp = 0#64) :
    ReturnContinuation s a x base p4 v0 v1 v2 v3 target := by
  unfold ReturnContinuation
  have h := HelperJoined.epilogue (s := s) (a := a) (x := x)
    (pc0 := base + 587#64) (pc1 := base + 591#64) (pc2 := base + 592#64)
    (pc3 := base + 594#64) (pc4 := base + 596#64) (pc5 := base + 597#64)
    frame.plain frame.restarts frame.align0 frame.align1 frame.align2 frame.align3 frame.align4
    frame.low0 frame.low1 frame.low2 frame.low3 frame.low4 frame.targetLow
    frame.step01 frame.step12 frame.step23 frame.step34 rsp status
    frame.slot0 frame.slot1 frame.slot2 frame.slot3 frame.slot4
  have retPC : base + 597#64 + 1#64 = base + 598#64 := by
    rw [BitVec.add_assoc]
    rfl
  simpa only [retPC] using h

-- The first five instructions stop at a caller-supplied continuation. This
-- rule records RSP as well as status and memory, unlike the smaller edge rule.
def Prefix (s : WpEnv) (a : IntRegs) (x : InstrState) (base : U64)
    (i : Instr) (width : Nat) (offset : U64) (out dst : Gpr)
    (Q : IntRegs → Contents → Prop) : Prop :=
  s.Computes i {a with rip := base + BitVec.ofNat 64 (7+width)} x fun b mb =>
    s.Computes (Demo.jumpIf .noOverflow offset)
      {b with rip := base + BitVec.ofNat 64 (13+width)} {x with mem := mb} fun c mc =>
      s.Computes (HelperMemory.store out dst) {c with rip := base + 343#64}
        {x with mem := mc} fun d md =>
        s.Computes (NativeISA.clear .rbp) {d with rip := base + 345#64}
          {x with mem := md} fun e me =>
          s.Computes successJump {e with rip := base + 350#64} {x with mem := me} Q

theorem prefixRule {s : WpEnv} {a : IntRegs} {x : InstrState} {base : U64}
    {i : Instr} {width : Nat} {offset : U64} {out dst : Gpr}
    {value : HelperBranch.Binary} {over : HelperBranch.Overflow} {left right p : U64}
    {old : List Byte} {Q : IntRegs → Contents → Prop}
    (rule : HelperBranch.SetsOF i dst value over)
    (l : a.gpr.get .rsi = left) (r : a.gpr.get .rdx = right)
    (ok : over left right = false) (different : out ≠ dst) (notStack : dst ≠ .rsp)
    (address : a.gpr.get out = p)
    (offsetEq : BitVec.ofNat 64 (13+width) + offset = 340#64)
    (branchLow : (base + 340#64).toNat < 2 ^ 47)
    (jumpLow : (base + 350#64 + 235#64).toNat < 2 ^ 47)
    (plain : Plain x.saved.user) (restarts : s.Restarts x)
    (aligned : p.toNat % 8 = 0) (low : p.toNat < 2 ^ 47)
    (slot : PointsTo s.space s.footprint x.mem .write p.toNat old) (size : old.length = 8)
    (next : ∀ b m, b.gpr.get .rbp = 0#64 → b.gpr.get .rsp = a.gpr.get .rsp →
      b.rip = base + 350#64 + 235#64 →
      m = s.space.store x.mem p.toNat (value left right).toBytes → Q b m) :
    Prefix s a x base i width offset out dst Q := by
  unfold Prefix
  refine rule s _ _ _ fun flags flag => ?_
  have branch : Cond.noOverflow.holds flags = true := by
    change (!flags.of) = true
    change flags.of = over (a.gpr.get .rsi) (a.gpr.get .rdx) at flag
    rw [flag, l, r, ok]
    rfl
  have target : base + BitVec.ofNat 64 (13+width) + offset = base + 340#64 := by
    rw [BitVec.add_assoc, offsetEq]
  refine Computes.jcc (target.symm ▸ branchLow) (fun _ => ?_) (fun no => ?_)
  · simp only [l, r]
    have address' : (a.gpr.set dst (value left right)).get out = p := by
      simpa [Table.get_set, different] using address
    let pre : IntRegs := ⟨a.gpr.set dst (value left right), base + 343#64, flags⟩
    have stored := HelperMemory.store_computes (s := s) (a := pre) (x := x)
      (base := out) (src := dst) plain restarts address' aligned low slot size
    apply computesMono stored
    intro d md h
    rcases h with ⟨rfl, hm⟩
    subst md
    refine NativeISA.clear_sets .rbp s _ _ _ fun f => ?_
    let cleared : IntRegs := ⟨(pre.set .rbp 0#64).gpr, base + 350#64, f⟩
    apply computesMono (HelperSuccess.jump (s := s) (a := cleared)
      (x := {x with mem := s.space.store x.mem p.toNat (pre.gpr.get dst).toBytes}) jumpLow)
    intro z mz h
    rcases h with ⟨rfl, rfl⟩
    apply next
    · simp [cleared, pre, IntRegs.set, Table.get_set']
    · simp [cleared, pre, IntRegs.set, Table.get_set, Ne.symm notStack]
    · rfl
    · simp [pre, Table.get_set]
  · simp [branch] at no

-- The frame must refer to exactly the memory after this expression's store.
-- The model's Ordinary condition, used in the tail, includes disabled CET.
theorem path {s : WpEnv} {a : IntRegs} {x : InstrState} {base : U64}
    {i : Instr} {width : Nat} {offset : U64} {out dst : Gpr}
    {value : HelperBranch.Binary} {over : HelperBranch.Overflow} {left right p : U64}
    {old : List Byte} {p0 p1 p2 p3 p4 v0 v1 v2 v3 target : U64}
    (rule : HelperBranch.SetsOF i dst value over)
    (l : a.gpr.get .rsi = left) (r : a.gpr.get .rdx = right)
    (ok : over left right = false) (different : out ≠ dst) (notStack : dst ≠ .rsp)
    (address : a.gpr.get out = p)
    (offsetEq : BitVec.ofNat 64 (13+width) + offset = 340#64)
    (branchLow : (base + 340#64).toNat < 2 ^ 47)
    (jumpLow : (base + 350#64 + 235#64).toNat < 2 ^ 47)
    (plain : Plain x.saved.user) (restarts : s.Restarts x)
    (aligned : p.toNat % 8 = 0) (low : p.toNat < 2 ^ 47)
    (slot : PointsTo s.space s.footprint x.mem .write p.toNat old) (size : old.length = 8)
    (rsp : a.gpr.get .rsp + 8#64 = p0)
    (frame : Frame s {x with mem := s.space.store x.mem p.toNat (value left right).toBytes}
      p0 p1 p2 p3 p4 v0 v1 v2 v3 target) :
    Prefix s a x base i width offset out dst
      (fun b m => m = s.space.store x.mem p.toNat (value left right).toBytes ∧
        b.rip = base + 350#64 + 235#64 ∧
        ReturnContinuation s b {x with mem := m} base p4 v0 v1 v2 v3 target) := by
  apply prefixRule rule l r ok different notStack address offsetEq branchLow jumpLow
    plain restarts aligned low slot size
  intro b m status stack rip memory
  refine ⟨memory, rip, ?_⟩
  subst m
  apply returnContinuation frame ?_ status
  simpa [stack] using rsp

#print axioms returnContinuation
#print axioms prefixRule
#print axioms path
end HelperPath
