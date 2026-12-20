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

def block : Code :=
  [movImm .rax 1, mov .rdi .rax, syscall, alu .sub .rax .rdi] ++
    ifNegative .rax (exit 1) ++ [alu .add .rax .rdi, alu .add .rsi .rax, alu .sub .rdx .rax]

-- Subtracting one also catches zero progress on a physical Linux launch.
-- The reliable world guarantees that this branch is never needed.
theorem send (fuel : Nat) {sent todo pad : List X86.Byte}
    (budget : todo.length ≤ fuel) (pos : 0 < todo.length)
    (small : sent.length + todo.length ≤ 24)
    (cursor : (g.get .rsi).toNat = (pointer stack).toNat + sent.length)
    (count : (g.get .rdx).toNat = todo.length)
    (layout : stack.flatMap Bits.toBytes = sent ++ (todo ++ pad))
    (goal : sent ++ todo = X.text)
    (k : ∀ g, Ends X rest g stack (Wrote X.text)) :
    Ends X (repeatUntilZero .rdx block ++ rest) g stack (Wrote sent) := by
  induction fuel generalizing g sent todo with
  | zero => omega
  | succ fuel ih =>
    refine Ends.repeatUntilZero (by decide +kernel) (fun tail again => ?_)
    simp only [block, List.append_assoc, List.cons_append, List.nil_append]
    refine .movImm <| .mov <| writeBlock rfl rfl cursor count layout pos small ?_
    intro g' n progress most result fd savedPtr savedLen
    have low : (g'.get .rax - g'.get .rdi).msb = false := by
      rw [fd, BitVec.msb_eq_decide, BitVec.toNat_sub_of_le (by
        rw [BitVec.le_def, result]; exact progress), result]
      simp
      omega
    have restored : g'.get .rax - g'.get .rdi + g'.get .rdi = g'.get .rax :=
      BitVec.sub_add_cancel ..
    have moved : (g'.get .rsi + g'.get .rax).toNat =
        (pointer stack).toNat + (sent ++ todo.take n).length := by
      rw [BitVec.toNat_add, savedPtr, cursor, result, List.length_append, List.length_take,
        Nat.min_eq_left most, toNat_pointer]
      unfold stackTop ELF_ET_DYN_BASE
      omega
    have rem : (g'.get .rdx - g'.get .rax).toNat = (todo.drop n).length := by
      rw [savedLen, BitVec.toNat_sub_of_le (by rw [BitVec.le_def, result, count]; exact most),
        result, count, List.length_drop]
    have split : sent ++ todo.take n ++ todo.drop n = X.text := by
      rw [List.append_assoc, List.take_append_drop, goal]
    refine .alu <| .ifNegative (fun no => nomatch low.symm.trans no) fun _ =>
      .alu <| .alu <| .alu <| again _ _ _ (fun more => ?_) (fun done => ?_)
    · change g'.get .rdx - (g'.get .rax - g'.get .rdi + g'.get .rdi) ≠ 0#64 at more
      rw [restored, ← BitVec.toNat_inj, rem] at more
      refine ih (todo := todo.drop n) (by rw [List.length_drop]; omega)
        (by omega) (by simp only [List.length_append, List.length_take, List.length_drop]; omega)
        ?_ ?_ ?_ split
      · change (g'.get .rsi + (g'.get .rax - g'.get .rdi + g'.get .rdi)).toNat = _
        rw [restored, moved]
      · change (g'.get .rdx - (g'.get .rax - g'.get .rdi + g'.get .rdi)).toNat = _
        rw [restored, rem]
      · rw [layout, ← List.append_assoc, ← List.append_assoc, split, goal]
    · change g'.get .rdx - (g'.get .rax - g'.get .rdi + g'.get .rdi) = 0#64 at done
      rw [restored, ← BitVec.toNat_inj, rem] at done
      have empty := List.length_eq_zero_iff.mp done
      rw [empty, List.append_nil] at split
      rw [split]
      exact k _

#print axioms send

end Packed
