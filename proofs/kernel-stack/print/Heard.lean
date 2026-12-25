/- Append after Say, Page and Fuel. Modules with the two print imports. They have
   the indices 7 and 8, so the first defined function has index 9. An image keeps
   the numbering of the other modules, in which it has index 7. The two imports
   are assumed to behave as `put` says; the package README lists the assumptions.

   There is no general simulation theorem for this module shape. The theorem at
   the end is about one file, whose program takes no input: the source and the
   decoded module both run to an end, for all larger fuel, and agree. -/
namespace CoreBytes
open Kernel0 KernelStack

/-- The assumed budget of one call for both streams together. -/
def outputLimit : Nat := 16777216

private def printCount (c : Int) : Bool := (1 ≤ c && c ≤ 8) || (17 ≤ c && c ≤ 24)

private def lowBytes : Nat → Nat → List Nat
  | 0, _ => []
  | n + 1, w => w % 256 :: lowBytes n (w / 256)

/-- What an import call appends. The other imports write nothing. -/
def chunk (e : Event) : Written :=
  match e.slot, e.args with
  | 7, [w, c] => [(decide (16 ≤ c), lowBytes (c.toNat % 16) (BitVec.ofInt 64 w).toNat)]
  | 8, [v, s] => [(decide (s = 1), digits v)]
  | _, _ => []

def heard (events : List Event) : Written := events.flatMap chunk

private def put (index : Nat) (s : State) : Option Flow := do
  let .i32 c :: .i64 w :: rest := s.stack | none
  guard (if index = 7 then printCount c.toInt else c = 0 ∨ c = 1)
  return .next { s with stack := rest, history := ⟨index, [w.toInt, c.toInt], none⟩ :: s.history }

private def soundStep (m : Image) (run : Runner) (s : State) : Op → Option Flow
  | .call index =>
    if index < 7 then step m run s (.call index)
    else if index < 9 then put index s
    else step m run s (.call (index - 2))
  | op => step m run s op

private def soundNext (m : Image) (run : Runner) : Option Flow → Op → Option Flow
  | none, _ => none
  | some (.stop o), _ => some (.stop o)
  | some (.next s), op => soundStep m run s op

def perform (m : Image) (fuel : Nat) (ops : List Op) (s : State) : Option Flow :=
  match fuel with
  | 0 => none
  | n + 1 => ops.foldl (soundNext m (perform m n)) (some (.next s))

-- A print leaves the operand stack as it was. The remaining instructions have
-- the types that the decoder of the other modules checks.
private def withoutPrints (slots : List Nat) : List Op → Option (List Op)
  | .c64 _ :: .c32 c :: .call 7 :: rest => do
    guard (printCount c)
    withoutPrints slots rest
  | .get i :: .c32 c :: .call 8 :: rest => do
    guard (slots[i]? == some 126 && (c == 0 || c == 1))
    withoutPrints slots rest
  | op :: rest => (withoutPrints slots rest).map (op :: ·)
  | [] => some []

private def printSigs : List Sig := hostSigs ++ [([126, 127], none), ([126, 127], none)]

private def printImports : List (Bytes × Nat) :=
  imports ++ ["spx_print_literal_v1", "spx_print_i64_v1"].map fun field =>
    (field.toList.map Char.toNat, 3)

private def printBody (targets : List Sig) (wrapper : Bool) (sig : Sig) (raw : Bytes) :
    Option Func := do
  let (params, some ret) := sig | none
  let (locals, bytes) ← items localGroup raw
  let code ← complete (instructions bytes.length 11) bytes
  if wrapper then
    guard (sig == mainSig && locals.isEmpty)
    let [.c32 0, .globalSet, .call f] := code | none
    guard (9 ≤ f && targets[f]? == some mainSig)
  else
    guard (locals.head? == some ret)
    let slots := params ++ locals
    let (ops, checks) ← payload params.length code
    let quiet ← withoutPrints slots ops
    let final ← stackTypes 1 targets params.length slots bytes.length quiet []
    guard (final == [ret])
    let after ← stackTypes 2 targets params.length slots bytes.length checks []
    guard (after == [])
  return ⟨params, ret, locals, code⟩

def decodePrinting (raw : Bytes) : Option Image := do
  guard (raw.length ≤ 1048576 && raw.all (fun b => b < 256))
  let 0 :: 97 :: 115 :: 109 :: 1 :: 0 :: 0 :: 0 :: bs := raw | none
  let (types, bs) ← readSection 1 bs
  let (importsRaw, bs) ← readSection 2 bs
  let (indices, bs) ← readSection 3 bs
  let (globals, bs) ← readSection 6 bs
  let (exports, bs) ← readSection 7 bs
  let (code, []) ← readSection 10 bs | none
  let table ← complete (items signature) types
  let fields ← complete (items importSpec) importsRaw
  guard (fields == printImports)
  let ids ← complete (items u32) indices
  let declared ← ids.mapM fun i => table[i]?
  guard (declared.length ≥ 2 && declared.getLast? == some mainSig)
  guard (table == (printSigs ++ declared).eraseDups)
  guard (globals == [1, 127, 1, 65, 0, 11])
  let entry ← complete exported exports
  guard (entry == 9 + declared.length - 1)
  let bodies ← complete (items vector) code
  guard (bodies.length == declared.length)
  let targets := printSigs ++ declared.dropLast
  let funcs ← (declared.zip bodies).zipIdx.mapM fun ((sig, body), i) =>
    printBody targets (9 + i == entry) sig body
  return ⟨funcs, entry - 2⟩

/-- No result when the output is over the budget. The chunks only grow, so the
    total at the end decides for every earlier call as well. -/
def performFile (raw : Bytes) (fuel : Nat) (d : BitVec 32) : Option Observation :=
  match decodePrinting raw with
  | none => none
  | some m =>
    if resets m then do
      let ops ← entryCode m
      let flow ← perform m fuel ops ⟨[], [], d, []⟩
      let o ← publish flow
      guard (((heard o.events).map fun c => c.2.length).sum ≤ outputLimit)
      return o
    else none

private theorem moreSound {x y : Runner} (h : ExtendsRun x y) (m : Image) (s : State) (op : Op) :
    Keeps (soundStep m x s op) (soundStep m y s op) := by
  cases op with
  | call i =>
    simp only [soundStep]
    split
    · exact moreStep h m s _
    split
    · exact fixed _
    · exact moreStep h m s _
  | _ => simp only [soundStep]; exact moreStep h m s _

private theorem moreTurns {x y : Runner} (h : ExtendsRun x y) (m : Image)
    (ops : List Op) (a b : Option Flow) (hab : Keeps a b) :
    Keeps (ops.foldl (soundNext m x) a) (ops.foldl (soundNext m y) b) := by
  induction ops generalizing a b with
  | nil => exact hab
  | cons op rest ih =>
    apply ih
    cases a with
    | none => intro v eq; contradiction
    | some f =>
      rw [hab _ rfl]
      cases f with
      | stop _ => exact fixed _
      | next s => exact moreSound h m s op

private theorem morePerform (m : Image) {n k : Nat} (le : n ≤ k) :
    ExtendsRun (perform m n) (perform m k) := by
  induction n generalizing k with
  | zero => intro ops s v eq; contradiction
  | succ n ih =>
    cases k with
    | zero => contradiction
    | succ k =>
      intro ops s
      exact moreTurns (ih (Nat.le_of_succ_le_succ le)) m ops _ _ (fixed _)

theorem perform_more (raw : Bytes) (d : BitVec 32) {n k : Nat} (le : n ≤ k) (o : Observation)
    (done : performFile raw n d = some o) : performFile raw k d = some o := by
  suffices h : Keeps (performFile raw n d) (performFile raw k d) from h o done
  unfold performFile
  cases decodePrinting raw with
  | none => exact fixed _
  | some m =>
    simp only
    split
    · exact liftBind (fixed _) fun _ => liftBind (morePerform m le _ _) fun _ => fixed _
    · exact fixed _

/-- The wrapper resets the depth, whatever a failed call has left there. -/
theorem perform_reset (raw : Bytes) (fuel : Nat) (d : BitVec 32) :
    performFile raw fuel d = performFile raw fuel 0 := by
  unfold performFile
  cases decodePrinting raw with
  | none => rfl
  | some m =>
    simp only
    split
    · rename_i h
      unfold resets at h
      split at h
      · rename_i tail code
        rw [code]
        cases fuel <;> rfl
      · contradiction
    · rfl

def answer : Result → Option Status
  | .error (.arithmetic code) => some (.arithmetic code)
  | .error (.contract clause) => some (.contract clause)
  | .ok (.i n) => some (.returned n)
  | .ok (.b _) => none

/-- One printing program and one module. The source text, the result, both output
    streams and the decoded module belong together. -/
def Heard (P : List TalkFun) (main fuel : Nat) (moduleName : String) (permits : List String)
    (labels : List Label) (source file : Bytes) (r : Result) (output : Output) : Prop :=
  renderPrinting fuel moduleName permits labels P = some source ∧
  labels[main]?.map (·.names.name) = some "main" ∧
  Eval (silent P) [] (.call main []) r ∧ Reaches (silent P) (.call main []) r ∧
  ∃ w o, published r w = output ∧
    (∀ n ≥ fuel, say P n [] (.call main []) = some (r, w)) ∧
    (∀ n ≥ fuel, ∀ d, performFile file n d = some o) ∧
    answer r = some o.status ∧
    ∀ e, stream e (heard o.events) = stream e w

theorem hear {P : List TalkFun} {main fuel : Nat} {moduleName : String} {permits : List String}
    {labels : List Label} {source file : Bytes} {r : Result} {output : Output}
    {w : Written} {o : Observation}
    (printed : renderPrinting fuel moduleName permits labels P = some source)
    (root : labels[main]?.map (·.names.name) = some "main")
    (said : say P fuel [] (.call main []) = some (r, w))
    (ran : performFile file fuel 0 = some o)
    (read : published r w = output) (status : answer r = some o.status)
    (stdout : stream false (heard o.events) = stream false w)
    (stderr : stream true (heard o.events) = stream true w) :
    Heard P main fuel moduleName permits labels source file r output := by
  have ev := silent_eval said
  have steps := source_steps ev
  rw [close, substEnvAt] at steps
  exact ⟨printed, root, ev, steps, w, o, read, fun _ le => say_more le said,
    fun _ le d => perform_more file d le o ((perform_reset file fuel d).trans ran),
    status, fun e => by cases e <;> assumption⟩

#print axioms perform_more
#print axioms perform_reset
#print axioms hear
end CoreBytes
