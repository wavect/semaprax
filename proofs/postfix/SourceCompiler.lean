import Independent
import Folded

namespace SourceCompiler
open Portable

-- Every accepted token adds exactly one node to the forest on the stack.
def mass : List Tree → Nat
  | [] => 0
  | t :: ts => Independent.nodes t + mass ts

theorem step_mass (ts next : List Tree) (b : Nat) (ok : step ts b = some next) :
    mass next = mass ts + 1 := by
  unfold step at ok
  split at ok
  · split at ok
    · cases ok
      simp only [mass, Independent.nodes]
      omega
    · contradiction
  · split at ok <;> try contradiction
    all_goals
      cases ok
      simp only [mass, Independent.nodes]
      omega

theorem scan_mass (bs : List Nat) (ts next : List Tree)
    (ok : bs.foldlM step ts = some next) : mass next = mass ts + bs.length := by
  induction bs generalizing ts with
  | nil =>
    simp [List.foldlM] at ok
    subst next
    simp
  | cons b bs ih =>
    cases h : step ts b with
    | none => simp [List.foldlM, h] at ok
    | some mid =>
      have rest : bs.foldlM step mid = some next := by simpa [List.foldlM, h] using ok
      rw [ih mid rest, step_mass _ _ _ h, List.length_cons]
      omega

theorem parsed_bound (source : List Nat) (t : Tree) (ok : parse source = some t) :
    Independent.nodes t ≤ 31 := by
  let bs := source.filter fun b => !([32, 9, 10, 13].contains b)
  change (do
    guard (source.length ≤ 128 ∧ bs.length ≤ 31)
    let stack ← bs.foldlM step []
    match stack with
    | [tree] => some tree
    | _ => none) = some t at ok
  by_cases size : source.length ≤ 128 ∧ bs.length ≤ 31
  · cases h : bs.foldlM step [] with
    | none => simp [guard, size, h] at ok
    | some stack =>
      have measure := scan_mass _ _ _ h
      cases stack with
      | nil => simp [guard, size, h] at ok
      | cons a rest =>
        cases rest with
        | cons => simp [guard, size, h] at ok
        | nil =>
          simp [guard, size, h] at ok
          subst t
          simp [mass] at measure
          omega
  · simp [guard, size] at ok
    cases ok

open X86 X86.Demo X86.User X86.User.Linux WpEnv

def line (t : Tree) : String := s!"{t.expr.eval}\n"

-- The optimizer checks its own encoding and space requirements. It can
-- always decline a specialization because the direct backend always fits.
def emit (opt : Bool) (t : Tree) : List X86.Byte :=
  if opt = true ∧ (line t).toList ≠ [] ∧
     (Folded.program (line t)).all encodes = true ∧
     fits (Folded.image (line t)).length ∧
     (line t).toList.length ≤ (Folded.image (line t)).length then
    Folded.image (line t)
  else
    Independent.image t

def compileSource (opt : Bool) (source : List Nat) : Option (List X86.Byte) :=
  (parse source).map (emit opt)

theorem rejected (opt : Bool) (source : List Nat) :
    compileSource opt source = none ↔ parse source = none := by
  cases h : parse source <;> simp [compileSource, h]

theorem accepted (opt : Bool) (source : List Nat) (t : Tree)
    (ok : parse source = some t) :
    compileSource opt source = some (emit opt t) ∧
    PrintsWhenRun (.ofList (emit opt t)) (line t) := by
  constructor
  · rw [compileSource, ok]; rfl
  · unfold emit
    split
    next guards =>
      obtain ⟨_, nonempty, encoded, size, room⟩ := guards
      exact Folded.certified _ _ nonempty rfl encoded size room
    next => exact Independent.certified t _ (parsed_bound _ _ ok) rfl

-- No tree, fit, stack, encoding or output hypothesis is supplied by the caller.
theorem correct (opt : Bool) (source : List Nat) :
    match parse source with
    | none => compileSource opt source = none
    | some t => ∃ bytes, compileSource opt source = some bytes ∧
        PrintsWhenRun (.ofList bytes) (line t) := by
  cases h : parse source with
  | none => exact (rejected _ _).mpr h
  | some t => exact ⟨_, accepted opt source t h⟩

theorem artifact (opt : Bool) (source : List Nat) (bytes : List X86.Byte)
    (ok : compileSource opt source = some bytes) :
    ∃ text, SourceCorrect source bytes text := by
  have proof := correct opt source
  cases h : parse source with
  | none =>
    have fail := (rejected opt source).mpr h
    rw [fail] at ok
    contradiction
  | some t =>
    rw [h] at proof
    obtain ⟨file, result, prints⟩ := proof
    have same := Option.some.inj (result.symm.trans ok)
    subst bytes
    exact ⟨line t, t, h, rfl, prints⟩

-- Both modes share a single parse and a single observable result.
-- Direct mode has the additional exact upstream file identity.
theorem paired (source : List Nat) (direct fast : List X86.Byte)
    (hd : compileSource false source = some direct)
    (hf : compileSource true source = some fast) :
    ∃ t, parse source = some t ∧ direct = X86.Demo.executable t.expr ∧
      PrintsWhenRun (.ofList direct) (line t) ∧ PrintsWhenRun (.ofList fast) (line t) := by
  cases h : parse source with
  | none =>
    rw [(rejected false source).mpr h] at hd
    contradiction
  | some t =>
    have d := accepted false source t h
    have f := accepted true source t h
    rw [Option.some.inj (hd.symm.trans d.1), Option.some.inj (hf.symm.trans f.1)]
    refine ⟨t, rfl, ?_, d.2, f.2⟩
    simp [emit, Independent.image_eq]

#print axioms paired
#print axioms step_mass
#print axioms scan_mass
#print axioms parsed_bound
#print axioms rejected
#print axioms accepted
#print axioms correct
#print axioms artifact
end SourceCompiler
