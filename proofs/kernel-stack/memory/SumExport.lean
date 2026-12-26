import CopyExport
import SumWorker

/-!
  Each closed spelling requires the same worker bytes. Check the source
  against its own constructor and pattern, then prove the call using the
  actual body selected from the supplied module.
  The private memory, fresh globals and engine assumptions are those of
  CopyExport. No claim for a different constructor or an arbitrary match.
-/
namespace FrameMemory.SumExport

abbrev Raw := List Nat

inductive Family where
  | option
  | result
  | choice

/-- The authored variant has its own constructors, independent of the
    prelude types. Only Full carries a field. -/
inductive Choice where
  | empty
  | full (value : BitVec 64)

/-- The compiler abbreviates the match patterns for the prelude types. -/
def source (kind : Family) : Raw :=
  let declaration := match kind with
    | .choice =>
      "@id(\"aff.choice\")\nvariant Choice {\n    @id(\"aff.empty\")\n    Empty,\n" ++
      "    @id(\"aff.full\")\n    Full {\n        @id(\"aff.payload\")\n" ++
      "        value: i64,\n    },\n}\n\n"
    | .option | .result => ""
  let body := match kind with
    | .option =>
      "    let item = Option<i64>::Some { value: value };\n" ++
      "    match item { Some(kept) => kept, _ => 0, }\n"
    | .result =>
      "    let item = Result<i64, i64>::Err { error: value };\n" ++
      "    match item { Err(kept) => kept, _ => 0, }\n"
    | .choice =>
      "    let item = Choice::Full { value: value };\n" ++
      "    match item { Choice::Full { value: kept } => kept, _ => 0, }\n"
  ("module aff.core;\n\n" ++ declaration ++
    "@id(\"aff.first\")\nfn first(value: i64) -> i64\n{\n" ++
    body ++ "}\n\n@id(\"aff.main\")\nfn main() -> i64\n{\n    0\n}\n").toList.map Char.toNat

/-- No Wasm tags, addresses or bit offsets appear in the source semantics. -/
def sourceFirst (kind : Family) (value : BitVec 64) : BitVec 64 :=
  match kind with
  | .option =>
    let item : Option (BitVec 64) := some value
    match item with
    | some kept => kept
    | none => 0
  | .result =>
    let item : Except (BitVec 64) (BitVec 64) := .error value
    match item with
    | .error kept => kept
    | .ok _ => 0
  | .choice =>
    let item := Choice.full value
    match item with
    | .full kept => kept
    | .empty => 0

/-- Three 16-byte sum carriers and the wrapper's 8-byte result. -/
def Isolated (m after : Bytes) : Prop :=
  ∀ i, i < 65480 ∨ 65536 ≤ i → after i = m i

def check (kind : Family) (text raw name : Raw) : Bool :=
  decide (text = source kind) && decide (name = CopyExport.symbol) &&
    decide (CopyExport.scan raw = some SumWorker.workerBody)

def run (raw : Raw) (m : Bytes) (x : BitVec 64) : Option CopyExport.Answer := do
  let worker ← CopyExport.scan raw
  CopyExport.invoke SumWorker.run worker m x 65536 0 0

theorem agrees {kind : Family} {text raw name : Raw}
    (checked : check kind text raw name = true) :
    text = source kind ∧ name = CopyExport.symbol ∧
    ∀ (m : Bytes) (x : BitVec 64), ∃ finalMem, run raw m x =
      some ⟨x,65536,0,0,finalMem⟩ ∧ Isolated m finalMem := by
  simp only [check, Bool.and_eq_true, decide_eq_true_eq] at checked
  obtain ⟨⟨textEq, nameEq⟩, scanned⟩ := checked
  refine ⟨textEq, nameEq, ?_⟩
  intro m x
  simp only [run, scanned, Option.bind_eq_bind, Option.bind_some]
  exact CopyExport.invoke_first SumWorker.run SumWorker.workerBody m x (Isolated m)
    (SumWorker.first m x) (SumWorker.isolation m x)

def Certified (kind : Family) (text raw name : Raw) : Prop :=
  text = source kind ∧ name = CopyExport.symbol ∧
  ∀ (m : Bytes) (x : BitVec 64), ∃ finalMem, run raw m x =
    some ⟨sourceFirst kind x,65536,0,0,finalMem⟩ ∧ Isolated m finalMem

theorem certifies {kind : Family} {text raw name : Raw}
    (checked : check kind text raw name = true) : Certified kind text raw name := by
  cases kind <;> exact agrees checked

#print axioms agrees
#print axioms certifies

end FrameMemory.SumExport
