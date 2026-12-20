"""Bind fresh linked recursive-transfer words to kernel-checked Lean proofs."""

from pathlib import Path
import subprocess

import review
from macho import require

HERE = Path(__file__).resolve().parent
HELPER = "_spx_decl_6c69622e646f776e"
START = 0xB4
COUNT = 10
RETURN_OFFSETS = (
    0xC0,
    0xDC,
    0xE0,
    0xE4,
    0x184,
    0x188,
    0x18C,
    0x194,
    0x198,
    0x19C,
    0x1A0,
    0x1A4,
    0x1A8,
    0x1AC,
    0x1B0,
    0x1B4,
    0x80,
)


def document(image):
    helper = image.symbols[HELPER]
    require(
        image.text_start <= helper
        and helper + max(START + COUNT * 4, max(RETURN_OFFSETS) + 4) <= image.text_end,
        "transfer outside text",
    )
    words = [image.word(helper + START + 4 * i) for i in range(COUNT)]
    returns = [(offset, image.word(helper + offset)) for offset in RETURN_OFFSETS]
    prefix = (
        (HERE / "Countdown.lean").read_text()
        + "\n"
        + (HERE / "Transfer.lean").read_text().removeprefix("import Std\n")
        + "\n"
        + (HERE / "Return.lean").read_text().removeprefix("import Std\n")
    )
    literal = ", ".join(str(w) for w in words)
    generated = (
        """
namespace LinkedTransfer
open Transfer

def actual : List Nat := [WORDS]
def returnWords : List (Nat × Nat) := [RETURNS]
theorem return_words : returnWords = ReturnPath.words := by decide
def helperAddress : Nat := ADDRESS
theorem helper_valid : helperAddress % 4 = 0 ∧ helperAddress + 0x1b8 < 2^64 := by decide
theorem actual_words : actual = Transfer.words := by decide

theorem linked (s : State) (helper : Nat)
    (pc : s.pc = helper + 0xb4)
    (argPos : 0 < s.x1) (argBound : s.x1 < 2^63)
    (depthBound : s.w8 < 256) (stackBound : s.sp + 24 < 2^64) :
    ∃ t, execute actual s = some t ∧ t.pc = helper ∧ t.lr = helper + 0xdc ∧
      t.x1 = s.x1 - 1 ∧ t.x22 = s.x1 ∧ t.x0 = s.x20 ∧
      t.x2 = s.sp + 24 ∧ t.slot = 0 ∧ t.depth = s.w8 + 1 ∧
      t.sp = s.sp ∧ t.x20 = s.x20 := by
  rw [actual_words]
  exact Transfer.transfer s helper pc argPos argBound depthBound stackBound

theorem frame_step (x d : Nat) (positive : 0 < x) (depthPos : 1 ≤ d)
    (admitted : d < 256) (outcome : Countdown.Outcome)
    (child : Countdown.Frame (x - 1) (d + 1) outcome (d + 1)
      (Countdown.publication outcome)) :
    Countdown.Frame x d outcome d (Countdown.publication outcome) := by
  have h := Countdown.Frame.step (x - 1) d depthPos admitted outcome child
  have eq : x - 1 + 1 = x := by omega
  rw [eq] at h
  exact h

theorem specialized (s : State)
    (pc : s.pc = helperAddress + 0xb4)
    (argPos : 0 < s.x1) (argBound : s.x1 < 2^63)
    (depthBound : s.w8 < 256) (stackBound : s.sp + 24 < 2^64) :
    ∃ t, execute actual s = some t ∧ t.pc = helperAddress ∧
      t.x1 = s.x1 - 1 ∧ t.depth = s.w8 + 1 := by
  obtain ⟨t, run, next, _, arg, _, _, _, _, depth, _, _⟩ :=
    linked s helperAddress pc argPos argBound depthBound stackBound
  exact ⟨t, run, next, arg, depth⟩

theorem composed (s : State) (outcome : Countdown.Outcome)
    (pc : s.pc = helperAddress + 0xb4)
    (argPos : 0 < s.x1) (argBound : s.x1 < 2^63)
    (depthPos : 1 ≤ s.w8) (depthBound : s.w8 < 256)
    (stackBound : s.sp + 24 < 2^64)
    (child : ∀ t, execute actual s = some t →
      Countdown.Frame t.x1 t.depth outcome t.depth (Countdown.publication outcome)) :
    ∃ t, execute actual s = some t ∧ t.pc = helperAddress ∧
      Countdown.Frame s.x1 s.w8 outcome s.w8 (Countdown.publication outcome) := by
  obtain ⟨t, run, next, arg, depth⟩ :=
    specialized s pc argPos argBound depthBound stackBound
  have ih := child t run
  rw [arg, depth] at ih
  exact ⟨t, run, next, frame_step s.x1 s.w8 argPos depthPos depthBound outcome ih⟩

theorem return_zero (s : ReturnPath.State) (d : Nat)
    (pc : s.pc = 0xc0) (x : s.x1 = 0) (w : s.w8 = d+1) (bound : d < 256) :
    ∃ t, ReturnPath.run returnWords 8 s = some t ∧ t.pc = 0x84 ∧
      t.status = 0 ∧ t.depth = d ∧ t.output = some 0 := by
  rw [return_words]
  exact ReturnPath.zero s d pc x w bound

theorem return_success (s : ReturnPath.State) (d : Nat)
    (pc : s.pc = 0xdc) (status : s.status = 0) (slot : s.slot = 0)
    (depth : s.depth = d+1) (bound : d < 256) :
    ∃ t, ReturnPath.run returnWords 11 s = some t ∧ t.pc = 0x84 ∧
      t.status = 0 ∧ t.depth = d ∧ t.output = some 0 := by
  rw [return_words]
  exact ReturnPath.childSuccess s d pc status slot depth bound

theorem return_failure (s : ReturnPath.State) (d token : Nat)
    (pc : s.pc = 0xdc) (status : s.status = token) (nonzero : token ≠ 0)
    (statusBound : token < 2^32) (depth : s.depth = d+1) (bound : d < 256) :
    ∃ t, ReturnPath.run returnWords 7 s = some t ∧ t.pc = 0x84 ∧
      t.status = token ∧ t.depth = d ∧ t.output = s.output := by
  rw [return_words]
  exact ReturnPath.childFailure s d token pc status nonzero statusBound depth bound

theorem total_outcome (s : State)
    (pc : s.pc = helperAddress + 0xb4)
    (argPos : 0 < s.x1) (argBound : s.x1 < 2^63)
    (depthPos : 1 ≤ s.w8) (depthBound : s.w8 < 256)
    (stackBound : s.sp + 24 < 2^64) :
    ∃ t outcome, execute actual s = some t ∧ t.pc = helperAddress ∧
      Countdown.Frame s.x1 s.w8 outcome s.w8 (Countdown.publication outcome) := by
  obtain ⟨t, run, next, _, _⟩ := specialized s pc argPos argBound depthBound stackBound
  obtain ⟨outcome, frame⟩ := Countdown.frame_total s.x1 s.w8 depthPos (by omega)
  exact ⟨t, outcome, run, next, frame⟩

-- The caller of this theorem supplies the recursive callee's frame and its
-- actual ABI response. No callee execution is silently assumed.
theorem recursive_return (s : State) (outcome : Countdown.Outcome)
    (pc : s.pc = helperAddress + 0xb4)
    (argPos : 0 < s.x1) (argBound : s.x1 < 2^63)
    (depthPos : 1 ≤ s.w8) (depthBound : s.w8 < 256)
    (stackBound : s.sp + 24 < 2^64)
    (child : ∀ t, execute actual s = some t →
      ∃ r : ReturnPath.State, r.pc = 0xdc ∧ r.depth = t.depth ∧ r.status < 2^32 ∧
        Countdown.Frame t.x1 t.depth outcome t.depth (Countdown.publication outcome) ∧
        ((outcome = .success ∧ r.status = 0 ∧ r.slot = 0) ∨
         (outcome = .depthFailure ∧ r.status ≠ 0))) :
    ∃ t r final, execute actual s = some t ∧ t.pc = helperAddress ∧
      r.pc = 0xdc ∧ r.depth = t.depth ∧ r.status < 2^32 ∧
      Countdown.Frame s.x1 s.w8 outcome s.w8 (Countdown.publication outcome) ∧
      ((outcome = .success ∧ ReturnPath.run returnWords 11 r = some final ∧
          final.pc = 0x84 ∧ final.depth = s.w8 ∧ final.status = 0 ∧ final.output = some 0) ∨
       (outcome = .depthFailure ∧ r.status ≠ 0 ∧ ReturnPath.run returnWords 7 r = some final ∧
          final.pc = 0x84 ∧ final.depth = s.w8 ∧ final.status = r.status ∧ final.output = r.output)) := by
  obtain ⟨t, run, next, arg, depth⟩ := specialized s pc argPos argBound depthBound stackBound
  obtain ⟨r, rpc, rdepth, statusBound, ih, cases⟩ := child t run
  rw [arg, depth] at ih
  have parent := frame_step s.x1 s.w8 argPos depthPos depthBound outcome ih
  have rd : r.depth = s.w8 + 1 := rdepth.trans depth
  rcases cases with ⟨eq, status, slot⟩ | ⟨eq, nonzero⟩
  · obtain ⟨final, ran, endpc, endstatus, enddepth, out⟩ := return_success r s.w8 rpc status slot rd depthBound
    exact ⟨t, r, final, run, next, rpc, rdepth, statusBound, parent, Or.inl ⟨eq, ran, endpc, enddepth, endstatus, out⟩⟩
  · obtain ⟨final, ran, endpc, endstatus, enddepth, out⟩ := return_failure r s.w8 r.status rpc rfl nonzero statusBound rd depthBound
    exact ⟨t, r, final, run, next, rpc, rdepth, statusBound, parent, Or.inr ⟨eq, nonzero, ran, endpc, enddepth, endstatus, out⟩⟩

#print axioms total_outcome
#print axioms recursive_return
#print axioms return_words
#print axioms return_zero
#print axioms return_success
#print axioms return_failure
#print axioms actual_words
#print axioms helper_valid
#print axioms linked
#print axioms frame_step
#print axioms specialized
#print axioms composed
end LinkedTransfer
""".replace("WORDS", literal)
        .replace("RETURNS", ", ".join(f"({a}, {b})" for a, b in returns))
        .replace("ADDRESS", str(helper))
    )
    return (prefix + generated).encode(), words, returns


def check(image, lean, work):
    doc, words, returns = document(image)
    path = work / "linked-transfer.lean"
    path.write_bytes(doc)
    result = subprocess.run(
        [str(lean), "-j1", "-M1800", "-T500000", str(path)],
        cwd=work,
        env={"LC_ALL": "C", "TMPDIR": str(work), "PATH": "/usr/bin:/bin"},
        stdin=subprocess.DEVNULL,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        timeout=60,
    )
    output = result.stdout.decode("utf-8")
    required = (
        "'Transfer.transfer' depends on axioms: [propext, Quot.sound]",
        "'LinkedTransfer.actual_words' does not depend on any axioms",
        "'LinkedTransfer.return_words' does not depend on any axioms",
        "'LinkedTransfer.total_outcome' depends on axioms: [propext, Quot.sound]",
        "'LinkedTransfer.recursive_return' depends on axioms: [propext, Classical.choice, Quot.sound]",
        "'LinkedTransfer.return_zero' depends on axioms: [propext, Classical.choice, Quot.sound]",
        "'LinkedTransfer.return_success' depends on axioms: [propext, Classical.choice, Quot.sound]",
        "'LinkedTransfer.return_failure' depends on axioms: [propext, Classical.choice, Quot.sound]",
        "'LinkedTransfer.linked' depends on axioms: [propext, Quot.sound]",
        "'LinkedTransfer.helper_valid' does not depend on any axioms",
        "'LinkedTransfer.specialized' depends on axioms: [propext, Quot.sound]",
        "'LinkedTransfer.composed' depends on axioms: [propext, Quot.sound]",
        "'LinkedTransfer.frame_step' depends on axioms: [propext, Quot.sound]",
    )
    require(
        result.returncode == 0
        and path.read_bytes() == doc
        and not result.stderr
        and "sorryAx" not in output
        and "warning:" not in output
        and all(line in output.splitlines() for line in required),
        "linked Lean proof refused",
    )
    return {
        "helper": image.symbols[HELPER],
        "block_offset": START,
        "words": words,
        "return_words": returns,
        "theorem_source": review.digest(doc),
        "lean_output": review.digest(result.stdout),
    }
