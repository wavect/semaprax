-- Copyright 2026 Anthropic PBC
-- SPDX-License-Identifier: Apache-2.0
-- Uses the pinned upstream x86 instruction semantics and stack rules.
import HelperMemory

namespace HelperEpilogue
open X86 X86.User X86.User.Linux WpEnv X86.Insn

-- The upstream Ordinary hypothesis includes UserMode.noCet. Thus the return
-- proof cannot silently assume a shadow-stack slot that the replay lacks.
theorem noShadowStack {h : UserConfig} {r : Regs} (ordinary : Ordinary h r) :
    r.shadowActive = false := by
  simp [Regs.shadowActive, Regs.shadowEnabled, ordinary.enforcement, CetControl.ofBits, Bits.bit]

def movStatus : Instr := .move (.mov .b32 (.reg (.low .rax) (.reg (.low .rbp))))

def skipScratch : Instr :=
  .arithmetic (.alu .add .b64 (.inPlace (.reg (.low .rsp) (.imm 8#64))) .set)

def returnInsn : Instr := .branch (.ret .b64 0#16)

def successJump : Instr := .branch (.jmp .b64 235#64)

theorem clearStatus : NativeISA.Effect [49,237] .rbp (fun _ => 0#64) :=
  NativeISA.encoded (NativeISA.clear .rbp) (by kernel_rfl) (NativeISA.clear_sets _)

theorem popRbxBytes : encodePortably (Encode.baseline .long64 []) (Demo.pop .rbx) = some [91] := by kernel_rfl
theorem popR14Bytes : encodePortably (Encode.baseline .long64 []) (Demo.pop .r14) = some [65,94] := by kernel_rfl
theorem popR15Bytes : encodePortably (Encode.baseline .long64 []) (Demo.pop .r15) = some [65,95] := by kernel_rfl
theorem popRbpBytes : encodePortably (Encode.baseline .long64 []) (Demo.pop .rbp) = some [93] := by kernel_rfl
theorem returnBytes : encodePortably (Encode.baseline .long64 []) returnInsn = some [195] := by kernel_rfl
theorem jumpBytes : encodePortably (Encode.baseline .long64 []) successJump = some [233,235,0,0,0] := by kernel_rfl
theorem statusBytes : encodePortably (Encode.baseline .long64 []) movStatus = some [137,232] := by kernel_rfl
theorem skipBytes : encodePortably (Encode.baseline .long64 []) skipScratch = some [72,131,196,8] := by kernel_rfl

theorem statusSets : Sets movStatus .rax (fun t => Bits.zext 64 (Bits.zext 32 (t.get .rbp))) := by
  rintro _ _ _ _ k r _ rfl
  exact ⟨rfl, _, rfl, k _⟩

theorem skipSets : Sets skipScratch .rsp (fun t => t.get .rsp + 8#64) := by
  rintro _ _ _ _ k r _ rfl
  exact ⟨rfl, _, rfl, k _⟩

-- Four separately mapped stack slots are read in release order. The upstream
-- pop rule retains all other registers and the memory after each read.
theorem popSlot {s : WpEnv} {a : IntRegs} {x : InstrState} {g : Gpr} {p v : U64}
    (plain : Plain x.saved.user) (restarts : s.Restarts x)
    (aligned : p.toNat % 8 = 0) (low : p.toNat < 2 ^ 47)
    (rsp : a.gpr.get .rsp = p)
    (held : PointsTo s.space s.footprint x.mem .read p.toNat v.toBytes) :
    s.Computes (Demo.pop g) a x fun b m =>
      b = ((a.set .rsp (p + 8#64)).set g v) ∧ m = x.mem := by
  exact .pop plain restarts aligned low rsp held ⟨rfl, rfl⟩

-- The caller supplies four independently readable saved slots and the
-- nonwrapping stack-address progression. These assumptions are essential:
-- a byte list alone cannot establish that the stack is mapped or authentic.
theorem fourPops {s : WpEnv} {a : IntRegs} {x : InstrState}
    {p0 p1 p2 p3 : U64} {savedRbx savedR14 savedR15 savedRbp : U64}
    (plain : Plain x.saved.user) (restarts : s.Restarts x)
    (align0 : p0.toNat % 8 = 0) (align1 : p1.toNat % 8 = 0)
    (align2 : p2.toNat % 8 = 0) (align3 : p3.toNat % 8 = 0)
    (low0 : p0.toNat < 2 ^ 47) (low1 : p1.toNat < 2 ^ 47)
    (low2 : p2.toNat < 2 ^ 47) (low3 : p3.toNat < 2 ^ 47)
    (step01 : p0 + 8#64 = p1) (step12 : p1 + 8#64 = p2)
    (step23 : p2 + 8#64 = p3) (rsp : a.gpr.get .rsp = p0)
    (slot0 : PointsTo s.space s.footprint x.mem .read p0.toNat savedRbx.toBytes)
    (slot1 : PointsTo s.space s.footprint x.mem .read p1.toNat savedR14.toBytes)
    (slot2 : PointsTo s.space s.footprint x.mem .read p2.toNat savedR15.toBytes)
    (slot3 : PointsTo s.space s.footprint x.mem .read p3.toNat savedRbp.toBytes) :
    s.Computes (Demo.pop .rbx) a x fun b mb =>
      s.Computes (Demo.pop .r14) b { x with mem := mb } fun c mc =>
        s.Computes (Demo.pop .r15) c { x with mem := mc } fun d md =>
          s.Computes (Demo.pop .rbp) d { x with mem := md } fun e mem =>
            e.gpr.get .rbx = savedRbx ∧ e.gpr.get .r14 = savedR14 ∧
            e.gpr.get .r15 = savedR15 ∧ e.gpr.get .rbp = savedRbp ∧
            e.gpr.get .rsp = p3 + 8#64 ∧ mem = x.mem := by
  refine .pop plain restarts align0 low0 rsp slot0 ?_
  have rsp1 : (((a.set .rsp (p0 + 8#64)).set .rbx savedRbx).gpr.get .rsp) = p1 := by
    simpa [IntRegs.set, Table.get_set'] using step01
  refine .pop plain restarts align1 low1 rsp1 slot1 ?_
  have rsp2 : (((((a.set .rsp (p0 + 8#64)).set .rbx savedRbx).set .rsp (p1 + 8#64)).set .r14 savedR14).gpr.get .rsp) = p2 := by
    simpa [IntRegs.set, Table.get_set'] using step12
  refine .pop plain restarts align2 low2 rsp2 slot2 ?_
  have rsp3 : (((((((a.set .rsp (p0 + 8#64)).set .rbx savedRbx).set .rsp (p1 + 8#64)).set .r14 savedR14).set .rsp (p2 + 8#64)).set .r15 savedR15).gpr.get .rsp) = p3 := by
    simpa [IntRegs.set, Table.get_set'] using step23
  refine .pop plain restarts align3 low3 rsp3 slot3 ?_
  simp [IntRegs.set, Table.get_set']

#print axioms noShadowStack
#print axioms fourPops

#print axioms clearStatus
#print axioms popRbxBytes
#print axioms popR14Bytes
#print axioms popR15Bytes
#print axioms popRbpBytes
#print axioms returnBytes
#print axioms jumpBytes
#print axioms statusBytes
#print axioms skipBytes
#print axioms statusSets
#print axioms skipSets
#print axioms popSlot
end HelperEpilogue
