-- Copyright 2026 Anthropic PBC
-- SPDX-License-Identifier: Apache-2.0
-- The proof structure below adapts X86Demo.Proofs.Correct from Anthropic's
-- Rattle repository at 3237c1496bb7566637d2bacf51c67d8c984d4e56.
import X86Demo.Proofs.Correct

namespace Folded
open X86 X86.Demo X86.User X86.User.Linux WpEnv

def printTop : Code :=
  [movImm .rax 1, mov .rdi .rax, mov .rsi .rsp, mov .rdx .rax, syscall]

def printStack : Code :=
  repeatUntilZero .rax (printTop ++ [alu .sub .rax .rdx] ++ ifNegative .rax (exit 1) ++
    [pop .rcx, movImm .rax (.ofNat 64 stackTop), alu .sub .rax .rsp])

def pushes (chars : List Char) : Code := chars.flatMap pushChar

def program (text : String) : Code :=
  [movImm .rsp (.ofNat 64 stackTop)] ++ pushes text.toList.reverse ++ printStack ++ exit 0

def image (text : String) : List Byte := elf (assemble (program text))

variable {X : Setting} {rest : Code} {g : Table Gpr U64} {stack : List U64}
  {out : Traces}

-- Characters are emitted in reverse order so the first byte is on top.
theorem Ends.pushChars (chars : List Char) (rsp : g.get .rsp = pointer stack)
    (room : stack.length + chars.length ≤ X.file.length)
    (k : ∀ g, g.get .rsp = pointer (chars.reverse.map word ++ stack) →
      Ends X rest g (chars.reverse.map word ++ stack) out) :
    Ends X (pushes chars ++ rest) g stack out := by
  induction chars generalizing g stack with
  | nil => simpa [pushes] using k g rsp
  | cons c cs ih =>
    simp only [pushes, List.flatMap_cons, List.append_assoc]
    refine Ends.pushChar rsp (by simp at room; omega) ?_
    refine ih rfl (by simp at room ⊢; omega) ?_
    intro g next
    simpa [List.reverse_cons, List.map_append, List.append_assoc] using k g
      (by simpa [List.reverse_cons, List.map_append, List.append_assoc] using next)

-- The loop follows upstream Ends.printStack. The second and fourth register
-- moves derive fd=1 and count=1 from the already loaded syscall number.
theorem Ends.foldedPrintStack {text : List Char} {bytes} (some : text ≠ [])
    (rsp : g.get .rsp = pointer (text.map word))
    (due : (bytes ++ text.map fun c => (word c).zext 8) = X.text)
    (k : ∀ g, Ends X rest g [] (Wrote X.text)) :
    Ends X (printStack ++ rest) g (text.map word) (Wrote bytes) := by
  induction text generalizing g bytes with
  | nil => contradiction
  | cons c text ih =>
    refine fun here _ _ m => X86.Demo.Ends.repeatUntilZero (by decide +kernel) (fun tail again => ?_) here _ _ m
    have room := And.intro m.room X.small
    have empty : pointer [] - pointer (text.map word) = 0#64 ↔ text = [] := by
      rw [BitVec.sub_eq_iff_eq_add, BitVec.zero_add, ← BitVec.toNat_inj, ← List.length_eq_zero_iff]
      simp only [toNat_pointer, stackTop, ELF_ET_DYN_BASE,
        List.length_map, List.length_nil] at room ⊢
      omega
    simp only [List.append_assoc]
    refine .movImm <| .mov <| .mov <| .mov <| .write rfl rfl rsp rfl
      fun g kept fine => .alu <| .ifNegative (fun failed => nomatch fine.symm.trans failed) fun _ =>
        .pop (kept.trans rsp) <| .movImm <| .alu <| again _ _ _ (fun more => ?_) fun done => ?_
    · exact ih (mt empty.2 more) rfl ((List.append_assoc ..).trans due)
    · cases empty.1 done
      exact (due ▸ k _ :)

theorem Ends.foldedProgram {text : String} (nonempty : text.toList ≠ [])
    (target : X.text = ascii text) (room : text.toList.length ≤ X.file.length) :
    Ends X (program text) g [] (Wrote []) := by
  simp only [program, List.append_assoc]
  refine .movImm <| Ends.pushChars _ rfl (by simpa using room) (fun g rsp => ?_)
  simp only [List.reverse_reverse, List.append_nil] at rsp ⊢
  exact Ends.foldedPrintStack nonempty rsp (by simp [target, ascii, word, Bits.zext]) fun g =>
    .exit (rest := []) fun _ wrote => ⟨wrote.1, wrote.2, rfl⟩

-- Loader and process proof adapted from X86.Demo.compilerCorrect.
theorem certified (text : String) (bytes : List X86.Byte)
    (nonempty : text.toList ≠ []) (eq : image text = bytes)
    (ok : (program text).all encodes = true) (size : fits bytes.length)
    (room : text.toList.length ≤ bytes.length) : PrintsWhenRun (.ofList bytes) text := by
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
  simp only [fits, base, stackSize, stackTop, ELF_ET_DYN_BASE, pageBytes, File.ofList] at size
  refine Halts.total (X := ⟨h.config, .alone, _, file, by omega, _⟩) ?_
    pages.space.footprint_valid (ProcessImage.alone _ ()) ProcessImage.ready l.regs.plain
    (ProcessImage.plain ⟨writes, exits⟩ output)
  have entry : 0 + (base + headerSize) = base + file.length - (assemble (program text)).length := by omega
  rw [intRegs, l.regs.rip.trans (congrArg _ entry)]
  refine Ends.foldedProgram nonempty rfl room ⟨⟨_, is⟩, ok⟩ _ _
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

#print axioms Ends.pushChars
#print axioms Ends.foldedPrintStack
#print axioms certified
end Folded
