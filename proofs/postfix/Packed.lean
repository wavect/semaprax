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
    apply Nat.pos_of_ne_zero
    exact fun h => ok.1 (BitVec.eq_of_toNat_eq h)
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
    change g'.get .rsi = g.get .rsi at savedPtr
    change g'.get .rdx = g.get .rdx at savedLen
    have low : (g'.get .rax - g'.get .rdi).msb = false := by
      change BitVec.msb (g'.get .rax - g'.get .rdi) = false
      unfold Bits.toNat at result
      rw [fd, BitVec.msb_eq_decide, BitVec.toNat_sub_of_le (by
        rw [BitVec.le_def, result]; exact progress), result]
      simp
      omega
    have restored : g'.get .rax - g'.get .rdi + g'.get .rdi = g'.get .rax :=
      BitVec.sub_add_cancel ..
    have moved : (g'.get .rsi + g'.get .rax).toNat =
        (pointer stack).toNat + (sent ++ todo.take n).length := by
      rw [savedPtr, List.length_append, List.length_take, Nat.min_eq_left most, toNat_pointer]
      rw [toNat_pointer] at cursor
      unfold Bits.toNat at result cursor ⊢
      rw [BitVec.toNat_add, cursor, result]
      unfold stackTop ELF_ET_DYN_BASE
      omega
    have rem : (g'.get .rdx - g'.get .rax).toNat = (todo.drop n).length := by
      unfold Bits.toNat at result count ⊢
      rw [savedLen, BitVec.toNat_sub_of_le (by rw [BitVec.le_def, result, count]; exact most),
        result, count, List.length_drop]
    have split : sent ++ todo.take n ++ todo.drop n = X.text := by
      rw [List.append_assoc, List.take_append_drop, goal]
    refine .alu <| .ifNegative (fun no => nomatch low.symm.trans no) fun _ =>
      .alu <| .alu <| .alu <| again _ _ _ (fun more => ?_) (fun done => ?_)
    · change g'.get .rdx - (g'.get .rax - g'.get .rdi + g'.get .rdi) ≠ 0#64 at more
      rw [restored] at more
      have positive : 0 < (todo.drop n).length :=
        Nat.pos_of_ne_zero fun eq => more (BitVec.eq_of_toNat_eq (rem.trans eq))
      refine ih (todo := todo.drop n) (by rw [List.length_drop]; omega)
        positive (by simp only [List.length_append, List.length_take, List.length_drop]; omega)
        ?_ ?_ ?_ split
      · change (g'.get .rsi + (g'.get .rax - g'.get .rdi + g'.get .rdi)).toNat = _
        rw [restored, moved]
      · change (g'.get .rdx - (g'.get .rax - g'.get .rdi + g'.get .rdi)).toNat = _
        rw [restored, rem]
      · rw [layout, ← List.append_assoc, ← List.append_assoc, split, goal]
    · change g'.get .rdx - (g'.get .rax - g'.get .rdi + g'.get .rdi) = 0#64 at done
      rw [restored] at done
      rw [done] at rem
      have empty := List.length_eq_zero_iff.mp rem.symm
      rw [empty, List.append_nil] at split
      rw [split]
      exact k _

#print axioms send

def word : List X86.Byte → Nat
  | [] => 0
  | b :: rest => b.toNat + 256 * word rest

def chunks (bs : List X86.Byte) : List U64 :=
  (List.range ((bs.length + 7) / 8)).map fun i =>
    .ofNat 64 (word ((bs.drop (8*i)).take 8))

def pushes (ws : List U64) : Code :=
  ws.flatMap fun w => [movImm .rdx w, push .rdx]

def program (text : String) : Code :=
  [movImm .rsp (.ofNat 64 stackTop)] ++ pushes (chunks (ascii text)).reverse ++
    [mov .rsi .rsp, movImm .rdx (.ofNat 64 (ascii text).length)] ++
    repeatUntilZero .rdx block ++ exit 0

def image (text : String) : List X86.Byte := elf (assemble (program text))

theorem pushAll (ws : List U64) (rsp : g.get .rsp = pointer stack)
    (room : stack.length + ws.length ≤ X.file.length)
    (k : ∀ g, g.get .rsp = pointer (ws.reverse ++ stack) →
      Ends X rest g (ws.reverse ++ stack) out) :
    Ends X (pushes ws ++ rest) g stack out := by
  induction ws generalizing g stack with
  | nil => simpa [pushes] using k g rsp
  | cons w ws ih =>
    simp only [pushes, List.flatMap_cons, List.cons_append, List.nil_append]
    refine .movImm <| Ends.push (w := w) rfl rsp (by simp at room; omega) ?_
    refine ih rfl (by simp at room ⊢; omega) ?_
    intro g next
    simpa [List.reverse_cons, List.append_assoc] using k g
      (by simpa [List.reverse_cons, List.append_assoc] using next)

theorem runProgram {text : String}
    (target : X.text = ascii text) (pos : 0 < (ascii text).length)
    (small : (ascii text).length ≤ 24)
    (room : (chunks (ascii text)).length ≤ X.file.length)
    (packed : ((chunks (ascii text)).flatMap Bits.toBytes).take (ascii text).length = ascii text) :
    Ends X (program text) g [] (Wrote []) := by
  simp only [program, List.append_assoc, List.cons_append, List.nil_append]
  refine .movImm <| pushAll _ rfl (by simpa using room) (fun g rsp => ?_)
  simp only [List.reverse_reverse, List.append_nil] at rsp ⊢
  let bs := (chunks (ascii text)).flatMap Bits.toBytes
  refine .mov <| .movImm <| send 24 (todo := ascii text) (pad := bs.drop (ascii text).length)
    small pos (by simpa using small) ?_ ?_ ?_ ?_ ?_
  · exact congrArg BitVec.toNat rsp
  · exact Nat.mod_eq_of_lt (by omega)
  · have eq := List.take_append_drop (ascii text).length bs
    change bs.take _ = _ at packed
    rw [packed] at eq
    exact eq.symm
  · exact target.symm
  · intro g
    exact .exit (rest := []) fun _ wrote => ⟨wrote.1, wrote.2, rfl⟩

-- Loader and process proof adapted from X86.Demo.compilerCorrect.
theorem certified (text : String) (bytes : List X86.Byte)
    (pos : 0 < (ascii text).length) (small : (ascii text).length ≤ 24) (eq : image text = bytes)
    (ok : (program text).all encodes = true) (size : fits bytes.length)
    (room : (chunks (ascii text)).length ≤ bytes.length)
    (packed : ((chunks (ascii text)).flatMap Bits.toBytes).take (ascii text).length = ascii text) : PrintsWhenRun (.ofList bytes) text := by
  rw [← eq] at size room ⊢
  rintro h launch _ ⟨good, valid, writes, exits, output, rfl⟩
  unfold image elf at size room ⊢
  generalize is : header _ ++ assemble (program text) = file at size room ⊢
  have filesize : file.length = headerSize + (assemble (program text)).length :=
    is ▸ List.length_append
  have parsed := parse_image (congrArg File.ofList is.symm) filesize.symm (filesize ▸ size)
  have loadok : loadable (.ofList file) launch = true := by rw [loadable, parsed, valid]; rfl
  refine ⟨(startExists _ _ _ _ _ 1#64 () good loadok (by decide) rfl).imp fun _ => And.left, ?_⟩
  rintro ⟨s, _, _⟩ ⟨⟨⟨⟨g, _, _⟩, _, pages, _⟩, l, rfl, wellFormed⟩, -, ⟨⟩⟩
  obtain rfl : File.ofList file = g := l.parsed.1.symm
  cases parsed.symm.trans l.parsed.2
  cases l.interpreter.static rfl
  cases l.placed.2 rfl
  have apart := wellFormed.spaceApart rfl
  simp only [fits, base, stackSize, stackTop, ELF_ET_DYN_BASE, pageBytes] at size
  refine Halts.total (X := ⟨h.config, .alone, _, file, by omega, _⟩) ?_
    pages.space.footprint_valid (ProcessImage.alone _ ()) ProcessImage.ready l.regs.plain
    (ProcessImage.plain ⟨writes, exits⟩ output)
  have entry : 0 + (base + headerSize) = base + file.length - (assemble (program text)).length := by omega
  rw [intRegs, l.regs.rip.trans (congrArg _ entry)]
  refine runProgram rfl pos small room packed ⟨⟨_, is⟩, ok⟩ _ _
    ⟨apart, ?_, ⟨.replicate (8 * file.length) 0#8, by simp, fun kind use => ?_⟩, rfl, rfl⟩
  · refine l.holds (la := base) apart rfl (.head _) rfl rfl fun k b found => ?_
    have ⟨within, _⟩ := List.getElem?_eq_some_iff.1 found
    exact ⟨covers_offset within, (code_byte within).trans (by simp [get_ofList, found])⟩
  · refine l.holds apart rfl (.tail _ (.head _)) rfl ?_ fun k b found => ?_
    · rcases use with _ | ⟨_, _ | ⟨_, ⟨⟩⟩⟩ <;> rfl
    have ⟨within, value⟩ := List.getElem?_eq_some_iff.1 found
    simp only [List.flatMap_nil, List.append_nil, List.length_replicate,
      List.getElem_replicate] at within value
    refine ⟨?_, value⟩
    simp only [Elf.Segment.contains, Elf.Segment.pageStart, Elf.Segment.pageEnd, stackSegment,
      stackSize, stackTop, ELF_ET_DYN_BASE, pageBytes,
      Bool.and_eq_true, leb_iff, ltb_iff, File.ofList]
    omega

def select (t : Portable.Tree) : List X86.Byte :=
  let text := SourceCompiler.line t
  if 0 < (ascii text).length ∧ (ascii text).length ≤ 24 ∧
     (program text).all encodes = true ∧ fits (image text).length ∧
     (chunks (ascii text)).length ≤ (image text).length ∧
     ((chunks (ascii text)).flatMap Bits.toBytes).take (ascii text).length = ascii text then
    image text
  else Independent.image t

def compileSource (source : List Nat) := (Portable.parse source).map select

theorem correct (source : List Nat) :
    match Portable.parse source with
    | none => compileSource source = none
    | some t => compileSource source = some (select t) ∧
        PrintsWhenRun (.ofList (select t)) (SourceCompiler.line t) := by
  cases h : Portable.parse source with
  | none => simp [compileSource, h]
  | some t =>
    refine ⟨by rw [compileSource, h]; rfl, ?_⟩
    unfold select
    dsimp only
    split
    next valid =>
      obtain ⟨pos, small, ok, size, room, packed⟩ := valid
      exact certified _ _ pos small rfl ok size room packed
    next => exact Independent.certified t _ (SourceCompiler.parsed_bound _ _ h) rfl

#print axioms pushAll
#print axioms runProgram
#print axioms certified
#print axioms correct


theorem triple (source : List Nat) (direct folded packed : List X86.Byte)
    (hd : SourceCompiler.compileSource false source = some direct)
    (hf : SourceCompiler.compileSource true source = some folded)
    (hp : compileSource source = some packed) :
    ∃ t, Portable.parse source = some t ∧ direct = X86.Demo.executable t.expr ∧
      PrintsWhenRun (.ofList direct) (SourceCompiler.line t) ∧
      PrintsWhenRun (.ofList folded) (SourceCompiler.line t) ∧
      PrintsWhenRun (.ofList packed) (SourceCompiler.line t) := by
  obtain ⟨t, parsed, same, d, f⟩ := SourceCompiler.paired _ _ _ hd hf
  have proof := correct source
  rw [parsed] at proof
  have result : compileSource source = some (select t) ∧
      PrintsWhenRun (.ofList (select t)) (SourceCompiler.line t) := proof
  rw [Option.some.inj (hp.symm.trans result.1)]
  exact ⟨t, parsed, same, d, f, result.2⟩

#print axioms triple

end Packed
