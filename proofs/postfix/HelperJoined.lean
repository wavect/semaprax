-- Copyright 2026 Anthropic PBC
-- SPDX-License-Identifier: Apache-2.0
-- Chained helper epilogue lemmas based on the pinned operational model.
import HelperSuccess

set_option maxHeartbeats 600000
namespace HelperJoined
open X86 X86.User X86.User.Linux WpEnv X86.Insn HelperEpilogue HelperSuccess

theorem popsAndReturnZero {s : WpEnv} {a : IntRegs} {x : InstrState}
    {p0 p1 p2 p3 p4 pc1 pc2 pc3 pc4 : U64} {v0 v1 v2 v3 target : U64}
    (plain : Plain x.saved.user) (restarts : s.Restarts x)
    (align0 : p0.toNat % 8 = 0) (align1 : p1.toNat % 8 = 0)
    (align2 : p2.toNat % 8 = 0) (align3 : p3.toNat % 8 = 0) (align4 : p4.toNat % 8 = 0)
    (low0 : p0.toNat < 2 ^ 47) (low1 : p1.toNat < 2 ^ 47)
    (low2 : p2.toNat < 2 ^ 47) (low3 : p3.toNat < 2 ^ 47) (low4 : p4.toNat < 2 ^ 47)
    (targetLow : target.toNat < 2 ^ 47)
    (step01 : p0 + 8#64 = p1) (step12 : p1 + 8#64 = p2)
    (step23 : p2 + 8#64 = p3) (step34 : p3 + 8#64 = p4)
    (rsp : a.gpr.get .rsp = p0) (status : a.gpr.get .rax = 0#64)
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
              f.gpr.get .rax = 0#64 ∧ f.gpr.get .rbx = v0 ∧ f.gpr.get .r14 = v1 ∧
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
  simp [prior, IntRegs.set, Table.get_set', mem, status]


-- mov eax, ebp; add rsp, 8; four saved-register pops; ret.
-- Each RIP supplied here is the corresponding instruction's post-fetch RIP.
theorem epilogue {s : WpEnv} {a : IntRegs} {x : InstrState}
    {p0 p1 p2 p3 p4 pc0 pc1 pc2 pc3 pc4 pc5 : U64}
    {v0 v1 v2 v3 target : U64}
    (plain : Plain x.saved.user) (restarts : s.Restarts x)
    (align0 : p0.toNat % 8 = 0) (align1 : p1.toNat % 8 = 0)
    (align2 : p2.toNat % 8 = 0) (align3 : p3.toNat % 8 = 0) (align4 : p4.toNat % 8 = 0)
    (low0 : p0.toNat < 2 ^ 47) (low1 : p1.toNat < 2 ^ 47)
    (low2 : p2.toNat < 2 ^ 47) (low3 : p3.toNat < 2 ^ 47) (low4 : p4.toNat < 2 ^ 47)
    (targetLow : target.toNat < 2 ^ 47)
    (step01 : p0 + 8#64 = p1) (step12 : p1 + 8#64 = p2)
    (step23 : p2 + 8#64 = p3) (step34 : p3 + 8#64 = p4)
    (rsp : a.gpr.get .rsp + 8#64 = p0) (status : a.gpr.get .rbp = 0#64)
    (slot0 : PointsTo s.space s.footprint x.mem .read p0.toNat v0.toBytes)
    (slot1 : PointsTo s.space s.footprint x.mem .read p1.toNat v1.toBytes)
    (slot2 : PointsTo s.space s.footprint x.mem .read p2.toNat v2.toBytes)
    (slot3 : PointsTo s.space s.footprint x.mem .read p3.toNat v3.toBytes)
    (slot4 : PointsTo s.space s.footprint x.mem .read p4.toNat target.toBytes) :
    s.Computes movStatus {a with rip := pc0} x fun b mb =>
      s.Computes skipScratch {b with rip := pc1} {x with mem := mb} fun c mc =>
        s.Computes (Demo.pop .rbx) {c with rip := pc2} {x with mem := mc} fun d md =>
          s.Computes (Demo.pop .r14) {d with rip := pc3} {x with mem := md} fun e me =>
            s.Computes (Demo.pop .r15) {e with rip := pc4} {x with mem := me} fun f mf =>
              s.Computes (Demo.pop .rbp) {f with rip := pc5} {x with mem := mf} fun g mg =>
                s.Computes returnInsn {g with rip := pc5 + 1#64} {x with mem := mg} fun h mem =>
                  h.gpr.get .rax = 0#64 ∧ h.gpr.get .rbx = v0 ∧ h.gpr.get .r14 = v1 ∧
                  h.gpr.get .r15 = v2 ∧ h.gpr.get .rbp = v3 ∧ h.gpr.get .rsp = p4 + 8#64 ∧
                  h.rip = target ∧ mem = x.mem := by
  refine statusSets s _ _ _ fun f => ?_
  refine skipSets s _ _ _ fun g => ?_
  apply popsAndReturnZero plain restarts align0 align1 align2 align3 align4 low0 low1 low2 low3 low4
    targetLow step01 step12 step23 step34 ?_ ?_ slot0 slot1 slot2 slot3 slot4
  · simpa [IntRegs.set, Table.get_set'] using rsp
  · simp [IntRegs.set, Table.get_set', status, Bits.zext]

#print axioms popsAndReturnZero
#print axioms epilogue
end HelperJoined
