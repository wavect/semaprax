-- Copyright 2026 Anthropic PBC
-- SPDX-License-Identifier: Apache-2.0
-- Adapts the write rule and loader from X86Demo.Proofs.{Logic,Correct}
-- at 3237c1496bb7566637d2bacf51c67d8c984d4e56 to packed output and retries.
import SourceCompiler

namespace Packed
open X86 X86.Demo X86.User X86.User.Linux WpEnv
variable {X : Setting} {rest : Code} {g : Table Gpr U64} {stack : List U64}
  {out : Traces} {v : View interface State}

-- The stack remains fixed. A partial write moves only the byte cursor.
theorem buffer {sent todo pad : List X86.Byte}
    (m : Holds X stack out v)
    (layout : stack.flatMap Bits.toBytes = sent ++ (todo ++ pad)) :
    PointsTo v.kernel.space X.footprint v.mem .read
      ((pointer stack).toNat + sent.length) todo := by
  obtain ⟨free, size, held⟩ := m.slots
  have := X.small
  have all := (held .read (.head _)).drop free.length
  rw [List.drop_left, layout] at all
  rw [toNat_pointer, show stackTop - 8 * stack.length =
    stackTop - 8 * X.file.length + free.length by unfold stackTop ELF_ET_DYN_BASE; omega]
  have tail := all.drop sent.length
  rw [List.drop_left] at tail
  exact tail.left

theorem writeBlock {sent todo pad : List X86.Byte}
    (rax : g.get .rax = 1#64) (rdi : g.get .rdi = 1#64)
    (cursor : (g.get .rsi).toNat = (pointer stack).toNat + sent.length)
    (count : (g.get .rdx).toNat = todo.length)
    (layout : stack.flatMap Bits.toBytes = sent ++ (todo ++ pad))
    (pos : 0 < todo.length) (small : sent.length + todo.length ≤ 24)
    (k : ∀ (g' : Table Gpr U64) (n : Nat), 0 < n → n ≤ todo.length →
      (g'.get .rax).toNat = n → g'.get .rdi = 1#64 →
      g'.get .rsi = g.get .rsi → g'.get .rdx = g.get .rdx →
      Ends X rest g' stack (Wrote (sent ++ todo.take n))) :
    Ends X (syscall :: rest) g stack (Wrote sent) := by
  refine fun here _ v m => Step.halts fun _ _ _ next => ?_
  have ⟨writes, output⟩ := m.trace
  have enabled : transfers writeCalls 1#64
      (.syscall .write [.value 1#64, .input todo, .value (g.get .rdx)] false) = true := by
    change (true && todo.length != 0) = true
    simp [Nat.ne_of_gt pos]
  refine .write (fd := 1#64) (bytes := todo) (m.fetches here).choose_spec
    ⟨rax, congrArg Param.int.truncate rdi, rfl, rfl, ?_⟩ rfl
    (cursor.symm ▸ buffer m layout) count
    ⟨trivial, fun _ _ => ⟨enabled, .inr enabled⟩,
      fun _ _ _ => ⟨⟨1#64, [], none⟩, ⟨rfl, .inr pos⟩, (), fun _ => ⟨rfl, rfl⟩⟩, ?_⟩
  · rw [cursor, toNat_pointer]
    unfold stackTop ELF_ET_DYN_BASE taskSize pageBytes
    omega
  intro reply sentOk ⟨_, _, _, allowed⟩
  have ⟨moved, quiet⟩ := allowed enabled
  have ok : reply.result ≠ 0#64 ∧ isErrno reply.result = false := by
    simpa [movedNothing] using moved
  have most := sentOk.most.resolve_left (by simp [ok.2])
  have progress : 0 < reply.result.toNat := by
    have ne := ok.1
    rw [← BitVec.toNat_inj] at ne
    omega
  let after := v.answered 0 _ reply
  have wrote : Wrote (sent ++ todo.take reply.result.toNat) after.trace := by
    refine ⟨(all_note ..).trans (Bool.and_eq_true_iff.2
      ⟨(all_note ..).trans (Bool.and_eq_true_iff.2 ⟨writes, enabled⟩), enabled⟩), ?_⟩
    unfold after
    rw [output_answered, output, taken_write, ok.2]
    rfl
  refine ⟨trivial, fun _ raised => (nomatch quiet.symm.trans raised),
    fun _ ⟨g', _, _⟩ back => next _ _ ?_⟩
  cases back.rip
  exact k g' _ progress most (congrArg BitVec.toNat back.rax)
    (back.kept rdi rfl) (back.kept rfl rfl) (back.kept rfl rfl)
    here.tail _ _ { m with trace := wrote }

#print axioms buffer
#print axioms writeBlock
end Packed
