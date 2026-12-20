-- Copyright 2026 Anthropic PBC
-- SPDX-License-Identifier: Apache-2.0
-- Adapts instruction rules from X86Demo.Proofs.Instructions at
-- 3237c1496bb7566637d2bacf51c67d8c984d4e56 to actual Clang instruction forms.
import X86Demo.Proofs.Correct

namespace NativeISA
open X86 X86.User X86.User.Linux WpEnv

-- A portable decoder certificate and an instruction effect for every
-- incoming register file, including every choice of unspecified flags.
def Effect (bytes : List X86.Byte) (dst : Gpr) (value : Table Gpr U64 → U64) : Prop :=
  ∃ insn, (∀ cpu, Decodes cpu bytes insn) ∧ Sets insn dst value

theorem encoded {bytes : List X86.Byte} {dst : Gpr} {value : Table Gpr U64 → U64}
    (insn : Instr)
    (raw : encodePortably (Encode.baseline .long64 []) insn = some bytes)
    (sem : Sets insn dst value) : Effect bytes dst value :=
  ⟨insn, fun _ _ => encodePortablyDecodes _ _ _ _ (Encode.extends_baseline rfl) raw, sem⟩

def clear (r : Gpr) : Instr :=
  .arithmetic (.alu .xor .b32 (.inPlace (.reg (.low r) (.reg (.low r)))) .set)

def constant32 (dst : Gpr) (n : Bits 32) : Instr := .move (.mov .b32 (.reg (.low dst) (.imm n)))

def timesNine : Instr := .arithmetic (.imulImm .b64 .rax (.reg (.low .rsi)) 9 .set)

theorem clear_sets (g : Gpr) : Sets (clear g) g (fun _ => 0#64) := by
  have sem : Sets (clear g) g (fun t =>
      Bits.zext 64 ((Bits.zext 32 (t.get g)) ^^^ (Bits.zext 32 (t.get g)))) := by
    rintro _ _ _ _ k r _ rfl
    refine ⟨trivial, fun free _ => ?_⟩
    cases free
    · exact ⟨rfl, _, rfl, k _⟩
    · exact ⟨trivial, fun _ _ => ⟨rfl, _, rfl, k _⟩⟩
  simpa [Bits.zext] using sem

theorem constant32_sets (dst : Gpr) (n : Bits 32) : Sets (constant32 dst n) dst (fun _ => Bits.zext 64 n) := by
  rintro _ _ _ _ k r _ rfl
  exact ⟨rfl, _, rfl, k _⟩

theorem timesNine_sets : Sets timesNine .rax (fun t => t.get .rsi * 9#64) := by
  rintro _ _ _ _ k r _ rfl
  refine .bind (.done rfl ?_)
  refine .bind (.done rfl (.bind (.bind (.bind (.done rfl (.undefine fun _ => ?_))))))
  simp only [← low_product] at k
  exact ⟨rfl, _, rfl, k _⟩

theorem clearArg : Effect [49,246] .rsi (fun _ => 0#64) :=
  encoded (clear .rsi) (by kernel_rfl) (clear_sets _)

theorem clearVarargs : Effect [49,192] .rax (fun _ => 0#64) :=
  encoded (clear .rax) (by kernel_rfl) (clear_sets _)

theorem add : Effect [72,1,214] .rsi (fun t => t.get .rsi + t.get .rdx) :=
  encoded (Demo.alu .add .rsi .rdx) (by kernel_rfl) (Sets.alu .add)

theorem negate : Effect [72,247,222] .rsi (fun t => -t.get .rsi) :=
  encoded (Demo.UnOp.neg.instr .rsi) (by kernel_rfl) Sets.neg

theorem multiply : Effect [72,107,198,9] .rax (fun t => t.get .rsi * 9#64) :=
  encoded timesNine (by kernel_rfl) timesNine_sets

theorem unsigned {bytes : List X86.Byte} (dst : Gpr) (n : Bits 32)
    (raw : encodePortably (Encode.baseline .long64 []) (constant32 dst n) = some bytes) :
    Effect bytes dst (fun _ => Bits.zext 64 n) :=
  encoded _ raw (constant32_sets dst n)

theorem signed {bytes : List X86.Byte} (n : U64)
    (raw : encodePortably (Encode.baseline .long64 []) (Demo.movImm .rsi n) = some bytes) :
    Effect bytes .rsi (fun _ => n) :=
  encoded _ raw Sets.movImm

example : Effect [190,5,0,0,0] .rsi (fun _ => 5#64) :=
  unsigned .rsi 5 (by kernel_rfl)

example : Effect [72,199,198,235,255,255,255] .rsi (fun _ => -21#64) :=
  signed (-21#64) (by kernel_rfl)

-- Keep the exact main and helper bytes in the proposition. This relation
-- composes the arithmetic effects at the specified register interfaces.
-- The surrounding calls, stores and reloads are separate obligations of
-- ProductionNative.chain, outside the instruction effects proved here.
def slice (code : List Nat) (offset width : Nat) : List X86.Byte :=
  ((code.drop offset).take width).map (BitVec.ofNat 8)

inductive DataPath (text helper : List Nat) : Nat → U64 → Prop
  | argument {n width} :
      helper = [] →
      Effect (slice text 8 width) .rsi (fun _ => n) →
      DataPath text helper 0 n
  | seedAdd :
      slice helper 7 3 = [72,1,214] →
      Effect (slice text 143 5) .rdx (fun _ => 9#64) →
      DataPath text helper 0 9#64
  | seedTimes :
      slice helper 7 4 = [72,107,198,9] →
      Effect (slice text 165 5) .rsi (fun _ => 729#64) →
      DataPath text helper 0 729#64
  | seedNeg :
      slice helper 7 3 = [72,247,222] →
      Effect (slice text 134 5) .rsi (fun _ => 1#64) →
      DataPath text helper 0 1#64
  | plus {acc n k} :
      DataPath text helper k acc →
      k < 5 →
      Effect (slice text ([138,185,223,261,299].getD k 0) 5) .rsi (fun _ => n) →
      Effect (slice helper 7 3) .rsi (fun t => t.get .rsi + t.get .rdx) →
      DataPath text helper (k+1) (n + acc)
  | times {acc k} :
      DataPath text helper k acc →
      Effect (slice helper 7 4) .rax (fun t => t.get .rsi * 9#64) →
      DataPath text helper (k+1) (acc * 9#64)
  | neg {acc k} :
      DataPath text helper k acc →
      Effect (slice helper 7 3) .rsi (fun t => -t.get .rsi) →
      DataPath text helper (k+1) (-acc)

-- These instructions are independent of RIP. Compose their actual Computes
-- continuations, retaining memory and the argument across the flag change.
def ClearsAL (bytes : List X86.Byte) : Prop :=
  ∃ insn, (∀ cpu, Decodes cpu bytes insn) ∧
    ∀ (s : WpEnv) a x, s.Computes insn a x fun b m =>
      b.gpr.get .rsi = a.gpr.get .rsi ∧ b.gpr.get .rax = 0#64 ∧ m = x.mem

theorem preserves {bytes} (clear : Effect bytes .rax (fun _ => 0#64)) :
    ClearsAL bytes := by
  obtain ⟨i, dec, step⟩ := clear
  refine ⟨i, dec, fun s a x => step s a x _ fun f => ?_⟩
  simp [IntRegs.set, Table.get_set']

def Arguments (load zero : List X86.Byte) (v : U64) : Prop :=
  ∃ i j, (∀ cpu, Decodes cpu load i) ∧ (∀ cpu, Decodes cpu zero j) ∧
    ∀ (s : WpEnv) a x, s.Computes i a x fun b m =>
      s.Computes j b { x with mem := m } fun c mem =>
        c.gpr.get .rsi = v ∧ c.gpr.get .rax = 0#64 ∧ mem = x.mem

theorem adjacent {load zero v} (arg : Effect load .rsi (fun _ => v))
    (clear : Effect zero .rax (fun _ => 0#64)) : Arguments load zero v := by
  obtain ⟨i, di, first⟩ := arg
  obtain ⟨j, dj, second⟩ := clear
  refine ⟨i, j, di, dj, fun s a x => first s a x _ fun _ => ?_⟩
  refine second s _ _ _ fun _ => ?_
  simp [IntRegs.set, Table.get_set']

#print axioms preserves
#print axioms adjacent
#print axioms encoded
#print axioms clearArg
#print axioms clearVarargs
#print axioms add
#print axioms negate
#print axioms multiply
#print axioms unsigned
#print axioms signed
end NativeISA
