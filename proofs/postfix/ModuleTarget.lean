import Packed
import WasmRefinement

/- A partial compiler for canonical, closed scalar SEMAPRAX modules.
   The witness may come from an untrusted parser. Its exact source bytes
   and all backwards references must be checked before evaluation. -/
namespace ModuleTarget
open X86 X86.Demo X86.User X86.User.Linux ProductionWasm

def emit (line : String) : Option (List X86.Byte) :=
  if 0 < (ascii line).length ∧ (ascii line).length ≤ 24 ∧
     (Packed.program line).all encodes = true ∧ X86.Demo.fits (Packed.image line).length ∧
     (Packed.chunks (ascii line)).length ≤ (Packed.image line).length ∧
     ((Packed.chunks (ascii line)).flatMap Bits.toBytes).take (ascii line).length = ascii line then
    some (Packed.image line)
  else none

theorem emits {line bytes} (h : emit line = some bytes) :
    PrintsWhenRun (.ofList bytes) line := by
  unfold emit at h
  split at h
  next ok =>
    obtain ⟨pos, small, enc, size, room, pack⟩ := ok
    cases h
    exact Packed.certified line _ pos small rfl enc size room pack
  next => contradiction

def compile (source : List Nat) (ops : List Op) : Option (List X86.Byte) :=
  if 0 < ops.length ∧ ops.length ≤ 31 ∧ wellScoped 0 ops = true then
    if h : render ops = source then
      (meaning source ops h).bind fun v => emit s!"{v}\n"
    else none
  else none

theorem correct {source ops bytes} (ok : compile source ops = some bytes) :
    ∃ (exactSource : render ops = source) (v : Int),
      meaning source ops exactSource = some v ∧ machine (encode ops) = some v ∧
      PrintsWhenRun (.ofList bytes) s!"{v}\n" := by
  unfold compile at ok
  split at ok
  next valid =>
    split at ok
    next input =>
      cases h : meaning source ops input with
      | none => rw [h] at ok; contradiction
      | some v =>
        rw [h] at ok
        refine ⟨input, v, h, ?_, emits ok⟩
        exact (translated ops source _ input rfl valid.2.1 valid.1 valid.2.2).trans h
    next => contradiction
  next => contradiction

theorem artifact {source ops bytes result}
    (ok : compile source ops = some bytes) (answer : machine (encode ops) = some result) :
    PrintsWhenRun (.ofList bytes) s!"{result}\n" := by
  obtain ⟨_, v, _, value, prints⟩ := correct ok
  cases Option.some.inj (value.symm.trans answer)
  exact prints

theorem stale {source ops} (h : render ops ≠ source) : compile source ops = none := by
  simp [compile, h]

theorem failed {source ops} (h : render ops = source) (refused : meaning source ops h = none) :
    compile source ops = none := by
  simp [compile, h, refused]

theorem sticky : compile (render overflow) overflow = none := by
  apply failed rfl
  decide +kernel

#print axioms emits
#print axioms correct
#print axioms artifact
#print axioms stale
#print axioms failed
#print axioms sticky
end ModuleTarget
