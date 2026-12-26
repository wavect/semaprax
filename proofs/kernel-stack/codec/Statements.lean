/- Append after Entries and the print parts. Single exports whose function has
   assignments, loops, early exits or prints, in a module that can have functions
   outside the profile. `Agrees` is about each run of the source that ends, and `Ends`
   says that every run does. -/
namespace CoreBytes.Codec
open KernelStack Bridge.Speak

/-- As `scan`, for a module with or without the two print imports, whose number of
    imports it returns. -/
def scanned (raw : Bytes) : Option (Nat × Parts) := do
  guard (raw.length ≤ 1048576 && raw.all (fun b => b < 256))
  let 0 :: 97 :: 115 :: 109 :: 1 :: 0 :: 0 :: 0 :: bs := raw | none
  let (types, bs) ← readSection 1 bs
  let (importsRaw, bs) ← readSection 2 bs
  let (indices, bs) ← readSection 3 bs
  let (globals, bs) ← readSection 6 bs
  let (exportsRaw, bs) ← readSection 7 bs
  let (code, []) ← readSection 10 bs | none
  let table ← complete (items anySignature) types
  let fields ← complete (items importSpec) importsRaw
  guard (fields == imports || fields == printImports)
  let sigs := (if fields.length == 7 then hostSigs else printSigs).eraseDups
  guard (table.take sigs.length == sigs)
  guard (globals == [1, 127, 1, 65, 0, 11])
  let ids ← complete (items u32) indices
  let declared ← ids.mapM fun i => table[i]?
  let bodies ← complete (items vector) code
  guard (bodies.length == declared.length)
  let exports ← complete (items exportedFunction) exportsRaw
  guard ((exports.map Prod.fst).eraseDups.length == exports.length)
  guard (exports.all fun e => e.2 < fields.length + declared.length)
  return (fields.length, ⟨declared, bodies, exports⟩)

/-- A body that is not decoded becomes an instruction without a step. -/
def loaded (sig : Sig) (body : Bytes) : Routine :=
  (routine sig body).getD ⟨sig.1, 0, [], [.op (.simple 1)]⟩

def Parts.program (p : Parts) (n : Nat) : Program :=
  ⟨n, (p.declared.zip p.bodies).map fun x => loaded x.1 x.2⟩

private def settled : Go → Option Observation
  | .stop o => some o
  | .next s =>
    match s.stack with
    | [.i64 v] => some (finish s (.returned v.toInt))
    | [.i32 v] => some (finish s (.returned v.toInt))
    | _ => none
  | .jump .. => none

/-- Whether the output is within the budget that the imports are assumed to have. -/
def Fitting (o : Observation) : Prop := ((heard o.events).map fun c => c.2.length).sum ≤ outputLimit

/-- The host calls the export `name` of the file with these machine words. There is no
    outcome when the output is over the budget. -/
def callsExport (raw name : Bytes) (fuel : Nat) (args : List Word) (depth : BitVec 32) :
    Option Observation := do
  let (n, p) ← scanned raw
  let index ← p.exports.lookup name
  let go ← perform (p.program n) fuel [.op (.call index)] ⟨[], args.reverse, depth, []⟩
  let o ← settled go
  guard (((heard o.events).map fun c => c.2.length).sum ≤ outputLimit)
  return o

/-- Every call, also in code that is not reached, is an import or a member of `S`. -/
def Within (S : List Nat) (base : Nat) (ops : List Ins) : Prop :=
  ∀ i ∈ calls ops, i < base ∨ i - base ∈ S

private theorem alike {S : List Nat} {a b : Program} (base : a.imports = b.imports)
    (same : ∀ i ∈ S, ∃ f, a.funcs[i]? = some f ∧ b.funcs[i]? = some f ∧
      Within S a.imports f.code) :
    ∀ (n : Nat) (ops : List Ins) (s : State), Within S a.imports ops →
      perform a n ops s = perform b n ops s := by
  intro n
  induction n with
  | zero => intros; rfl
  | succ n ih =>
    intro ops s h
    simp only [perform]
    generalize some (Go.next s) = x
    induction ops generalizing x with
    | nil => rfl
    | cons op rest more =>
      have now : ∀ i ∈ calls1 op, i < a.imports ∨ i - a.imports ∈ S :=
        fun i m => h i (by simp only [calls, List.mem_append]; exact .inl m)
      have later : Within S a.imports rest :=
        fun i m => h i (by simp only [calls, List.mem_append]; exact .inr m)
      have one : onward a (perform a n) x op = onward b (perform b n) x op := by
        match x with
        | none | some (.stop _) | some (.jump ..) => rfl
        | some (.next s) =>
          cases op with
          | op o =>
            cases o <;> try rfl
            case call i =>
              simp only [onward, act, ← base]
              by_cases low : i < 7
              · simp only [low, ↓reduceIte]
              by_cases host : i < a.imports
              · simp only [low, host, ↓reduceIte]
              obtain ⟨f, fa, fb, inner⟩ := same _ ((now i (by simp [calls1])).resolve_left host)
              have run := fun t => ih f.code t inner
              simp only [low, host, ↓reduceIte, fa, fb, Option.bind_some, called, run]
          | arms result yes no =>
            simp only [onward, act]
            split <;> try rfl
            rename_i test _ _
            have pick : Within S a.imports (if test == 0 then no else yes) := by
              intro i m
              refine now i ?_
              simp only [calls1, List.mem_append]
              split at m
              · exact .inr m
              · exact .inl m
            simp only [ih _ _ pick]
          | block body =>
            simp only [onward, act]
            rw [ih body _ now]
          | loop body =>
            have whole : Within S a.imports [.loop body] := by
              intro i m
              simp only [calls, List.append_nil] at m
              exact now i m
            have again : rejoined (perform a n) body = rejoined (perform b n) body := by
              funext rest go
              unfold rejoined
              split <;> simp only [nowWords_eq, nowNat_eq, ih _ _ whole]
            simp only [onward, act, again]
            rw [ih body _ now]
          | _ => rfl
      simp only [List.foldl_cons, one]
      exact more later _
end CoreBytes.Codec

namespace Bridge.Statements
open Kernel0 KernelStack CoreBytes CoreBytes.Codec Bridge.Speak Bridge.Entries

/-- The function that the host sees for function `j`. -/
def door (fd : TalkFun) (base j : Nat) : Routine :=
  ⟨fd.params.map tag, tag fd.ret, (spare fd.ret).map tag,
    .op (.c32 0) :: .op .globalSet :: (ups (Entries.loads 0 fd.params) ++
      ([.op (.call (base + j))] ++ ups (after fd.params.length fd.ret)))⟩

private def sameRoutine (a : Option Routine) (b : Routine) : Bool :=
  match a with
  | some a => sameRoutines [a] [b]
  | none => false

private theorem sameRoutine_eq {a : Option Routine} {b : Routine} (h : sameRoutine a b = true) :
    a = some b := by
  unfold sameRoutine at h
  split at h
  · exact congrArg some (List.cons.inj (sameRoutines_eq _ _ h)).1
  · contradiction

private def bounded (S : List Nat) (base : Nat) (ops : List Ins) : Bool :=
  (calls ops).all fun i => i < base || S.contains (i - base)

/-- The functions `S` of the program are the defined functions with the same numbers in
    the file, and they call each other and the host only. The other members of the
    program stand for functions about which nothing is said. With `ranks` the calls
    cannot nest too deeply. The functions in `tails` start again where they end in a call
    of themselves, which is then no nested call. -/
def covers (raw : CoreBytes.Bytes) (P : List TalkFun) (ranks : Option (List Nat))
    (tails S : List Nat) : Bool :=
  match scanned raw with
  | none => false
  | some (n, p) =>
    let m := p.program n
    match functions ⟨P, n, ranks, true, tails⟩ false 0 P with
    | none => false
    | some fs => decide (7 ≤ n) && S.all fun i =>
      match fs[i]? with
      | none => false
      | some f => sameRoutine m.funcs[i]? f && bounded S n f.code

/-- The export `name` is the door of function `j`, which can be called at depth 0. -/
def offered (raw : CoreBytes.Bytes) (P : List TalkFun) (ranks : Option (List Nat)) (S : List Nat)
    (name : CoreBytes.Bytes) (j : Nat) : Bool :=
  match scanned raw, P[j]? with
  | some (n, p), some fd => S.contains j && decide ((ranks.getD [])[j]?.getD 0 < 256) &&
    match p.exports.lookup name with
    | none => false
    | some index => decide (n ≤ index) && sameRoutine (p.program n).funcs[index - n]? (door fd n j)
  | _, _ => false

/-- The outcome that the source run with this result and output has. With `deep` a call
    that would nest more than 256 deep can be refused instead. -/
def Tallies (deep : Bool) (r : Result) (w : Written) (o : Observation) : Prop :=
  (Entries.Shows r o ∧ ∀ e, stream e (heard o.events) = stream e w) ∨ (deep = true ∧ Limit o)

/-- For every list of machine words of the declared types and every depth that an earlier
    run left behind. If the words are source values and the source run ends, then the call
    of the export ends with that value or failure code, and has written the same bytes on
    each stream. If a word for a Boolean is neither 0 nor 1, the call traps. -/
def Agrees (raw name : CoreBytes.Bytes) (P : List TalkFun) (j : Nat) (deep : Bool) : Prop :=
  ∃ fd, P[j]? = some fd ∧ ∀ args : List Word, args.map laneOf = fd.params.map tag →
    (∀ vs, Entries.Stands fd.params vs args → ∀ fuel r w,
      say P fuel [] (.call j (vs.map lit)) = some (r, w) →
      ∃ o, Tallies deep r w o ∧
        (Fitting o → ∃ k, ∀ n ≥ k, ∀ d, callsExport raw name n args d = some o)) ∧
    ((¬∃ vs, Entries.Stands fd.params vs args) → ∃ o, o.status = .trap ∧
      ∃ k, ∀ n ≥ k, ∀ d, callsExport raw name n args d = some o)

private theorem Walks.rest {M a b s t g} (whole : Walks M (a ++ b) s g)
    (first : Walks M a s (.next t)) : Walks M b t g := by
  obtain ⟨i, hi⟩ := whole
  obtain ⟨j, hj⟩ := first
  refine ⟨max i j + 1, ?_⟩
  rintro (_|n) h
  · omega
  have all := hi (n+1) (by omega)
  have one := hj (n+1) (by omega)
  simp only [perform, List.foldl_append] at all one ⊢
  rw [one] at all
  exact all

private def pushes : Env → List Ins
  | [] => []
  | .i n :: vs => .op (.c64 n) :: pushes vs
  | .b b :: vs => .op (.c32 (if b then 1 else 0)) :: pushes vs

private theorem literal {W : World} {S : Site} {ts : List Ty} {vs : Env}
    (typed : Aligned Good ts vs) : args W S [] [] 0 (vs.map lit) = some ⟨ts, [], pushes vs⟩ := by
  induction typed with
  | nil => rfl
  | @cons t v ts vs good _ ih =>
    cases v with
    | i n =>
      cases t
      · have fine : fitting n = true := decide_eq_true good
        simp [args, expr, lit, fine, ih, pushes]
      · contradiction
    | b b =>
      cases t
      · contradiction
      · simp [args, expr, lit, ih, pushes]

private theorem pushed (M : CoreBytes.Program) : ∀ (vs : Env) (s : State),
    Walks M (pushes vs) s (.next { s with stack := (vs.map word).reverse ++ s.stack })
  | [], s => still s
  | v :: vs, s => by
    have rest := pushed M vs { s with stack := word v :: s.stack }
    have one : ∀ (v : Val) (tail : List Ins) g,
        Walks M tail { s with stack := word v :: s.stack } g →
        Walks M (pushes [v] ++ tail) s g := by
      intro v tail g h
      refine Walks.chain ⟨1, ?_⟩ h
      rintro (_|n) k
      · omega
      rcases v with _ | (_ | _) <;> rfl
    have := one v _ _ rest
    cases v <;> simpa [pushes] using this

private theorem covered {raw : CoreBytes.Bytes} {P : List TalkFun} {ranks tails S}
    (h : covers raw P ranks tails S = true) : ∃ n p fs, scanned raw = some (n, p) ∧
      Speak.Linked ⟨P, n, ranks, true, tails⟩ ⟨n, fs⟩ (ranks = none) ∧
      ∀ i ∈ S, ∃ f, fs[i]? = some f ∧ (p.program n).funcs[i]? = some f ∧ Within S n f.code := by
  unfold covers at h
  split at h <;> try contradiction
  rename_i n p file
  dsimp only at h
  split at h <;> try contradiction
  rename_i fs made
  simp only [Bool.and_eq_true, List.all_eq_true, decide_eq_true_eq] at h
  obtain ⟨low, own⟩ := h
  refine ⟨n, p, fs, file, ⟨rfl, low, id, fun f fd found => ?_⟩, fun i inside => ?_⟩
  · obtain ⟨_, get⟩ := functions_get made
    obtain ⟨rt, compiled, placed⟩ := get f fd found
    simp only [function, Option.bind_eq_some_iff, Nat.zero_add] at compiled
    obtain ⟨x, _, compiled⟩ := compiled
    exact ⟨_, _, rt, rfl, compiled, placed⟩
  · have here := own i inside
    split at here <;> try contradiction
    rename_i f found
    simp only [Bool.and_eq_true, bounded, List.all_eq_true, Bool.or_eq_true, decide_eq_true_eq,
      List.contains_iff_mem] at here
    exact ⟨f, found, sameRoutine_eq here.1, here.2⟩

private theorem opened {raw name : CoreBytes.Bytes} {n : Nat} {p : Parts} {index : Nat}
    {fd : TalkFun} {j : Nat} {args : List Word} {g : Go} {o : Observation}
    (file : scanned raw = some (n, p)) (low : 7 ≤ n) (named : p.exports.lookup name = some index)
    (own : n ≤ index) (code : (p.program n).funcs[index - n]? = some (door fd n j))
    (lanes : args.map laneOf = fd.params.map tag)
    (run : Walks (p.program n) (ups (Entries.loads 0 fd.params) ++
      ([.op (.call (n + j))] ++ ups (after fd.params.length fd.ret)))
      ⟨args ++ (spare fd.ret).map freshWord, [], 0, []⟩ g)
    (seen : (match g with
      | .stop o => some o
      | .jump .. => none
      | .next t => match t.stack with
        | [v] => if laneOf v = tag fd.ret then settled (.next ⟨[], [v], t.depth, t.history⟩) else none
        | _ => none) = some o) (few : Fitting o) :
    ∃ k, ∀ n ≥ k, ∀ d, callsExport raw name n args d = some o := by
  obtain ⟨k, hk⟩ := run
  refine ⟨k+2, fun m hm d => ?_⟩
  obtain ⟨a, rfl⟩ : ∃ a, m = a + 2 := ⟨m-2, by omega⟩
  have size : fd.params.length = args.reverse.length := by
    simpa using (congrArg List.length lanes).symm
  have taken : (args.reverse.take fd.params.length).reverse = args := by
    rw [size, List.take_length, List.reverse_reverse]
  have none : args.reverse.drop fd.params.length = [] := by rw [size, List.drop_length]
  have inner := hk (a+1) (by omega)
  have six : ¬index < 7 := by omega
  have host : ¬index < n := by omega
  have body : perform (p.program n) (a+1) (door fd n j).code
      ⟨args ++ (spare fd.ret).map freshWord, [], d, []⟩ = some g := inner
  have step : perform (p.program n) (a+2) [.op (.call index)] ⟨[], args.reverse, d, []⟩ =
      act (p.program n) (perform (p.program n) (a+1)) ⟨[], args.reverse, d, []⟩ (.op (.call index)) := rfl
  simp only [callsExport, file, named, Option.bind_eq_bind, Option.bind_some]
  rw [step]
  have imports : (p.program n).imports = n := rfl
  simp only [act, six, host, imports, code, ↓reduceIte, Option.bind_some, CoreBytes.called,
    Option.bind_eq_bind, door, List.length_map, taken, none, lanes, guard, nowWords_eq, nowNat_eq,
    zeros, BitVec.ofNat_toNat, BitVec.setWidth_eq] at body ⊢
  rw [body]
  have few' : ((heard o.events).map fun c => c.2.length).sum ≤ outputLimit := few
  cases g with
  | jump => contradiction
  | stop o => cases seen; simp [settled, few']
  | next t =>
    simp only at seen ⊢
    split at seen
    · rename_i v only
      split at seen
      · rename_i same
        simp [only, same, seen, few']
      · contradiction
    · contradiction

private def shown : Val → Int
  | .i x => x
  | .b b => if b then 1 else 0

private theorem returned {ty : Ty} {v : Val} (good : Good ty v) (d : BitVec 32)
    (h : List Event) : settled (.next ⟨[], [word v], d, h⟩) =
      some (finish ⟨[], [word v], d, h⟩ (.returned
        (shown v))) := by
  cases v with
  | b b => cases b <;> rfl
  | i x =>
    have fits : Kernel0.i64Min ≤ x ∧ x ≤ Kernel0.i64Max := by
      cases ty
      · exact good
      · contradiction
    have eq : (BitVec.ofInt 64 x).toInt = x :=
      BitVec.toInt_ofInt_eq_self (by decide : 0 < 64) fits.1 (Int.lt_of_le_sub_one fits.2)
    simp [settled, word, eq, shown]

theorem agrees {raw : CoreBytes.Bytes} {P : List TalkFun} {S tails : List Nat}
    {ranks : Option (List Nat)} {name : CoreBytes.Bytes} {j : Nat} (functions : covers raw P ranks tails S = true)
    (exported : offered raw P ranks S name j = true) : Agrees raw name P j ranks.isNone := by
  obtain ⟨base, p, fs, file, linked, own⟩ := covered functions
  unfold offered at exported
  rw [file] at exported
  split at exported <;> try contradiction
  rename_i base' p' fd eq found
  cases Option.some.inj eq
  simp only [Bool.and_eq_true, decide_eq_true_eq, List.contains_iff_mem] at exported
  obtain ⟨⟨member, rank⟩, exported⟩ := exported
  split at exported <;> try contradiction
  rename_i index named
  simp only [Bool.and_eq_true, decide_eq_true_eq] at exported
  have low : 7 ≤ base := linked.low
  have move {s g} (h : Walks ⟨base, fs⟩ [.op (.call (base + j))] s g) :
      Walks (p.program base) [.op (.call (base + j))] s g := by
    obtain ⟨k, hk⟩ := h
    refine ⟨k, fun n hn => ?_⟩
    rw [← alike (S := S) (a := ⟨base, fs⟩) (b := p.program base) rfl own n _ s ?_]
    · exact hk n hn
    · intro i m
      simp only [calls, calls1, List.append_nil, List.mem_singleton] at m
      subst m
      exact .inr (by simpa using member)
  refine ⟨fd, found, fun args lanes => ?_⟩
  let s : State := ⟨args ++ (spare fd.ret).map freshWord, [], 0, []⟩
  have slots : ∀ (k : Nat) (w : Word), args[k]? = some w → s.locals[0 + k]? = some w := by
    intro k w h
    rw [Nat.zero_add]
    exact (List.getElem?_append_left (List.getElem?_eq_some_iff.mp h).1).trans h
  have enter {g o} := opened (o := o) (g := g) file low named exported.1
    (sameRoutine_eq exported.2) lanes
  refine ⟨fun vs stands fuel r w said => ?_, fun none => ?_⟩
  · obtain ⟨words, typed⟩ := stands
    rcases Entries.loaded bare fd.params 0 args s lanes slots with
      ⟨us, ⟨words', _⟩, load⟩ | ⟨none, _⟩
    case inr => exact absurd ⟨vs, words, typed⟩ none
    have ⟨load, quiet⟩ := carriedRun (M := p.program base) load
    simp only [carried, happened] at load quiet
    have made : expr ⟨P, base, ranks, true, tails⟩
        { slots := some (s.locals.map laneOf), way := none, room := 256 } [] [] 0
        (.call j (vs.map lit)) = some ⟨fd.ret, [], pushes vs ++ [.op (.call (base + j))]⟩ := by
      have small : (⟨P, base, ranks, true, tails⟩ : World).rank j < 256 := rank
      simp only [expr, literal typed, Option.bind_some, found, small, or_true, and_self, ↓reduceIte]
    have told := (follow linked fuel).expr (W := ⟨P, base, ranks, true, tails⟩) said rfl made s
      ⟨⟨rfl, .nil, by change (0 : Nat) ≤ 256; omega⟩, rfl, by change 0 + 256 ≤ 256; omega⟩
    have shift {g} (run : Walks ⟨base, fs⟩ (pushes vs ++ [.op (.call (base + j))]) s g) :
        Walks (p.program base) [.op (.call (base + j))]
          { s with stack := args.reverse ++ s.stack } g := by
      have := move (Walks.rest run (pushed _ vs s))
      rwa [← words] at this
    cases told with
    | limit may run hit =>
      refine ⟨_, .inr ⟨by rw [may]; rfl, hit⟩, fun few => ?_⟩
      exact enter (load.chain ((shift run).sticky _)) rfl few
    | fail run status wrote =>
      refine ⟨_, .inl ⟨status, wrote⟩, fun few => ?_⟩
      exact enter (load.chain ((shift run).sticky _)) rfl few
    | @done v t run left wrote =>
      have good := left.good
      have lanes' : t.locals.map laneOf = s.locals.map laneOf := left.here.frame.1
      have arity : args.length = fd.params.length := by simpa using congrArg List.length lanes
      have count : t.locals.length = fd.params.length + (spare fd.ret).length := by
        have := congrArg List.length lanes'
        simpa [s, arity] using this
      obtain ⟨u, last, st, dp, hist⟩ := Entries.finished (m := bare) (n := fd.params.length) good
        left.top (by
          intro x eq h
          change fd.ret = .bool at eq
          have := congrArg (fun l : List Nat => l[fd.params.length]?) lanes'
          rw [← arity] at h
          simpa [List.getElem?_map, h, eq, spare, s, ← arity, freshWord, laneOf] using this)
        (by intro eq; change fd.ret = .bool at eq; rw [count, eq]; simp [spare])
      obtain ⟨last, _⟩ := carriedRun (M := p.program base) last
      have lane : laneOf (word v) = tag fd.ret := goodLane good
      refine ⟨finish ⟨[], [word v], u.depth, u.history⟩ (.returned
          (shown v)), .inl ⟨?_, ?_⟩, fun few => ?_⟩
      · have zero : u.depth = 0 := dp.trans left.depth
        cases v <;> simp [Entries.Shows, finish, zero, shown]
      · intro e
        have := wrote e
        simpa [finish, hist, s, heard, KernelStack.stream] using this
      · refine enter (load.chain ((shift run).chain last)) ?_ few
        simp only [carried, st, lane, ↓reduceIte]
        exact returned good _ _
  · rcases Entries.loaded bare fd.params 0 args s lanes slots with ⟨us, stands, _⟩ | ⟨_, o, run, trap⟩
    · exact absurd ⟨us, stands⟩ none
    have ⟨run, quiet⟩ := carriedRun (M := p.program base) run
    refine ⟨o, trap, enter (run.sticky _) rfl ?_⟩
    have empty : ∀ e, stream e (heard o.events) = [] := fun e => by
      have := quiet e
      simpa [happened, s, heard, KernelStack.stream] using this
    unfold Fitting
    rw [Speak.sides, empty, empty]
    decide

/-- Each successful path through this body must leave the loop. A failed
    expression already stops execution. In particular a continue is no exit. -/
private def oneTurn : Talk → Bool
  | .leave again => !again
  | .give _ => true
  | .bind _ rest | .act _ rest | .set _ _ rest | .print _ _ _ rest => oneTurn rest
  | .fork _ a b => oneTurn a && oneTurn b
  | _ => false

private def Stops : End → Prop
  | .leave false _ | .give _ => True
  | _ => False

private theorem nextOk {x : Said α} {f : α → Said β} {v w}
    (h : andThen x f = some (.ok v, w)) : ∃ a u, f a = some (.ok v, u) := by
  rcases KernelStack.split h with ⟨_, _, _, bad⟩ | ⟨a, _, u, _, ok⟩
  · contradiction
  · exact ⟨a, u, ok⟩

/-- An independent fact about the source evaluator, with arbitrary fuel,
    environment, program and output. It does not assume the loop terminates. -/
private theorem oneTurnStops {P : List TalkFun} {n ρ body e w}
    (bound : oneTurn body = true) (run : sayBody P n ρ body = some (.ok e, w)) :
    Stops e := by
  induction n generalizing ρ body w with
  | zero => simp [sayBody] at run
  | succ n ih =>
    cases body <;> simp [oneTurn] at bound
    case leave again =>
      subst again
      simp only [sayBody, tell] at run
      cases run
      exact True.intro
    case give =>
      simp only [sayBody] at run
      obtain ⟨v, _, h⟩ := nextOk run
      cases h
      exact True.intro
    case fork =>
      simp only [sayBody] at run
      obtain ⟨v, _, h⟩ := nextOk run
      rcases KernelStack.chose h with ⟨_, yes⟩ | ⟨_, no⟩
      · exact ih (ρ := _) (body := _) (w := _) bound.1 yes
      · exact ih (ρ := _) (body := _) (w := _) bound.2 no
    case bind =>
      simp only [sayBody] at run
      obtain ⟨_, _, h⟩ := nextOk run
      exact ih (ρ := _) (body := _) (w := _) bound h
    case act =>
      simp only [sayBody] at run
      obtain ⟨_, _, h⟩ := nextOk run
      exact ih (ρ := _) (body := _) (w := _) bound h
    case set =>
      simp only [sayBody] at run
      obtain ⟨_, _, h⟩ := nextOk run
      split at h
      · exact ih (ρ := _) (body := _) (w := _) bound h
      · contradiction
    case print =>
      simp only [sayBody] at run
      obtain ⟨_, _, h⟩ := nextOk run
      obtain ⟨_, _, h⟩ := nextOk h
      exact ih (ρ := _) (body := _) (w := _) bound h

private theorem stopSettles {P : List TalkFun} {ρ body T}
    (bound : oneTurn body = true) (runs : Settles (fun n => sayBody P n ρ body) T) :
    Settles (fun n => sayBody P n ρ body) (fun e => T e ∧ Stops e) := by
  obtain ⟨r, w, good, k, run⟩ := runs
  refine ⟨r, w, ?_, k, run⟩
  rintro e rfl
  exact ⟨good e rfl, oneTurnStops bound (run k (Nat.le_refl _))⟩

/-- The guarded variable, the assigned variable and the increment's operand
    are the same innermost binding. No other statement can change it. -/
private def counter : Expr → Talk → Bool
  | .cmp .lt (.var 0) (.intLit y), .set 0 (.arith .add (.var 0) (.intLit d)) .close =>
    fitting y && d == 1
  | _, _ => false

private theorem counterShape {c body} (yes : counter c body = true) :
    ∃ y, c = .cmp .lt (.var 0) (.intLit y) ∧
      body = .set 0 (.arith .add (.var 0) (.intLit 1)) .close ∧ fitting y = true := by
  unfold counter at yes
  split at yes
  · simp only [Bool.and_eq_true, beq_iff_eq] at yes
    obtain ⟨fitsY, rfl⟩ := yes
    exact ⟨_, rfl, rfl, fitsY⟩
  · contradiction

/-- Only one-turn or increasing-counter uncounted loops, and no assignment to
    the bindings `held`, which a `for` has for its limit and next number. -/
def steady (held : List Nat) : Talk → Bool
  | .done _ | .close | .leave _ | .give _ => true
  | .fork _ a b => steady held a && steady held b
  | .bind _ rest | .act _ rest | .print _ _ _ rest => steady (held.map (· + 1)) rest
  | .set j _ rest => !held.contains j && steady held rest
  | .when _ a b rest => steady held a && steady held b && steady (held.map (· + 1)) rest
  | .count _ _ body rest =>
    steady (1 :: 2 :: held.map (· + 3)) body && steady (held.map (· + 2)) rest
  | .loop c body rest => (oneTurn body || counter c body) && steady held body && steady held rest
  | .turn .. => false

/-- The bindings of a block after some statements: new values of the same types, and
    those of `held` are the old ones. -/
private def Moved (Γ : Context) (held : List Nat) (ρ ρ' : Env) : Prop :=
  ∃ more σ, ρ' = more ++ σ ∧ Speak.Typed Γ σ ∧ ∀ j ∈ held, σ[j]? = ρ[j]?

private def Ended (Γ : Context) (held : List Nat) (ρ : Env) (inside : Bool) (home : Ty)
    (value : Bool) (ty : Option Ty) : End → Prop
  | .value v => value = true ∧ ∃ ty', ty = some ty' ∧ Good ty' v
  | .past ρ' => value = false ∧ Moved Γ held ρ ρ'
  | .leave _ ρ' => inside = true ∧ Moved Γ held ρ ρ'
  | .give v => Good home v

private theorem Moved.under {Γ held ρ ρ' p x}
    (h : Moved (p :: Γ) (held.map (· + 1)) (x :: ρ) ρ') : Moved Γ held ρ ρ' := by
  obtain ⟨more, σ, rfl, typed, same⟩ := h
  cases typed with
  | @cons _ v _ vs _ rest =>
    exact ⟨more ++ [v], vs, by simp, rest, fun j m => same (j + 1) (List.mem_map.mpr ⟨j, m, rfl⟩)⟩

private theorem Moved.from {Γ held ρ σ ρ'} (same : ∀ j ∈ held, σ[j]? = ρ[j]?)
    (h : Moved Γ held σ ρ') : Moved Γ held ρ ρ' := by
  obtain ⟨more, τ, eq, typed, kept⟩ := h
  exact ⟨more, τ, eq, typed, fun j m => (kept j m).trans (same j m)⟩

section
variable {Γ Γ' : Context} {held held' : List Nat} {ρ ρ' : Env} {inside value : Bool} {home : Ty}
  {ty ty' : Option Ty} {e : End}

private theorem Ended.maps (move : ∀ σ, Moved Γ held ρ σ → Moved Γ' held' ρ' σ)
    (h : Ended Γ held ρ inside home value ty e) : Ended Γ' held' ρ' inside home value ty e := by
  match e, h with
  | .value _, h | .give _, h => exact h
  | .past _, h | .leave .., h => exact ⟨h.1, move _ h.2⟩

private theorem Ended.meets (fits : ∀ t, ty = some t → ty' = some t)
    (h : Ended Γ held ρ inside home value ty e) : Ended Γ held ρ inside home value ty' e := by
  match e, h with
  | .value _, ⟨a, t, b, c⟩ => exact ⟨a, t, fits t b, c⟩
  | .past _, h | .leave .., h | .give _, h => exact h
end

private theorem setTyped {Γ : Context} {ρ : Env} {p : Nat × Ty} {v : Val} (typed : Speak.Typed Γ ρ)
    (good : Good p.2 v) : ∀ {j : Nat}, Γ[j]? = some p → j < ρ.length ∧ Speak.Typed Γ (ρ.set j v) := by
  induction typed with
  | nil => simp
  | cons one rest ih =>
    intro j found
    cases j with
    | zero => cases found; exact ⟨by simp, .cons good rest⟩
    | succ j =>
      obtain ⟨short, typed⟩ := ih found
      exact ⟨by simpa using short, .cons one typed⟩

/-- The turns of a `for`: the next number comes closer to the limit. -/
private theorem turnEnds {P : List TalkFun} {body rest : Talk} {Γ : Context} {held : List Nat}
    {inside value : Bool} {home : Ty} {ty tyBody : Option Ty} {i j c : Nat}
    (one : ∀ {ρ}, Speak.Typed ((i, .int) :: (j, .int) :: (c, .int) :: Γ) ρ →
      Settles (fun n => sayBody P n ρ body) (Ended ((i, .int) :: (j, .int) :: (c, .int) :: Γ)
        (1 :: 2 :: held.map (· + 3)) ρ true home false tyBody))
    (last : ∀ {ρ}, Speak.Typed ((j, .int) :: (c, .int) :: Γ) ρ →
      Settles (fun n => sayBody P n ρ rest) (Ended ((j, .int) :: (c, .int) :: Γ)
        (held.map (· + 2)) ρ inside home value ty)) :
    ∀ (m : Nat) (x y : Int) (tail : Env), (y - x).toNat ≤ m → fits x → fits y → Speak.Typed Γ tail →
      Settles (fun n => sayBody P n (.i y :: .i x :: tail) (.turn body rest))
        (Ended Γ held tail inside home value ty) := by
  have after : ∀ (x y : Int) (tail : Env), fits x → fits y → Speak.Typed Γ tail →
      Settles (fun n => sayBody P n (.i y :: .i x :: tail) rest)
        (Ended Γ held tail inside home value ty) := by
    intro x y tail hx hy typed
    refine (last (.cons (a := (j, .int)) (b := .i y) hy (.cons (a := (c, .int)) (b := .i x) hx typed))).weaken fun _ h => h.maps fun σ m => ?_
    refine (Moved.under (x := .i x) (p := (c, .int)) (Moved.under (x := .i y) (p := (j, .int)) ?_))
    simpa [List.map_map, Function.comp_def, Nat.add_assoc] using m
  intro m
  induction m with
  | zero =>
    intro x y tail small hx hy typed
    refine .later ?_
    have no : ¬x < y := by omega
    simp only [sayBody, no, ↓reduceIte]
    exact after x y tail hx hy typed
  | succ m ih =>
    intro x y tail small hx hy typed
    refine .later ?_
    simp only [sayBody]
    by_cases lt : x < y
    case neg => simp only [lt, ↓reduceIte]; exact after x y tail hx hy typed
    simp only [lt, ↓reduceIte]
    have next : fits (x + 1) := by
      have := hx.1; have := hy.2
      exact ⟨by omega, by omega⟩
    refine .next (one (.cons (b := .i x) hx (.cons (b := .i y) hy (.cons (b := .i (x + 1)) next typed)))) fun e ended => ?_
    have moved : ∀ ρ', Moved ((i, .int) :: (j, .int) :: (c, .int) :: Γ)
        (1 :: 2 :: held.map (· + 3)) (.i x :: .i y :: .i (x + 1) :: tail) ρ' →
        ∃ tail', outer (List.length (.i y :: .i x :: tail : Env)) ρ' = .i y :: .i (x + 1) :: tail' ∧
          Speak.Typed Γ tail' ∧ ∀ j ∈ held, tail'[j]? = tail[j]? := by
      rintro ρ' ⟨more, σ, rfl, typed', same⟩
      cases typed' with
      | @cons _ v0 _ _ _ typed' => cases typed' with
        | @cons _ v1 _ _ _ typed' => cases typed' with
          | @cons _ v2 _ tail' _ typed' =>
            have a := same 1 (by simp)
            have b := same 2 (by simp)
            simp only [List.getElem?_cons_succ, List.getElem?_cons_zero, Option.some.injEq] at a b
            subst a b
            refine ⟨tail', ?_, typed', fun j m => ?_⟩
            · have long : (.i y :: .i x :: tail : Env).length = (.i y :: .i (x + 1) :: tail' : Env).length := by
                simp only [List.length_cons, ← lengths typed, ← lengths typed']
              rw [long, show more ++ v0 :: .i y :: .i (x + 1) :: tail' =
                (more ++ [v0]) ++ (.i y :: .i (x + 1) :: tail') by simp, same_outer]
            · simpa using same (j + 3) (by simp only [List.mem_cons, List.mem_map]
                                           exact .inr (.inr ⟨j, m, rfl⟩))
    have onward : ∀ ρ', Moved ((i, .int) :: (j, .int) :: (c, .int) :: Γ)
        (1 :: 2 :: held.map (· + 3)) (.i x :: .i y :: .i (x + 1) :: tail) ρ' → Settles (fun n =>
        nowEnv (outer (List.length (.i y :: .i x :: tail : Env)) ρ') fun ρ =>
          sayBody P n ρ (.turn body rest)) (Ended Γ held tail inside home value ty) := by
      intro ρ' m'
      obtain ⟨tail', eq, typed', same⟩ := moved ρ' m'
      simp only [eq, nowEnv_eq]
      exact (ih (x + 1) y tail' (by omega) next hy typed').weaken fun _ h =>
        h.maps fun _ => Moved.from same
    match e, ended with
    | .value _, ⟨no, _⟩ => contradiction
    | .past ρ', ⟨_, m'⟩ | .leave true ρ', ⟨_, m'⟩ => exact onward ρ' m'
    | .give v, good => exact .value good
    | .leave false ρ', ⟨_, m'⟩ =>
      obtain ⟨tail', eq, typed', same⟩ := moved ρ' m'
      simp only [turned, eq]
      exact (after (x + 1) y tail' next hy typed').weaken fun _ h => h.maps fun _ => Moved.from same

/-- Each true test permits the checked increment and strictly decreases
    the remaining distance. No bound on the evaluator fuel is assumed. -/
private theorem counterTurns {P : List TalkFun} {rest : Talk} {Γ : Context} {held : List Nat}
    {inside value : Bool} {home : Ty} {ty : Option Ty} {slot : Nat} {tail : Env} {y : Int}
    (hy : fits y) (free : 0 ∉ held) (typed : Speak.Typed Γ tail)
    (last : ∀ {ρ}, Speak.Typed ((slot, .int) :: Γ) ρ →
      Settles (fun n => sayBody P n ρ rest) (Ended ((slot, .int) :: Γ) held ρ inside home value ty)) :
    ∀ (m : Nat) (x : Int), (y - x).toNat = m → fits x →
      Settles (fun n => sayBody P n (.i x :: tail)
        (.loop (.cmp .lt (.var 0) (.intLit y))
          (.set 0 (.arith .add (.var 0) (.intLit 1)) .close) rest))
        (Ended ((slot, .int) :: Γ) held (.i x :: tail) inside home value ty) := by
  intro m
  induction m using Nat.strongRecOn with
  | ind m ih =>
    intro x measure hx
    refine .later ?_
    simp only [sayBody]
    have test : Settles (fun n => say P n (.i x :: tail) (.cmp .lt (.var 0) (.intLit y)))
        (fun v => v = .b (decide (x < y))) := by
      refine ⟨.ok (.b (decide (x < y))), [], fun _ eq => (Except.ok.inj eq).symm, 2, ?_⟩
      intro n enough
      obtain ⟨k, rfl⟩ : ∃ k, n = k + 2 := ⟨n - 2, by omega⟩
      simp [say, hy, andThen, tell, sayCmp, evalCmp]
    refine .next test ?_
    rintro _ rfl
    by_cases lt : x < y
    case neg =>
      simp only [decide_eq_false lt, onBool]
      exact last (.cons (b := .i x) hx typed)
    simp only [decide_eq_true lt, onBool]
    have next : fits (x + 1) := by
      have := hx.1
      have := hy.2
      exact ⟨by omega, by omega⟩
    have add : arith .add x 1 = .ok (.i (x + 1)) := by
      simp [arith, CheckedArith.binary, CheckedArith.checked, ofHost,
        Int.not_lt.mpr next.1, Int.not_lt.mpr next.2]
    have step : Settles (fun n => sayBody P n (.i x :: tail)
        (.set 0 (.arith .add (.var 0) (.intLit 1)) .close))
        (fun e => e = .past (.i (x + 1) :: tail)) := by
      refine ⟨.ok (.past (.i (x + 1) :: tail)), [], fun _ eq => (Except.ok.inj eq).symm, 3, ?_⟩
      intro n enough
      obtain ⟨k, rfl⟩ : ∃ k, n = k + 3 := ⟨n - 3, by omega⟩
      have one : fits 1 := by unfold fits; decide
      simp [sayBody, say, hx, one, andThen, tell, sayArith, add]
    refine .next step ?_
    rintro _ rfl
    simp [turned, KernelStack.outer, nowEnv_eq]
    have smaller : (y - (x + 1)).toNat < m := by omega
    refine (ih _ smaller (x + 1) rfl next).weaken fun _ h => h.maps fun _ => Moved.from ?_
    intro j inHeld
    cases j with
    | zero => exact False.elim (free inHeld)
    | succ j => rfl

private theorem counterEnds {W : World} {S : Site} {c : Expr} {body rest : Talk}
    {Γ : Context} {held : List Nat} {ρ : Env} {i : Nat} {g : Piece Ty}
    {inside value : Bool} {home : Ty} {ty : Option Ty}
    (yes : counter c body = true) (made : expr W S [] Γ i c = some g)
    (calm : steady held body = true) (typed : Speak.Typed Γ ρ)
    (last : ∀ {σ}, Speak.Typed Γ σ →
      Settles (fun n => sayBody W.P n σ rest) (Ended Γ held σ inside home value ty)) :
    Settles (fun n => sayBody W.P n ρ (.loop c body rest)) (Ended Γ held ρ inside home value ty) := by
  obtain ⟨y, rfl, rfl, bound⟩ := counterShape yes
  have hy : fits y := by simpa [fitting, fits] using bound
  have free : 0 ∉ held := by
    simpa [steady, List.contains_eq_mem] using calm
  cases typed with
  | nil => simp [expr] at made
  | @cons p v _ tail good typed =>
    obtain ⟨slot, t⟩ := p
    cases t with
    | bool => simp [expr, bound] at made
    | int =>
      obtain ⟨x, rfl, hx⟩ := asInt good
      exact counterTurns hy free typed last _ x rfl hx

private theorem talkEnds {W : World} {S : Site} (ranked : W.ranks ≠ none) (below : Below W S.room) :
    ∀ (t : Talk) {value inside L Γ ρ i x held},
    L.over = none → talk W S L Γ i t = some x → endsWith value t = true → steady held t = true →
    (L.back.isSome = true → inside = true) → Speak.Typed Γ ρ →
    Settles (fun n => sayBody W.P n ρ t) (Ended Γ held ρ inside S.home.2 value x.ty)
  | .done e, value, inside, L, Γ, ρ, i, x, held, once, made, ends, calm, loop, typed => by
    refine .later ?_
    simp only [sayBody]
    simp only [talk, ended_plain once, Option.map_eq_some_iff] at made
    obtain ⟨x, made, rfl⟩ := made
    exact .next (exprSettles ranked below e made typed) fun v good =>
      .value ⟨ends, _, rfl, good⟩
  | .close, value, inside, L, Γ, ρ, i, x, held, once, made, ends, calm, loop, typed => by
    refine .later ?_
    simp only [sayBody]
    exact .value ⟨by simpa [endsWith] using ends, [], ρ, rfl, typed, fun _ _ => rfl⟩
  | .leave again, value, inside, L, Γ, ρ, i, x, held, once, made, ends, calm, loop, typed => by
    refine .later ?_
    simp only [sayBody]
    simp only [talk, Option.bind_eq_some_iff] at made
    obtain ⟨k, back, _⟩ := made
    exact .value ⟨loop (by rw [back]; rfl), [], ρ, rfl, typed, fun _ _ => rfl⟩
  | .give e, value, inside, L, Γ, ρ, i, x, held, once, made, ends, calm, loop, typed => by
    refine .later ?_
    simp only [sayBody]
    simp only [talk, ended_plain once, Option.bind_eq_some_iff] at made
    obtain ⟨x, mx, k, _, made⟩ := made
    split at made
    case isFalse => contradiction
    rename_i side
    exact .next (exprSettles ranked below e mx typed) fun v good => .value (side.2.1 ▸ good)
  | .fork c a b, value, inside, L, Γ, ρ, i, x, held, once, made, ends, calm, loop, typed => by
    refine .later ?_
    simp only [sayBody]
    simp only [talk, Option.bind_eq_some_iff] at made
    obtain ⟨g, mg, x, mx, y, my, ty, joint, made⟩ := made
    split at made
    case isFalse => contradiction
    rename_i side
    cases made
    simp only [endsWith, steady, Bool.and_eq_true] at ends calm
    have loop' : (L.deeper 1).back.isSome = true → inside = true := by
      simpa [Labels.deeper] using loop
    refine .next (exprSettles ranked below c mg typed) fun v good => ?_
    exact .test (side ▸ good)
      ((talkEnds ranked below a (Labels.deeper_plain once 1) mx ends.1 calm.1 loop' typed).weaken fun _ => .meets fun _ => (meets joint).1)
      ((talkEnds ranked below b (Labels.deeper_plain once 1) my ends.2 calm.2 loop' typed).weaken fun _ => .meets fun _ => (meets joint).2)
  | .bind e rest, value, inside, L, Γ, ρ, i, x, held, once, made, ends, calm, loop, typed
  | .act e rest, value, inside, L, Γ, ρ, i, x, held, once, made, ends, calm, loop, typed => by
    refine .later ?_
    simp only [sayBody]
    simp only [talk, Option.bind_eq_some_iff] at made
    obtain ⟨x, mx, y, my, made⟩ := made
    split at made
    case isFalse => contradiction
    cases made
    exact .next (exprSettles ranked below e mx typed) fun v good =>
      (talkEnds ranked below rest once my ends calm loop (.cons (a := (_, x.ty)) good typed)).weaken
        fun _ h => h.maps fun _ => Moved.under
  | .set j e rest, value, inside, L, Γ, ρ, i, x, held, once, made, ends, calm, loop, typed => by
    refine .later ?_
    simp only [sayBody]
    simp only [talk, Option.bind_eq_some_iff] at made
    obtain ⟨x, mx, p, found, y, my, made⟩ := made
    split at made
    case isFalse => contradiction
    rename_i side
    cases made
    simp only [steady, Bool.and_eq_true, Bool.not_eq_true', List.contains_eq_mem,
      decide_eq_false_iff_not] at calm
    refine .next (exprSettles ranked below e mx typed) fun v good => ?_
    obtain ⟨short, typed'⟩ := setTyped typed (side.2.1 ▸ good) found
    simp only [short, ↓reduceIte]
    refine (talkEnds ranked below rest once my ends calm.2 loop typed').weaken fun _ h =>
      h.maps fun _ => Moved.from fun k m => ?_
    exact List.getElem?_set_ne (fun eq => calm.1 (by rw [eq]; exact m))
  | .print err line message rest, value, inside, L, Γ, ρ, i, x, held, once, made, ends, calm, loop, typed => by
    refine .later ?_
    simp only [sayBody]
    simp only [talk, Option.bind_eq_some_iff] at made
    obtain ⟨x, mx, y, my, made⟩ := made
    split at made
    case isFalse => contradiction
    cases made
    exact .next (numbersSettle ranked below message.parts mx typed) fun bytes _ =>
      .next (.value (T := fun _ => True) trivial) fun _ _ =>
      (talkEnds ranked below rest once my ends calm loop
        (.cons (a := (_, .int)) (b := .i 0) KernelStack.zero typed)).weaken
        fun _ h => h.maps fun _ => Moved.under
  | .when c a b rest, value, inside, L, Γ, ρ, i, x, held, once, made, ends, calm, loop, typed => by
    refine .later ?_
    simp only [sayBody]
    simp only [talk, Option.bind_eq_some_iff] at made
    obtain ⟨g, mg, x, mx, y, my, z, mz, made⟩ := made
    split at made
    case isFalse => contradiction
    rename_i side
    cases made
    obtain ⟨bool, joint, _, left, right⟩ := side
    simp only [steady, Bool.and_eq_true] at calm
    have loop' : (L.deeper 1).back.isSome = true → inside = true := by
      simpa [Labels.deeper] using loop
    refine .next (.next (exprSettles ranked below c mg typed) fun v good =>
      .test (T := Ended Γ held ρ inside S.home.2 false (some .int)) (bool ▸ good)
        ((talkEnds ranked below a (Labels.deeper_plain once 1) mx left calm.1.1 loop' typed).weaken fun _ => .meets fun _ =>
          (meets joint).1)
        ((talkEnds ranked below b (Labels.deeper_plain once 1) my right calm.1.2 loop' typed).weaken fun _ => .meets fun _ =>
          (meets joint).2)) fun last ended => ?_
    match last, ended with
    | .value _, ⟨no, _⟩ => contradiction
    | .give v, good => exact .value good
    | .leave _ ρ', h => exact .value h
    | .past _, ⟨_, more, σ, rfl, typed', same⟩ =>
      have long : ρ.length = σ.length := (lengths typed).symm.trans (lengths typed')
      simp only [KernelStack.resume, long, same_outer]
      exact (talkEnds ranked below rest once mz ends calm.2 loop
        (.cons (a := (_, .int)) (b := .i 0) KernelStack.zero typed')).weaken
        fun _ h => h.maps fun _ m => .from same m.under
  | .count low high body rest, value, inside, L, Γ, ρ, i, x, held, once, made, ends, calm, loop, typed => by
    refine .later ?_
    simp only [sayBody]
    simp only [talk, Option.bind_eq_some_iff] at made
    obtain ⟨x, mx, y, my, z, mz, u, mu, made⟩ := made
    split at made
    case isFalse => contradiction
    rename_i side
    cases made
    simp only [steady, Bool.and_eq_true] at calm
    refine .next (exprSettles ranked below low mx typed) fun v good => ?_
    rw [side.2.1] at good
    obtain ⟨p, rfl, hp⟩ := asInt good
    refine .next (exprSettles ranked below high my (.cons (a := (_, .int)) hp typed)) fun v good => ?_
    rw [side.2.2.1] at good
    obtain ⟨q, rfl, hq⟩ := asInt good
    exact turnEnds (fun t => talkEnds ranked below body (L := L.inside)
        (Labels.deeper_plain once 2) mz side.2.2.2.2.2.2.2.2 calm.1 (fun _ => rfl) t)
      (fun t => talkEnds ranked below rest once mu ends calm.2 loop t) _ p q ρ (Nat.le_refl _) hp hq typed
  | .loop c body rest, value, inside, L, Γ, ρ, i, x, held, once, made, ends, calm, loop, typed => by
    simp only [talk, Option.bind_eq_some_iff] at made
    obtain ⟨g, mg, x, mx, y, my, made⟩ := made
    split at made
    case isFalse => contradiction
    rename_i side
    cases made
    simp only [steady, Bool.and_eq_true] at calm
    simp only [endsWith] at ends
    have kind := calm.1.1
    simp only [Bool.or_eq_true] at kind
    rcases kind with single | increasing
    case inr =>
      exact counterEnds increasing mg calm.1.2 typed
        (fun t => talkEnds ranked below rest (x := y) once my ends calm.2 loop t)
    refine .later ?_
    simp only [sayBody]
    refine .next (exprSettles ranked below c mg typed) fun v good => ?_
    -- Only y.ty survives in the enclosing loop's result. The recursive
    -- compilation witness is y itself, without the loop prefix.
    refine .test (side.2.1 ▸ good) ?_
      (talkEnds ranked below rest (x := y) once my ends calm.2 loop typed)
    refine .next (stopSettles single (talkEnds ranked below body (L := L.inside) (inside := true)
      (Labels.deeper_plain once 2) mx side.2.2 calm.1.2 (fun _ => rfl) typed)) fun e result => ?_
    obtain ⟨ended, stops⟩ := result
    match e, ended, stops with
    | .give _, good, _ => exact .value good
    | .leave false ρ', ⟨_, moved⟩, _ =>
      obtain ⟨more, σ, rfl, typed', same⟩ := moved
      have long : ρ.length = σ.length := (lengths typed).symm.trans (lengths typed')
      simp only [turned, long, same_outer]
      exact (talkEnds ranked below rest (x := y) once my ends calm.2 loop typed').weaken fun _ h =>
        h.maps fun _ => Moved.from same
    | .value _, _, h | .past _, _, h | .leave true _, _, h => exact False.elim h
  | .turn .., _, _, _, _, _, _, _, _, _, _, _, calm, _, _ => by simp [steady] at calm

private theorem steadyBelow {W : World} {M : CoreBytes.Program} {free : Prop}
    (linked : Speak.Linked W M free) (ranked : W.ranks ≠ none) (once : W.tails = [])
    (calm : W.P.all (steady [] ·.body) = true) : ∀ room, Below W room
  | 0 => fun _ _ _ _ no => absurd no (Nat.not_lt_zero _)
  | room + 1 => by
    intro f fd vs found low given
    obtain ⟨S, extra, _, same, compiled, _⟩ := linked.each f fd found
    simp only [Speak.framed, Option.map_eq_some_iff] at compiled
    obtain ⟨code, compiled, _⟩ := compiled
    simp only [core, once, List.contains_nil, Bool.false_eq_true, ↓reduceIte, inner,
      Option.bind_eq_some_iff] at compiled
    obtain ⟨pre, mpre, x, mx, post, mpost, compiled⟩ := compiled
    split at compiled
    case isFalse => contradiction
    rename_i side
    have less : Below W ({ S with slots := some ((fd.params ++ fd.ret :: extra).map tag) } :
        Site).room := by
      intro g gd ws at' lt aligned
      exact steadyBelow linked ranked once calm room g gd ws at' (by simp only at lt; omega) aligned
    have typed := paramsTyped given
    have quiet := List.all_eq_true.mp calm fd (List.mem_of_getElem? found)
    refine .next (demandsSettle ranked less _ mpre typed) fun _ _ => ?_
    refine .next (T := Good fd.ret) (.next (talkEnds ranked (S := { S with
        slots := some ((fd.params ++ fd.ret :: extra).map tag)
        home := (fd.params.length, fd.ret)
        held := (paramCtx fd.params).map Prod.fst }) less _ (inside := false) rfl mx side.2.2 quiet
        (by intro no; cases no) typed)
      fun last ended => ?_) fun v good => ?_
    · match last, ended with
      | .value v, ⟨_, _, one, good⟩ =>
        rcases side.1 with no | two
        · cases no.symm.trans one
        · cases two.symm.trans one
          exact .value good
      | .give v, good => exact .value good
      | .past _, ⟨no, _⟩ => contradiction
      | .leave .., ⟨no, _⟩ => contradiction
    · exact .next (demandsSettle ranked less _ mpost (.cons good typed)) fun _ _ => .value good

/-- Every call of function `j` with values of its types ends in the source. -/
def Ends (P : List TalkFun) (j : Nat) : Prop :=
  ∃ fd, P[j]? = some fd ∧ ∀ vs, Aligned Good fd.params vs →
    ∃ r w k, ∀ n ≥ k, say P n [] (.call j (vs.map lit)) = some (r, w)

private theorem literals (P : List TalkFun) {ts : List Ty} {vs : Env} (typed : Aligned Good ts vs) :
    ∀ n ≥ vs.length + 2, sayArgs P n [] (vs.map lit) = some (.ok vs, []) := by
  induction typed with
  | nil =>
    rintro (_|n) h
    · omega
    · rfl
  | @cons t v ts vs good _ ih =>
    rintro (_|_|n) h
    · omega
    · simp only [List.length_cons] at h; omega
    have rest := ih (n + 1) (by simp only [List.length_cons] at h; omega)
    have one : say P (n + 1) [] (lit v) = some (.ok v, []) := by
      cases v with
      | b => rfl
      | i x =>
        cases t
        · have fine : fits x := good
          simp [lit, say, fine, tell]
        · contradiction
    change andThen (say P (n + 1) [] (lit v)) (fun v =>
      andThen (sayArgs P (n + 1) [] (vs.map lit)) fun vs => tell (.ok (v :: vs))) = _
    rw [one, rest]
    rfl

theorem ends {raw : CoreBytes.Bytes} {P : List TalkFun} {S : List Nat} {ranks : List Nat} {j : Nat}
    (functions : covers raw P (some ranks) [] S = true) (calm : P.all (steady [] ·.body) = true)
    (low : decide (j < P.length ∧ ranks[j]?.getD 0 < 256) = true) : Ends P j := by
  obtain ⟨base, p, fs, _, linked, _⟩ := covered functions
  obtain ⟨short, small⟩ := of_decide_eq_true low
  have found : P[j]? = some P[j] := List.getElem?_eq_getElem short
  refine ⟨_, found, fun vs typed => ?_⟩
  obtain ⟨r, w, _, k, run⟩ := steadyBelow linked (by simp) rfl calm 256 j _ vs found small typed
  refine ⟨r, w, max k (vs.length + 2) + 1, ?_⟩
  rintro (_|n) h
  · omega
  have arity : vs.length = (P[j]).params.length := (lengths typed).symm
  have := run n (by omega)
  simp only [say, literals P typed n (by omega), andThen, List.nil_append, found, arity,
    ↓reduceIte, nowEnv_eq]
  simp only [answers] at this
  simp only [andThen] at this ⊢
  rw [this]
  rfl

#print axioms agrees
#print axioms ends

-- A `for` with an assignment and an early exit is steady. One that sets its own limit, which
-- no source text spells, is not.
example : steady [] (.count (.intLit 0) (.var 1) (.set 3 (.var 0)
    (.when (.boolLit true) (.leave false) .close .close)) (.done (.var 0))) = true := by decide
example : steady [] (.count (.intLit 0) (.var 1) (.set 1 (.var 0) .close) (.done (.var 0))) = false := by
  decide
example : steady [] (.loop (.var 0) (.set 1 (.intLit 9) (.leave false)) (.done (.var 1))) = true := by decide
example : steady [] (.loop (.var 0) (.fork (.var 0) (.give (.intLit 1)) (.leave false))
    (.done (.intLit 2))) = true := by decide
example : steady [] (.loop (.var 0) (.fork (.var 0) (.give (.intLit 1)) (.leave true))
    (.done (.intLit 2))) = false := by decide
example : steady [1] (.loop (.var 0) (.set 1 (.intLit 9) (.leave false)) .close) = false := by decide
example : steady [] (.loop (.cmp .lt (.var 0) (.intLit 57))
    (.set 0 (.arith .add (.var 0) (.intLit 1)) .close) (.done (.var 0))) = true := by decide
example : steady [] (.loop (.cmp .lt (.var 0) (.intLit 57))
    (.set 0 (.arith .add (.var 0) (.intLit 0)) .close) (.done (.var 0))) = false := by decide
example : steady [] (.loop (.cmp .lt (.var 0) (.intLit 57))
    (.set 1 (.arith .add (.var 0) (.intLit 1)) .close) (.done (.var 0))) = false := by decide
example : steady [0] (.loop (.cmp .lt (.var 0) (.intLit 57))
    (.set 0 (.arith .add (.var 0) (.intLit 1)) .close) (.done (.var 0))) = false := by decide
example : steady [] (.loop (.boolLit false) .close (.done (.var 0))) = false := by decide
end Bridge.Statements

namespace KernelStack
open Kernel0

/-- A source text in order: declarations of certified functions, and text about which
    nothing is said. -/
inductive Passage where
  | quoted (i : Nat) (text : Bytes)
  | other (text : Bytes)

def quotedOnes (passages : List Passage) : List Nat :=
  passages.filterMap fun
    | .quoted i _ => some i
    | .other _ => none

/-- The text, if each quoted part spells the function with this number and nothing else.
    The tokens are compared, as in `spells`. Each such function and its identity occur
    once, and all parts are whole lines. -/
def quotes (fuel : Nat) (moduleName : String) (labels : List Label) (P : List TalkFun)
    (before : Bytes) (passages : List Passage) : Option Bytes := do
  guard (dotted moduleName && labels.length == P.length)
  let own ← (quotedOnes passages).mapM fun i => labels[i]?
  let names := own.map Label.name
  guard (distinctNames names && distinctNames (own.map Label.id) && foreign names before)
  let decls := labels.zipWith (fun l fn =>
    (⟨l.id, l.name, [], []⟩, ⟨fn.params, fn.ret, .intLit 0, [], []⟩)) P
  let parts ← passages.mapM fun
    | .quoted i text => do
      guard (text.getLast? == some 10 && text.all fun c => c == 10 || (32 ≤ c && c < 127))
      let [] ← functionTokens moduleName decls fuel [(← labels[i]?, ← P[i]?)]
        (← lexed (text.map Char.ofNat)) | none
      return text
    | .other text => do
      guard (foreign names text)
      return text
  let source := before ++ (codes "module " ++ (codes moduleName ++ (codes ";\n" ++ parts.flatten)))
  -- A user declaration anywhere in the reconstructed source can disable a
  -- primitive. Do not rely on the graph to enumerate those declarations.
  let bound := printGlobals source
  guard ((quotedOnes passages).all fun i => P[i]?.any fun f => printsFree bound f.body)
  return source

private def looping : TalkFun :=
  ⟨[.int], .int, .bind (.intLit 0) (.count (.intLit 0) (.var 2)
    (.set 3 (.arith .add (.var 3) (.var 0)) .close) (.done (.var 2))), [], []⟩
private def lines (step : String) : Bytes :=
  codes ("@id(\"app.sum\")\nfn sum(n: i64) -> i64 {\n    let mut t = 0; // from 0\n" ++
    "    for i in 0..n { t " ++ step ++ " i; }\n    t\n}\n")
set_option maxRecDepth 8192 in
example : (quotes 4 "app" [⟨"app.sum", "sum", []⟩] [looping] []
    [.quoted 0 (lines "+="), .other (codes "\nfn half() -> f64\n")]).isSome = true := by decide +kernel
set_option maxRecDepth 8192 in
example : quotes 4 "app" [⟨"app.sum", "sum", []⟩] [looping] [] [.quoted 0 (lines "-=")] = none := by
  decide +kernel

private def lineVisible (prior later : String) : Bool :=
  (quotes 8 "app" [⟨"auto:app.main", "main", []⟩]
    [⟨[], .int, .print false true (.text [120]) (.done (.intLit 0)), [], []⟩] []
    [.other (codes prior), .quoted 0 (codes "fn main() -> i64 { println(\"x\"); 0 }\n"),
     .other (codes later)]).isSome

set_option maxRecDepth 8192 in
example : lineVisible "fn // split\n\tprintln(s: string) -> i64 { 0 }\n" "" = false ∧
    lineVisible "" "fn println(s: string) -> i64 { 0 }\n" = false ∧
    lineVisible "// fn println\nfn other(println: i64) -> i64 { println }\n"
      "fn print(s: string) -> i64 { string_len(\"fn println\") }\n" = true := by decide +kernel

-- Double quotes inside character literals must not hide a declaration.
set_option maxRecDepth 8192 in
example : lineVisible ""
    "fn a() -> char { '\"' }\nfn println(s: string) -> i64 { 0 }\nfn b() -> char { '\"' }\n" =
    false ∧
    lineVisible "" "fn a() -> char { '\"' }\nfn b() -> char { '\"' }\n" = true := by decide +kernel

example : printsFree ["print".toList] (.print false false (.text []) .close) = false ∧
    printsFree ["eprint".toList] (.print true false (.text []) .close) = false ∧
    printsFree ["eprintln".toList] (.print true true (.text []) .close) = false ∧
    printsFree ["string_format".toList]
      (.print true true (.join (.text []) (.format [])) .close) = false ∧
    printsFree ["string_from_i64".toList]
      (.print true true (.number (.intLit 1)) .close) = false := by decide

-- The certified lines match independently, but are inside a literal in
-- the complete source. A split declaration also competes for the same name.
private def counterEntry (pieces : List Passage) : Bool :=
  let body := Talk.bind (.intLit 1) (.set 0 (.intLit 3) (.done (.var 0)))
  (quotes 8 "m" [⟨"auto:m.main", "main", []⟩] [⟨[], .int, body, [], []⟩] [] pieces).isSome

private def counterLines : Passage :=
  .quoted 0 (codes "fn main() -> i64\n{\n    let mut n = 1;\n    n = 3;\n    n\n}\n")

set_option maxRecDepth 8192 in
example : counterEntry [counterLines] = true ∧
    counterEntry [.other (codes " fn main() -> i64 { let ignored = string_len(\"\n"),
      counterLines, .other (codes "\"); 7 }\n")] = false ∧
    counterEntry [.other (codes "fn other() -> i64 { string_len(\"\n"),
      counterLines, .other (codes "\") }\n")] = false ∧
    counterEntry [counterLines, .other (codes " fn\n"), .other (codes "// ignored\nmain() -> i64 { 7 }\n")]
      = false := by decide +kernel
end KernelStack
