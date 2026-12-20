-- Copyright 2026 Anthropic PBC
-- SPDX-License-Identifier: Apache-2.0
-- Adapts the instruction rules at 3237c1496bb7566637d2bacf51c67d8c984d4e56
-- to preserve the defined overflow bit across the imul flag choices.
import NativeISA

namespace HelperBranch
open X86 X86.User X86.User.Linux WpEnv X86.Insn

abbrev Binary := U64 → U64 → U64
abbrev Overflow := U64 → U64 → Bool

-- Strengthen Sets to retain the observable flag used by the next JNO.
def SetsOF (i : Instr) (dst : Gpr) (value : Binary) (over : Overflow) : Prop :=
  ∀ (s : WpEnv) a x Q,
    (∀ f : Flags, f.of = over (a.gpr.get .rsi) (a.gpr.get .rdx) →
      Q { a.set dst (value (a.gpr.get .rsi) (a.gpr.get .rdx)) with flags := f } x.mem) →
      s.Computes i a x Q

def addOF (a b : U64) := Bits.msb ((a ^^^ (a+b)) &&& (b ^^^ (a+b)))
def negOF (a _ : U64) := Bits.msb ((0#64 ^^^ a) &&& (0#64 ^^^ (-a)))
def mulOF (a _ : U64) := Sign.signed.overflows 64 (Sign.signed.product a 9#64)

theorem add : SetsOF (Demo.alu .add .rsi .rdx) .rsi (· + ·) addOF := by
  rintro _ _ _ _ k r _ rfl
  exact ⟨rfl, _, rfl, k _ rfl⟩

theorem neg : SetsOF (Demo.UnOp.neg.instr .rsi) .rsi (fun a _ => -a) negOF := by
  rintro _ _ _ _ k r _ rfl
  exact ⟨rfl, _, rfl, k _ rfl⟩

-- Only PF, AF, ZF and SF are unspecified. In either processor mode
-- their choices leave the defined overflow bit intact.
theorem productFlagsKeepOF {s : WpEnv} {r : Regs} {x : InstrState} {u n operands Q}
    (k : ∀ f : Flags, f.of = r.flags.of → Q () { r with flags := f } x) :
    s.Runs (Sem.undefine u (n := n) operands [.pf, .af, .zf, .sf]) r x Q := by
  refine .bind ⟨trivial, fun free _ => ?_⟩
  cases free
  · refine .bind (.done rfl (.bind (.done rfl ?_)))
    exact k _ rfl
  · exact ⟨trivial, fun _ _ => ⟨trivial, fun _ _ => ⟨trivial, fun _ _ =>
      ⟨trivial, fun _ _ => k _ rfl⟩⟩⟩⟩

theorem mul : SetsOF NativeISA.timesNine .rax (fun a _ => a * 9#64) mulOF := by
  rintro _ _ _ _ k r _ rfl
  refine .bind (.done rfl ?_)
  refine .bind (.done rfl (.bind (.bind (.bind (.done rfl (productFlagsKeepOF fun f keep => ?_))))))
  simp only [← low_product] at k
  exact ⟨rfl, _, rfl, k _ keep⟩

-- The two computations use the post-fetch RIP of each instruction.
-- Offsets are relative to the helper's load address. Fallthrough enters
-- the error path. The successful jump must land on the store at byte 340.
def Edge (body : List Nat) (width : Nat) (dst : Gpr)
    (left right result : U64) (taken : Bool) : Prop :=
  ∃ i j, (∀ cpu, Decodes cpu (NativeISA.slice body 7 width) i) ∧
    (∀ cpu, Decodes cpu (NativeISA.slice body (7 + width) 6) j) ∧
    ∀ (s : WpEnv) (a : IntRegs) x (base : U64),
      (base + 340#64).toNat < 2 ^ 47 →
      a.gpr.get .rsi = left → a.gpr.get .rdx = right →
      s.Computes i { a with rip := base + BitVec.ofNat 64 (7+width) } x fun b m =>
        s.Computes j { b with rip := base + BitVec.ofNat 64 (13+width) } { x with mem := m }
          fun c mem => c.gpr.get dst = result ∧ mem = x.mem ∧
            c.rip = base + (if taken then 340#64 else BitVec.ofNat 64 (13+width))

theorem edge {body width dst left right result taken value over} (i : Instr) (off : U64)
    (first : encodePortably (Encode.baseline .long64 []) i =
      some (NativeISA.slice body 7 width))
    (second : encodePortably (Encode.baseline .long64 []) (Demo.jumpIf .noOverflow off) =
      some (NativeISA.slice body (7+width) 6))
    (offset : BitVec.ofNat 64 (13+width) + off = 340#64)
    (rule : SetsOF i dst value over)
    (v : value left right = result) (test : (!over left right) = taken) :
    Edge body width dst left right result taken := by
  refine ⟨i, Demo.jumpIf .noOverflow off,
    fun _ _ => encodePortablyDecodes _ _ _ _ (Encode.extends_baseline rfl) first,
    fun _ _ => encodePortablyDecodes _ _ _ _ (Encode.extends_baseline rfl) second, ?_⟩
  intro s a x base low l r
  refine rule s _ _ _ fun f flag => ?_
  change f.of = over (a.gpr.get .rsi) (a.gpr.get .rdx) at flag
  have branch : Cond.noOverflow.holds f = taken := by
    change (!f.of) = taken
    rw [flag, l, r, test]
  have target : base + BitVec.ofNat 64 (13+width) + off = base + 340#64 := by
    rw [BitVec.add_assoc, offset]
  refine Computes.jcc (by exact target.symm ▸ low) (fun yes => ?_) (fun no => ?_)
  · have h := branch.symm.trans yes
    simp [IntRegs.set, Table.get_set', l, r, v, h, target]
  · have h := branch.symm.trans no
    simp [IntRegs.set, Table.get_set', l, r, v, h]

#print axioms add
#print axioms neg
#print axioms mul
#print axioms edge
end HelperBranch
