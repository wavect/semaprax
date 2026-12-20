-- Copyright 2026 Anthropic PBC
-- SPDX-License-Identifier: Apache-2.0
-- Return rule built from the pinned upstream operational semantics.
import HelperEpilogue

namespace HelperReturn
open X86 X86.User X86.User.Linux WpEnv X86.Insn HelperEpilogue

theorem ret {s : WpEnv} {a : IntRegs} {x : InstrState} {p target : U64}
    (plain : Plain x.saved.user) (restarts : s.Restarts x)
    (aligned : p.toNat % 8 = 0) (low : p.toNat < 2 ^ 47)
    (targetLow : target.toNat < 2 ^ 47)
    (rsp : a.gpr.get .rsp = p)
    (held : PointsTo s.space s.footprint x.mem .read p.toNat target.toBytes) :
    s.Computes returnInsn a x fun b m =>
      b = { (a.set .rsp (p + 8#64)) with rip := target } ∧ m = x.mem := by
  rintro r o rfl
  refine .bind (.done rfl ?_)
  simp only [returnInsn, Instr.exec, Branch.run, popReturn]
  refine .bind (.bind (.done rfl ?_))
  simp only [noShadowStack o, Bool.false_eq_true, if_false]
  simp only [Sem.popValue]
  refine .bind (.done (stackOffset o) (.bind ?_))
  change r.gpr.get .rsp = p at rsp
  rw [BitVec.add_zero, rsp]
  refine .mono (.loadSlot plain restarts aligned low o held ?_) fun _ _ _ => .bind
  refine .bind (.done (moveStack o) ?_)
  refine .done rfl ?_
  have o' : Ordinary s.config { r with gpr := r.gpr.set .rsp (r.gpr.get .rsp + 8#64) } :=
    ⟨⟨o.user.code, o.user.noStep, o.user.noAlignment, o.user.keys, o.user.data, o.user.base⟩, o.system, o.hidden⟩
  simp only [jumpTo, Bits.zext, BitVec.setWidth_eq]
  refine .bind (.jump o' targetLow ?_)
  refine .done (moveStack (o'.setRip target)) ?_
  refine ⟨rfl, _, ?_, ⟨rfl, rfl⟩⟩
  simp [withIntRegs, intRegs, IntRegs.set, rsp, Table.set_set, Table.get_set]
  rfl

#print axioms ret
end HelperReturn
