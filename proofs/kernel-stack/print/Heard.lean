/- Append after Say, Page and Fuel. Scalar modules with loops and the two print
   imports, which are assumed to behave as `put` says. The package README lists the
   assumptions. A module without prints has seven imports, one with prints nine.

   There is no general simulation theorem for modules with loops; Follow has one for
   the others. The theorem at the end is about one file, whose program takes no
   input: the source and the decoded module both run to an end, for all larger fuel,
   and agree. That the module is valid Wasm is checked by the engine. The decoder is
   strict about the sections and the instruction set, but types only the values that
   a run meets. -/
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

-- As `nowEnv`: compute the values before going on.
private def nowWords : List Word → (List Word → α) → α
  | [], k => k []
  | .i32 w :: rest, k => nowNat w.toNat fun w => nowWords rest fun rest =>
      k (.i32 (BitVec.ofNat 32 w) :: rest)
  | .i64 w :: rest, k => nowNat w.toNat fun w => nowWords rest fun rest =>
      k (.i64 (BitVec.ofNat 64 w) :: rest)

private theorem nowWords_eq : ∀ (ws : List Word) (k : List Word → α), nowWords ws k = k ws
  | [], _ => rfl
  | .i32 _ :: rest, _ | .i64 _ :: rest, _ => by simp [nowWords, nowNat_eq, nowWords_eq rest]

private def nowInts : List Int → (List Int → α) → α
  | [], k => k []
  | n :: rest, k => nowInt n fun n => nowInts rest fun rest => k (n :: rest)

private def nowEvent (s : State) : State :=
  match s.history with
  | ⟨slot, args, some n⟩ :: rest => nowInts args fun args => nowInt n fun n =>
      { s with history := ⟨slot, args, some n⟩ :: rest }
  | ⟨slot, args, none⟩ :: rest => nowInts args fun args =>
      { s with history := ⟨slot, args, none⟩ :: rest }
  | [] => s

private def put (index : Nat) (s : State) : Option State := do
  let .i32 c :: .i64 w :: rest := s.stack | none
  guard (if index = 7 then printCount c.toInt else c = 0 ∨ c = 1)
  return { s with stack := rest, history := ⟨index, [w.toInt, c.toInt], none⟩ :: s.history }

inductive Ins where
  | op (o : Op)
  | drop
  | arms (result : Option Nat) (yes no : List Ins)
  -- Both have no parameter and no result.
  | block (body : List Ins)
  | loop (body : List Ins)
  | jump (depth : Nat)
  | jumpIf (depth : Nat)

structure Routine where
  params : List Nat
  ret : Nat
  locals : List Nat
  code : List Ins

/-- The defined functions follow the `imports`. -/
structure Program where
  imports : Nat
  funcs : List Routine

inductive Go where
  | next (s : State)
  -- A branch to the label at this depth outside.
  | jump (depth : Nat) (s : State)
  | stop (o : Observation)

private abbrev Walk := List Ins → State → Option Go

/-- The state after a construct whose body started with an empty stack. -/
private def joined (result : List Nat) (rest : List Word) : Go → Option Go
  | .stop o => some (.stop o)
  | .next s => do
    guard (s.stack.map laneOf = result)
    return .next { s with stack := s.stack ++ rest }
  | .jump 0 s => do
    guard (result = [])
    return .next { s with stack := rest }
  | .jump (k + 1) s => some (.jump k s)

private def rejoined (run : Walk) (body : List Ins) (rest : List Word) : Go → Option Go
  | .jump 0 s => nowWords s.locals fun locals => nowNat s.depth.toNat fun depth =>
      run [.loop body] { s with stack := rest, locals, depth := BitVec.ofNat 32 depth }
  | go => joined [] rest go

private def zeroOf (lane : Nat) : Word := if lane == 126 then .i64 0 else .i32 0

private def called (run : Walk) (f : Routine) (s : State) : Option Go := do
  let args := (s.stack.take f.params.length).reverse
  guard (args.map laneOf = f.params)
  let entered := nowWords args fun args => nowNat s.depth.toNat fun depth =>
    run f.code ⟨args ++ f.locals.map zeroOf, [], BitVec.ofNat 32 depth, s.history⟩
  match ← entered with
  | .stop o => return .stop o
  | .jump .. => none
  | .next frame =>
    let [v] := frame.stack | none
    guard (laneOf v = f.ret)
    return .next ⟨s.locals, v :: s.stack.drop f.params.length, frame.depth, frame.history⟩

private def flat (s : State) (o : Op) : Option Go := do
  match ← step ⟨[], 0⟩ (fun _ _ => none) s o with
  | .next s => return .next s
  | .stop o => return .stop o

private def act (m : Program) (run : Walk) (s : State) : Ins → Option Go
  | .op (.call index) =>
    if index < 7 then
      (flat s (.call index)).map fun
        | .next s => .next (nowEvent s)
        | go => go
    else if index < m.imports then (put index s).map fun s => .next (nowEvent s)
    else m.funcs[index - m.imports]?.bind fun f => called run f s
  | .op o => flat s o
  | .drop => match s.stack with
    | _ :: rest => some (.next { s with stack := rest })
    | [] => none
  | .arms result yes no => match s.stack with
    | .i32 test :: rest =>
      run (if test == 0 then no else yes) { s with stack := [] } >>= joined result.toList rest
    | _ => none
  | .block body => run body { s with stack := [] } >>= joined [] s.stack
  | .loop body => run body { s with stack := [] } >>= rejoined run body s.stack
  | .jump k => some (.jump k s)
  | .jumpIf k => match s.stack with
    | .i32 test :: rest =>
      let s := { s with stack := rest }
      some (if test == 0 then .next s else .jump k s)
    | _ => none

private def onward (m : Program) (run : Walk) : Option Go → Ins → Option Go
  | some (.next s), op => act m run s op
  | other, _ => other

/-- Fuel bounds nesting, calls and the turns of a loop. -/
def perform (m : Program) (fuel : Nat) (ops : List Ins) (s : State) : Option Go :=
  match fuel with
  | 0 => none
  | n + 1 => ops.foldl (onward m (perform m n)) (some (.next s))

private def label : Reader Nat := u32

-- The instructions up to `end` (11) or `else` (5), and which of them it was.
private def sequence : Nat → Reader (List Ins × Nat)
  | 0, _ | _, [] => none
  | fuel + 1, opcode :: bs => do
    if opcode == 11 || opcode == 5 then return (([], opcode), bs)
    let (ins, after) ← match opcode with
      | 4 => do
        let t :: rest := bs | none
        guard (t == 64 || lane t)
        let result := if t == 64 then none else some t
        let ((yes, last), rest) ← sequence fuel rest
        if last == 5 then
          let ((no, 11), rest) ← sequence fuel rest | none
          pure (Ins.arms result yes no, rest)
        else
          guard (t == 64)
          pure (Ins.arms none yes [], rest)
      | 2 | 3 => do
        let 64 :: rest := bs | none
        let ((body, 11), rest) ← sequence fuel rest | none
        pure (if opcode == 2 then Ins.block body else Ins.loop body, rest)
      | 12 | 13 => do
        let (k, rest) ← label bs
        pure (if opcode == 12 then Ins.jump k else Ins.jumpIf k, rest)
      | 26 => pure (Ins.drop, bs)
      | _ => do
        let (op, rest) ← plain opcode bs
        pure (Ins.op op, rest)
    let ((tail, last), rest) ← sequence fuel after
    return ((ins :: tail, last), rest)

private def printSigs : List Sig := hostSigs ++ [([126, 127], none), ([126, 127], none)]

private def printImports : List (Bytes × Nat) :=
  imports ++ ["spx_print_literal_v1", "spx_print_i64_v1"].map fun field =>
    (field.toList.map Char.toNat, 3)

private def routine (sig : Sig) (raw : Bytes) : Option Routine := do
  let (params, some ret) := sig | none
  let (locals, bytes) ← items localGroup raw
  let (code, 11) ← complete (sequence bytes.length) bytes | none
  return ⟨params, ret, locals, code⟩

def decodeProgram (raw : Bytes) : Option Program := do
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
  guard (fields == imports || fields == printImports)
  let sigs := if fields.length == 7 then hostSigs else printSigs
  let ids ← complete (items u32) indices
  let declared ← ids.mapM fun i => table[i]?
  guard (declared.length ≥ 2 && declared.getLast? == some mainSig)
  guard (table == (sigs ++ declared).eraseDups)
  guard (globals == [1, 127, 1, 65, 0, 11])
  let entry ← complete exported exports
  guard (entry == fields.length + declared.length - 1)
  let bodies ← complete (items vector) code
  guard (bodies.length == declared.length)
  return ⟨fields.length, ← (declared.zip bodies).mapM fun (sig, body) => routine sig body⟩

/-- The function of the wrapper that is exported, which first resets the depth. -/
private def opening (m : Program) : Option (List Ins) :=
  match m.funcs.getLast? with
  | some ⟨[], 126, [], .op (.c32 0) :: .op .globalSet :: rest⟩ =>
    some (.op (.c32 0) :: .op .globalSet :: rest)
  | _ => none

private def closing : Go → Option Observation
  | .stop o => some o
  | .next s => publish (.next s)
  | .jump .. => none

/-- No result when the output is over the budget. The chunks only grow, so the
    total at the end decides for every earlier call as well. -/
def performFile (raw : Bytes) (fuel : Nat) (d : BitVec 32) : Option Observation := do
  let m ← decodeProgram raw
  let ops ← opening m
  let go ← perform m fuel ops ⟨[], [], d, []⟩
  let o ← closing go
  guard (((heard o.events).map fun c => c.2.length).sum ≤ outputLimit)
  return o

private def Extends (x y : Walk) : Prop := ∀ ops s, Keeps (x ops s) (y ops s)

private theorem moreAct {x y : Walk} (h : Extends x y) (m : Program) (s : State) (op : Ins) :
    Keeps (act m x s op) (act m y s op) := by
  cases op with
  | op o =>
    cases o with
    | call index =>
      simp only [act]
      split
      · exact fixed _
      split
      · exact fixed _
      refine liftBind (fixed _) fun f => ?_
      unfold called
      refine liftBind (fixed _) fun _ => ?_
      simp only [nowWords_eq, nowNat_eq]
      exact liftBind (h _ _) fun _ => fixed _
    | _ => simp only [act]; exact fixed _
  | arms result yes no =>
    simp only [act]
    split
    · exact liftBind (h _ _) fun _ => fixed _
    · exact fixed _
  | block body => simp only [act]; exact liftBind (h _ _) fun _ => fixed _
  | loop body =>
    simp only [act]
    refine liftBind (h _ _) fun go => ?_
    unfold rejoined
    split
    · simp only [nowWords_eq, nowNat_eq]; exact h _ _
    · exact fixed _
  | _ => simp only [act]; exact fixed _

private theorem moreTurns {x y : Walk} (h : Extends x y) (m : Program)
    (ops : List Ins) (a b : Option Go) (hab : Keeps a b) :
    Keeps (ops.foldl (onward m x) a) (ops.foldl (onward m y) b) := by
  induction ops generalizing a b with
  | nil => exact hab
  | cons op rest ih =>
    apply ih
    cases a with
    | none => intro v eq; contradiction
    | some go =>
      rw [hab _ rfl]
      cases go with
      | next s => exact moreAct h m s op
      | _ => exact fixed _

private theorem morePerform (m : Program) {n k : Nat} (le : n ≤ k) :
    Extends (perform m n) (perform m k) := by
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
  refine liftBind (fixed _) fun m => liftBind (fixed _) fun ops => ?_
  exact liftBind (morePerform m le _ _) fun _ => fixed _

/-- The wrapper resets the depth, whatever a failed call has left there. -/
theorem perform_reset (raw : Bytes) (fuel : Nat) (d : BitVec 32) :
    performFile raw fuel d = performFile raw fuel 0 := by
  unfold performFile
  cases decodeProgram raw with
  | none => rfl
  | some m =>
    simp only [Option.bind_eq_bind, Option.bind_some]
    cases found : opening m with
    | none => rfl
    | some ops =>
      unfold opening at found
      split at found
      · cases found
        cases fuel <;> rfl
      · contradiction

instance [DecidableEq ε] [DecidableEq α] : DecidableEq (Except ε α)
  | .error a, .error b => decidable_of_iff (a = b) (by simp)
  | .ok a, .ok b => decidable_of_iff (a = b) (by simp)
  | .error _, .ok _ | .ok _, .error _ => .isFalse (by simp)

def answer : Result → Option Status
  | .error (.arithmetic code) => some (.arithmetic code)
  | .error (.contract clause) => some (.contract clause)
  | .ok (.i n) => some (.returned n)
  | .ok (.b _) => none

/-- One program and one module. The source text, the result, both output streams
    and the decoded module belong together. -/
def Heard (P : List TalkFun) (main fuel : Nat) (moduleName : String) (permits : List String)
    (labels : List Label) (source file : Bytes) (r : Result) (output : Output) : Prop :=
  spells fuel moduleName permits labels P source = true ∧
  labels[main]?.map Label.name = some "main" ∧
  (∀ Q, quiet P = some Q →
    Eval Q [] (.call main []) r ∧ Reaches Q (.call main []) r) ∧
  ∃ w o, published r w = output ∧
    (∀ n ≥ fuel, say P n [] (.call main []) = some (r, w)) ∧
    (∀ n ≥ fuel, ∀ d, performFile file n d = some o) ∧
    answer r = some o.status ∧
    ∀ e, stream e (heard o.events) = stream e w

theorem hear {P : List TalkFun} {main fuel : Nat} {moduleName : String} {permits : List String}
    {labels : List Label} {source file : Bytes} {r : Result} {output : Output}
    {w : Written} {o : Observation}
    (spelled : spells fuel moduleName permits labels P source = true)
    (root : labels[main]?.map Label.name = some "main")
    (said : say P fuel [] (.call main []) = some (r, w))
    (ran : performFile file fuel 0 = some o)
    (read : published r w = output) (status : answer r = some o.status)
    (stdout : stream false (heard o.events) = stream false w)
    (stderr : stream true (heard o.events) = stream true w) :
    Heard P main fuel moduleName permits labels source file r output := by
  refine ⟨spelled, root, fun Q whole => ?_, w, o, read, fun _ le => say_more le said,
    fun _ le d => perform_more file d le o ((perform_reset file fuel d).trans ran),
    status, fun e => by cases e <;> assumption⟩
  have ev := quiet_eval whole said
  have steps := source_steps ev
  rw [close, substEnvAt] at steps
  exact ⟨ev, steps⟩

-- A loop that is left by the second of two branches: 3 turns.
example : (perform ⟨7, []⟩ 8 [.block [.loop [.op (.get 0), .op (.c64 3), .op (.simple 89),
      .jumpIf 1, .op (.get 0), .op (.c64 1), .op (.simple 124), .op (.setLocal 0), .jump 0]],
      .op (.get 0)] ⟨[.i64 0], [], 0, []⟩).bind closing = some ⟨.returned 3, 0, []⟩ := by rfl

#print axioms perform_more
#print axioms perform_reset
#print axioms hear
end CoreBytes
