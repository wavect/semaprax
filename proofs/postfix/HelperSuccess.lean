-- Copyright 2026 Anthropic PBC
-- SPDX-License-Identifier: Apache-2.0
import HelperReturn

set_option maxHeartbeats 300000

namespace HelperSuccess
open X86 X86.User X86.User.Linux WpEnv X86.Insn HelperEpilogue

theorem jump {s : WpEnv} {a : IntRegs} {x : InstrState}
    (low : (a.rip + 235#64).toNat < 2 ^ 47) :
    s.Computes successJump a x fun b m =>
      b = {a with rip := a.rip + 235#64} ∧ m = x.mem := by
  rintro r o rfl
  refine .bind (.done rfl ?_)
  simp only [successJump, Instr.exec, Branch.run]
  simp only [relativeTarget]
  refine .bind (.bind (.done rfl (.done rfl ?_)))
  simp only [jumpTo, Bits.zext, BitVec.setWidth_eq]
  exact .jump o low ⟨rfl, _, rfl, ⟨rfl, rfl⟩⟩

theorem computesMono {s : WpEnv} {i : Instr} {a : IntRegs} {x : InstrState}
    {P Q : IntRegs → Contents → Prop} (h : s.Computes i a x P)
    (k : ∀ b m, P b m → Q b m) : s.Computes i a x Q := by
  intro r o eq
  refine .mono (h r o eq) fun _ _ _ outcome => ?_
  rcases outcome with ⟨saved, b, same, premise⟩
  exact ⟨saved, b, same, k b _ premise⟩

-- Fetch addresses for the checked bytes are supplied separately, as in Edge.
theorem storeClearJump {s : WpEnv} {a : IntRegs} {x : InstrState}
    {base src : Gpr} {p : U64} {old : List Byte} {pc clearPC : U64}
    (plain : Plain x.saved.user) (restarts : s.Restarts x)
    (address : a.gpr.get base = p) (aligned : p.toNat % 8 = 0)
    (low : p.toNat < 2 ^ 47)
    (slot : PointsTo s.space s.footprint x.mem .write p.toNat old) (size : old.length = 8)
    (targetLow : (pc + 235#64).toNat < 2 ^ 47) :
    s.Computes (HelperMemory.store base src) a x fun b mb =>
      s.Computes (NativeISA.clear .rbp) { b with rip := clearPC } { x with mem := mb } fun c mc =>
        s.Computes successJump { c with rip := pc } { x with mem := mc } fun d md =>
          d.gpr.get .rbp = 0#64 ∧ d.rip = pc + 235#64 ∧
          md = s.space.store x.mem p.toNat (a.gpr.get src).toBytes := by
  apply computesMono (HelperMemory.store_computes plain restarts address aligned low slot size)
  intro b mb h
  rcases h with ⟨rfl, hm⟩
  subst mb
  refine NativeISA.clear_sets .rbp s _ _ _ fun f => ?_
  apply computesMono (jump (s := s)
    (a := ⟨(b.set .rbp 0#64).gpr, pc, f⟩)
    (x := { x with mem := s.space.store x.mem p.toNat (b.gpr.get src).toBytes }) targetLow)
  intro d md h
  rcases h with ⟨rfl, rfl⟩
  simp [IntRegs.set, Table.get_set']

-- Combined checked arithmetic, taken JNO, store, clear and relative jump.
-- Distinct output-address and destination registers rule out accidental aliasing.
theorem edgeStoreClearJump {s : WpEnv} {a : IntRegs} {x : InstrState}
    {i : Instr} {dst out : Gpr} {value : HelperBranch.Binary} {over : HelperBranch.Overflow}
    {left right : U64} {p imageBase : U64} {old : List Byte} {width : Nat} {offset : U64}
    (rule : HelperBranch.SetsOF i dst value over)
    (l : a.gpr.get .rsi = left) (r : a.gpr.get .rdx = right)
    (ok : over left right = false) (different : out ≠ dst)
    (address : a.gpr.get out = p)
    (offsetEq : BitVec.ofNat 64 (13+width) + offset = 340#64)
    (branchLow : (imageBase + 340#64).toNat < 2 ^ 47)
    (jumpLow : (imageBase + 350#64 + 235#64).toNat < 2 ^ 47)
    (plain : Plain x.saved.user) (restarts : s.Restarts x)
    (aligned : p.toNat % 8 = 0) (low : p.toNat < 2 ^ 47)
    (slot : PointsTo s.space s.footprint x.mem .write p.toNat old) (size : old.length = 8) :
    s.Computes i {a with rip := imageBase + BitVec.ofNat 64 (7+width)} x fun b mb =>
      s.Computes (Demo.jumpIf .noOverflow offset)
        {b with rip := imageBase + BitVec.ofNat 64 (13+width)} {x with mem := mb} fun c mc =>
        s.Computes (HelperMemory.store out dst) {c with rip := imageBase + 343#64}
          {x with mem := mc} fun d md =>
          s.Computes (NativeISA.clear .rbp) {d with rip := imageBase + 345#64}
            {x with mem := md} fun e me =>
            s.Computes successJump {e with rip := imageBase + 350#64} {x with mem := me}
              fun z mz => z.gpr.get .rbp = 0#64 ∧ z.rip = imageBase + 350#64 + 235#64 ∧
                mz = s.space.store x.mem p.toNat (value left right).toBytes := by
  refine rule s _ _ _ fun f flag => ?_
  have branch : Cond.noOverflow.holds f = true := by
    change (!f.of) = true
    change f.of = over (a.gpr.get .rsi) (a.gpr.get .rdx) at flag
    rw [flag, l, r, ok]
    rfl
  have target : imageBase + BitVec.ofNat 64 (13+width) + offset = imageBase + 340#64 := by
    rw [BitVec.add_assoc, offsetEq]
  refine Computes.jcc (target.symm ▸ branchLow) (fun _ => ?_) (fun no => ?_)
  · have address' : (a.gpr.set dst (value left right)).get out = p := by
      simpa [Table.get_set, different] using address
    have h := storeClearJump (s := s)
      (a := ⟨a.gpr.set dst (value left right), imageBase + 343#64, f⟩)
      (x := x) (base := out) (src := dst) (pc := imageBase + 350#64)
      (clearPC := imageBase + 345#64) plain restarts address' aligned low slot size jumpLow
    simpa [IntRegs.set, Table.get_set, l, r] using h
  · simp [branch] at no

-- Each word must be mapped and authenticated by the caller. The return
-- target is a low canonical address and CET shadow stacks are disabled by
-- the model's Ordinary hypothesis.
theorem popsAndReturn {s : WpEnv} {a : IntRegs} {x : InstrState}
    {p0 p1 p2 p3 p4 pc1 pc2 pc3 pc4 : U64} {v0 v1 v2 v3 target : U64}
    (plain : Plain x.saved.user) (restarts : s.Restarts x)
    (align0 : p0.toNat % 8 = 0) (align1 : p1.toNat % 8 = 0)
    (align2 : p2.toNat % 8 = 0) (align3 : p3.toNat % 8 = 0) (align4 : p4.toNat % 8 = 0)
    (low0 : p0.toNat < 2 ^ 47) (low1 : p1.toNat < 2 ^ 47)
    (low2 : p2.toNat < 2 ^ 47) (low3 : p3.toNat < 2 ^ 47) (low4 : p4.toNat < 2 ^ 47)
    (targetLow : target.toNat < 2 ^ 47)
    (step01 : p0 + 8#64 = p1) (step12 : p1 + 8#64 = p2)
    (step23 : p2 + 8#64 = p3) (step34 : p3 + 8#64 = p4)
    (rsp : a.gpr.get .rsp = p0)
    (slot0 : PointsTo s.space s.footprint x.mem .read p0.toNat v0.toBytes)
    (slot1 : PointsTo s.space s.footprint x.mem .read p1.toNat v1.toBytes)
    (slot2 : PointsTo s.space s.footprint x.mem .read p2.toNat v2.toBytes)
    (slot3 : PointsTo s.space s.footprint x.mem .read p3.toNat v3.toBytes)
    (slot4 : PointsTo s.space s.footprint x.mem .read p4.toNat target.toBytes) :
    s.Computes (Demo.pop .rbx) a x fun b mb =>
      s.Computes (Demo.pop .r14) { b with rip := pc1 } { x with mem := mb } fun c mc =>
        s.Computes (Demo.pop .r15) { c with rip := pc2 } { x with mem := mc } fun d md =>
          s.Computes (Demo.pop .rbp) { d with rip := pc3 } { x with mem := md } fun e me =>
            s.Computes returnInsn { e with rip := pc4 } { x with mem := me } fun f mem =>
              f.gpr.get .rbx = v0 ∧ f.gpr.get .r14 = v1 ∧
              f.gpr.get .r15 = v2 ∧ f.gpr.get .rbp = v3 ∧
              f.gpr.get .rsp = p4 + 8#64 ∧ f.rip = target ∧ mem = x.mem := by
  refine .pop plain restarts align0 low0 rsp slot0 ?_
  have rsp1 : (((a.set .rsp (p0 + 8#64)).set .rbx v0).gpr.get .rsp) = p1 := by
    simpa [IntRegs.set, Table.get_set'] using step01
  refine .pop plain restarts align1 low1 rsp1 slot1 ?_
  have rsp2 : (((((a.set .rsp (p0 + 8#64)).set .rbx v0).set .rsp (p1 + 8#64)).set .r14 v1).gpr.get .rsp) = p2 := by
    simpa [IntRegs.set, Table.get_set'] using step12
  refine .pop plain restarts align2 low2 rsp2 slot2 ?_
  have rsp3 : (((((((a.set .rsp (p0 + 8#64)).set .rbx v0).set .rsp (p1 + 8#64)).set .r14 v1).set .rsp (p2 + 8#64)).set .r15 v2).gpr.get .rsp) = p3 := by
    simpa [IntRegs.set, Table.get_set'] using step23
  refine .pop plain restarts align3 low3 rsp3 slot3 ?_
  have rsp4 : (((((((((a.set .rsp (p0 + 8#64)).set .rbx v0).set .rsp (p1 + 8#64)).set .r14 v1).set .rsp (p2 + 8#64)).set .r15 v2).set .rsp (p3 + 8#64)).set .rbp v3).gpr.get .rsp) = p4 := by
    simpa [IntRegs.set, Table.get_set'] using step34
  let prior := ((((((((a.set .rsp (p0 + 8#64)).set .rbx v0).set .rsp (p1 + 8#64)).set .r14 v1).set .rsp (p2 + 8#64)).set .r15 v2).set .rsp (p3 + 8#64)).set .rbp v3)
  have h := HelperReturn.ret (a := ⟨prior.gpr, pc4, prior.flags⟩)
    plain restarts align4 low4 targetLow rsp4 slot4
  rintro r o equal
  refine .mono (h r o equal) fun _ _ _ outcome => ?_
  rcases outcome with ⟨saved, b, same, final, mem⟩
  refine ⟨saved, b, same, ?_⟩
  subst b
  simp [prior, IntRegs.set, Table.get_set', mem]

#print axioms jump
#print axioms popsAndReturn
#print axioms storeClearJump
#print axioms edgeStoreClearJump
end HelperSuccess
