/- Single exports of a scalar module that can have functions outside the
   profile. Append after Whole. Nothing here changes a theorem for files with
   one entry. The claim is `Computes`. -/
namespace CoreBytes.Codec

private def valueType (t : Nat) : Bool := lane t || t == 124 || t == 125

private def anySignature : Reader Sig := fun raw => do
  let 96 :: rest := raw | none
  let (params, rest) ← vector rest
  let (results, rest) ← vector rest
  guard (params.all valueType && results.all valueType && results.length ≤ 1)
  return ((params, results.head?), rest)

private def exportedFunction : Reader (Bytes × Nat) := fun raw => do
  let (field, 0 :: rest) ← vector raw | none
  let (index, rest) ← u32 rest
  return ((field, index), rest)

structure Parts where
  declared : List Sig
  bodies : List Bytes
  exports : List (Bytes × Nat)

/-- The defined functions and the exports of a file with exactly these sections:
    types, functions, the seven host imports, the depth global, function exports
    and code. A file with a memory, a table, a start function, an element, data
    or custom section is refused. The function bodies are not read here. -/
def scan (raw : Bytes) : Option Parts := do
  guard (raw.length ≤ 1048576 && raw.all (fun b => b < 256))
  let 0 :: 97 :: 115 :: 109 :: 1 :: 0 :: 0 :: 0 :: bs := raw | none
  let (types, bs) ← readSection 1 bs
  let (importsRaw, bs) ← readSection 2 bs
  let (indices, bs) ← readSection 3 bs
  let (globals, bs) ← readSection 6 bs
  let (exportsRaw, bs) ← readSection 7 bs
  let (code, []) ← readSection 10 bs | none
  let table ← complete (items anySignature) types
  guard (table.take 3 == [([126, 126], some 126), ([126], some 126), ([127], none)])
  let fields ← complete (items importSpec) importsRaw
  guard (fields == imports)
  guard (globals == [1, 127, 1, 65, 0, 11])
  let ids ← complete (items u32) indices
  let declared ← ids.mapM fun i => table[i]?
  let bodies ← complete (items vector) code
  guard (bodies.length == declared.length)
  let exports ← complete (items exportedFunction) exportsRaw
  guard ((exports.map Prod.fst).eraseDups.length == exports.length)
  guard (exports.all fun e => e.2 < 7 + declared.length)
  return ⟨declared, bodies, exports⟩

/-- A body that the decoder of the profile does not read becomes an instruction
    without a step. A run that reaches it has no outcome. -/
def load (sig : Sig) (body : Bytes) : Func :=
  match sig.2, readBody body with
  | some ret, some (locals, code) => ⟨sig.1, ret, locals, code⟩
  | _, _ => ⟨sig.1, 0, [], [.simple 1]⟩

def Parts.image (p : Parts) : Image := ⟨(p.declared.zip p.bodies).map fun x => load x.1 x.2, 0⟩

private def settle : Flow → Option Observation
  | .stop o => some o
  | .next s =>
    match s.stack with
    | [.i64 v] => some (finish s (.returned v.toInt))
    | [.i32 v] => some (finish s (.returned v.toInt))
    | _ => none

/-- The host calls the export `name` of the file with these machine words. -/
def callExport (raw name : Bytes) (fuel : Nat) (args : List Word) (depth : BitVec 32) :
    Option Observation := do
  let p ← scan raw
  let index ← p.exports.lookup name
  let flow ← execute p.image fuel [.call index] ⟨[], args.reverse, depth, []⟩
  settle flow

/-- Every call, also in a branch that is not taken, is a host import or a member
    of `S`. -/
def closed (S : List Nat) : Nat → List Op → Bool
  | 0, _ => false
  | _+1, [] => true
  | k+1, op :: rest =>
    (match op with
      | .call i => i < 7 || S.contains (i - 7)
      | .branch _ yes no => closed S k yes && closed S k no
      | _ => true) && closed S k rest

private theorem agree {S : List Nat} {a b : Image}
    (same : ∀ i ∈ S, ∃ f, a.funcs[i]? = some f ∧ b.funcs[i]? = some f ∧
      ∃ k, closed S k f.code = true) :
    ∀ (n k : Nat) (ops : List Op) (s : State), closed S k ops = true →
      execute a n ops s = execute b n ops s := by
  intro n
  induction n with
  | zero => intros; rfl
  | succ n ih =>
    intro k ops s h
    simp only [execute]
    generalize some (Flow.next s) = x
    induction ops generalizing k x with
    | nil => rfl
    | cons op rest more =>
      cases k with
      | zero => contradiction
      | succ k =>
        simp only [closed, Bool.and_eq_true] at h
        obtain ⟨now, later⟩ := h
        have one : advance a (execute a n) x op = advance b (execute b n) x op := by
          cases x with
          | none => rfl
          | some flow =>
            cases flow with
            | stop _ => rfl
            | next s =>
              cases op <;> try rfl
              case call i =>
                simp only [advance, step, invoke]
                by_cases low : i < 7
                · by_cases six : i < 6
                  · simp [six]
                  · have : i = 6 := by omega
                    subst i
                    rfl
                · simp only [low, decide_false, Bool.false_or, List.contains_iff_mem] at now
                  obtain ⟨f, fa, fb, j, inner⟩ := same _ now
                  have run := fun t => ih j f.code t inner
                  simp only [fa, fb, Option.bind_eq_bind, Option.bind_some, run]
              case branch ty yes no =>
                simp only [Bool.and_eq_true] at now
                simp only [advance, step, branch]
                split <;> try rfl
                rename_i test _ _
                have pick : closed S k (if test == 0 then no else yes) = true := by
                  split
                  · exact now.2
                  · exact now.1
                simp only [ih k _ _ pick]
        simp only [List.foldl_cons, one]
        exact more k later _

end CoreBytes.Codec

namespace Bridge.Entries
open Kernel0 KernelStack CoreBytes CoreBytes.Codec

/-- On the edge to the host a Boolean must be 0 or 1. -/
def boundary (t : Ty) (i : Nat) : List Op :=
  match t with
  | .int => []
  | .bool => [.get i, .c32 1, .simple 75, .branch none [.simple 0] []]

def loads : Nat → List Ty → List Op
  | _, [] => []
  | i, t :: ts => boundary t i ++ (.get i :: loads (i+1) ts)

private def spare : Ty → List Ty
  | .int => []
  | .bool => [.bool]

private def after (n : Nat) : Ty → List Op
  | .int => []
  | .bool => .setLocal n :: (boundary .bool n ++ [.get n])

/-- The function that the host sees for function `j`: reset the depth, check and
    load the arguments, call, check the result. -/
def wrapper (fd : Fun) (j : Nat) : Func :=
  ⟨fd.params.map tag, tag fd.ret, (spare fd.ret).map tag,
    .c32 0 :: .globalSet :: (loads 0 fd.params ++
      ([.call (7+j)] ++ after fd.params.length fd.ret))⟩

private def writes (p : Parts) (i fuel : Nat) (f : Func) : Bool :=
  p.declared[i]? == some (sigOf f) && (writeBody fuel f).isSome &&
    p.bodies[i]? == writeBody fuel f

/-- The functions `S` of the table are the defined functions with the same numbers
    in the file, and they call each other and the host only. The other members of
    the table stand for functions about which nothing is said. -/
def certifies (raw : CoreBytes.Bytes) (fuel : Nat) (P : Prog) (S : List Nat) : Bool :=
  match scan raw with
  | none => false
  | some p => P.all (accepts P) && S.all fun i =>
    match P[i]? with
    | none => false
    | some fd =>
      let f := Build.function P fd
      writes p i fuel f && closed S fuel f.code

/-- The export `name` is the wrapper of function `j`. -/
def offers (raw : CoreBytes.Bytes) (fuel : Nat) (P : Prog) (S : List Nat)
    (name : CoreBytes.Bytes) (j : Nat) : Bool :=
  match scan raw, P[j]? with
  | some p, some fd => S.contains j &&
    match p.exports.lookup name with
    | none => false
    | some index => decide (7 ≤ index) && writes p (index - 7) fuel (wrapper fd j)
  | _, _ => false

def Shows (r : Result) (o : Observation) : Prop :=
  match r with
  | .ok (.i x) => o.status = .returned x ∧ o.depth = 0
  | .ok (.b b) => o.status = .returned (if b then 1 else 0) ∧ o.depth = 0
  | .error c => o.status = stopped c

/-- The machine words of an argument list. -/
def Stands (ts : List Ty) (vs : Env) (args : List Word) : Prop :=
  args = vs.map word ∧ Aligned Good ts vs

/-- What the call `j(args)` shows. Either the words are source values, and the
    outcome is that of the source call, or a word for a Boolean is neither 0 nor 1,
    and the run traps. -/
def Answer (P : Prog) (j : Nat) (fd : Fun) (args : List Word) (o : Observation) : Prop :=
  (∃ vs r, Stands fd.params vs args ∧ Eval P [] (.call j (vs.map lit)) r ∧
    Reaches P (.call j (vs.map lit)) r ∧ Shows r o) ∨
  ((¬∃ vs, Stands fd.params vs args) ∧ o.status = .trap)

/-- For every list of machine words of the declared types and every depth that an
    earlier run left behind, the call of the export ends with that answer. -/
def Computes (raw name : CoreBytes.Bytes) (P : Prog) (j : Nat) : Prop :=
  ∃ fd, P[j]? = some fd ∧ ∀ args : List Word, args.map laneOf = fd.params.map tag →
    ∃ o, Answer P j fd args o ∧
      ∃ k, ∀ n ≥ k, ∀ d, callExport raw name n args d = some o

private theorem decoded {p : Parts} {i fuel : Nat} {f : Func} (h : writes p i fuel f = true) :
    p.image.funcs[i]? = some f := by
  simp only [writes, Bool.and_eq_true, beq_iff_eq] at h
  obtain ⟨⟨sig, some⟩, body⟩ := h
  obtain ⟨b, wrote⟩ := Option.isSome_iff_exists.mp some
  have read := (framed wrote).2
  rw [wrote] at body
  have pair : (p.declared.zip p.bodies)[i]? = Option.some (sigOf f, b) :=
    List.getElem?_zip_eq_some.mpr ⟨sig, body⟩
  simp [Parts.image, List.getElem?_map, pair, load, sigOf, read]

private theorem guarded (m : Image) (s : State) {i : Nat} {x : BitVec 32}
    (read : s.locals[i]? = some (.i32 x)) :
    Runs m (boundary .bool i) s
      (if x.toNat > 1 then .stop (finish s .trap) else .next s) := by
  refine ⟨2, fun n hn => ?_⟩
  obtain ⟨k, rfl⟩ : ∃ k, n = k + 2 := ⟨n-2, by omega⟩
  by_cases h : x.toNat > 1 <;>
    simp [boundary, CoreBytes.execute, CoreBytes.advance, step, read, scalar, branch, h, finish, guard]

private theorem got (m : Image) (s : State) {i : Nat} {w : Word}
    (read : s.locals[i]? = some w) :
    Runs m [.get i] s (.next {s with stack := w :: s.stack}) := by
  refine ⟨1, ?_⟩
  rintro (_|n) h
  · omega
  simp [CoreBytes.execute, CoreBytes.advance, step, read]

private theorem nothing (m : Image) (s : State) : Runs m [] s (.next s) := by
  refine ⟨1, ?_⟩
  rintro (_|n) h
  · omega
  rfl

private theorem boolWord {x : BitVec 32} (small : ¬x.toNat > 1) :
    ∃ b, word (.b b) = .i32 x := by
  have : x.toNat = 0 ∨ x.toNat = 1 := by omega
  rcases this with h | h
  · exact ⟨false, by simp [word]; exact (BitVec.eq_of_toNat_eq (by simpa using h)).symm⟩
  · exact ⟨true, by simp [word]; exact (BitVec.eq_of_toNat_eq (by simpa using h)).symm⟩

private theorem loaded (m : Image) (ts : List Ty) (i : Nat) (ws : List Word) (s : State)
    (lanes : ws.map laneOf = ts.map tag)
    (slots : ∀ k w, ws[k]? = some w → s.locals[i + k]? = some w) :
    (∃ vs, Stands ts vs ws ∧
      Runs m (loads i ts) s (.next {s with stack := ws.reverse ++ s.stack})) ∨
    ((¬∃ vs, Stands ts vs ws) ∧ ∃ o, Runs m (loads i ts) s (.stop o) ∧ o.status = .trap) := by
  induction ts generalizing i ws s with
  | nil =>
    cases ws with
    | nil => exact .inl ⟨[], ⟨rfl, .nil⟩, nothing m s⟩
    | cons => contradiction
  | cons t ts ih =>
    cases ws with
    | nil => contradiction
    | cons w ws =>
      simp only [List.map_cons, List.cons.injEq] at lanes
      have here : s.locals[i]? = some w := slots 0 w rfl
      have rest := ih (i+1) ws {s with stack := w :: s.stack} lanes.2 (by
        intro k v h
        have := slots (k+1) v h
        rwa [show i + (k+1) = i + 1 + k by omega] at this)
      have proceed (edge : Runs m (boundary t i) s (.next s))
          (typed : ∃ v, word v = w ∧ Good t v) :
          (∃ vs, Stands (t::ts) vs (w::ws) ∧
            Runs m (loads i (t::ts)) s (.next {s with stack := (w::ws).reverse ++ s.stack})) ∨
          ((¬∃ vs, Stands (t::ts) vs (w::ws)) ∧
            ∃ o, Runs m (loads i (t::ts)) s (.stop o) ∧ o.status = .trap) := by
        obtain ⟨v, same, good⟩ := typed
        rcases rest with ⟨vs, ⟨eq, all⟩, run⟩ | ⟨none, o, run, trap⟩
        · refine .inl ⟨v :: vs, ⟨by rw [List.map_cons, same, eq], .cons good all⟩, ?_⟩
          have whole := edge.chain ((got m s here).chain run)
          simpa [loads] using whole
        · refine .inr ⟨?_, o, edge.chain ((got m s here).chain run), trap⟩
          rintro ⟨us, eq, all⟩
          cases all with
          | cons _ tail => exact none ⟨_, (List.cons.inj eq).2, tail⟩
      cases t with
      | int =>
        cases w with
        | i32 => simp [laneOf, tag] at lanes
        | i64 x => exact proceed (nothing m s) ⟨_, wordOf x, inRange x⟩
      | bool =>
        cases w with
        | i64 => simp [laneOf, tag] at lanes
        | i32 x =>
          have edge := guarded m s here
          by_cases large : x.toNat > 1
          · rw [ite_eq_left large] at edge
            refine .inr ⟨?_, _, edge.sticky _, rfl⟩
            rintro ⟨us, eq, all⟩
            cases all with
            | @cons _ v _ _ good _ =>
              have head := (List.cons.inj eq).1
              cases v with
              | i => contradiction
              | b b => cases b <;> simp [word] at head <;> subst x <;> contradiction
          · rw [ite_eq_right large] at edge
            obtain ⟨b, eq⟩ := boolWord large
            exact proceed edge ⟨_, eq, trivial⟩

-- The callee is reached from the simulation of `f(x0, x1, ..)`, whose arguments
-- are plain reads, by removing those reads again.
private def vars : Nat → List Ty → List Expr
  | _, [] => []
  | i, _ :: ts => .var i :: vars (i+1) ts

private def gets : Nat → List Ty → List Op
  | _, [] => []
  | i, _ :: ts => .get i :: gets (i+1) ts

private theorem packed {P : Prog} {slots : Slots} {Γ : Context} (ts : List Ty) (i : Nat)
    (ctx : ∀ k t, ts[k]? = some t → Γ[i + k]? = some (i + k, t)) :
    Pack P slots Γ (vars i ts) ts (gets i ts) := by
  induction ts generalizing i with
  | nil => exact .nil
  | cons t ts ih =>
    refine .cons (l := [.get i]) (.read (ctx 0 t rfl)) (ih (i+1) ?_)
    intro k u h
    have := ctx (k+1) u h
    rwa [show i + (k+1) = i + 1 + k by omega] at this

private theorem readArgs {P : Prog} {ρ : Env} (ts : List Ty) (i : Nat) (vs : Env)
    (size : vs.length = ts.length) (env : ∀ k v, vs[k]? = some v → ρ[i + k]? = some v) :
    Args P ρ (vars i ts) (.ok vs) := by
  induction ts generalizing i vs with
  | nil =>
    cases vs with
    | nil => exact .nil
    | cons => simp at size
  | cons t ts ih =>
    cases vs with
    | nil => simp at size
    | cons v vs =>
      refine .cons (.var (env 0 v rfl)) (ih (i+1) vs (by simpa using size) ?_)
      intro k u h
      have := env (k+1) u h
      rwa [show i + (k+1) = i + 1 + k by omega] at this

private theorem getsRun (m : Image) (ts : List Ty) (i : Nat) (ws : List Word) (s : State)
    (size : ws.length = ts.length) (slots : ∀ k w, ws[k]? = some w → s.locals[i + k]? = some w) :
    Runs m (gets i ts) s (.next {s with stack := ws.reverse ++ s.stack}) := by
  induction ts generalizing i ws s with
  | nil =>
    cases ws with
    | nil => exact nothing m s
    | cons => simp at size
  | cons t ts ih =>
    cases ws with
    | nil => simp at size
    | cons w ws =>
      have rest := ih (i+1) ws {s with stack := w :: s.stack} (by simpa using size) (by
        intro k v h
        have := slots (k+1) v h
        rwa [show i + (k+1) = i + 1 + k by omega] at this)
      have whole := (got m s (slots 0 w rfl)).chain rest
      simpa [gets] using whole

private theorem literals {P : Prog} {ts : List Ty} {vs : Env} (typed : Aligned Good ts vs) :
    Args P [] (vs.map lit) (.ok vs) ∧ vs.length = ts.length := by
  induction typed with
  | nil => exact ⟨.nil, rfl⟩
  | @cons t v ts vs good _ ih =>
    refine ⟨.cons ?_ ih.1, by simp [ih.2]⟩
    cases v with
    | i n =>
      cases t
      · exact .int n good
      · contradiction
    | b b => exact .bool b

private theorem rest {m : Image} {a b : List Op} {s t : State} {f : Flow}
    (whole : Runs m (a ++ b) s f) (first : Runs m a s (.next t)) : Runs m b t f := by
  obtain ⟨i, hi⟩ := whole
  obtain ⟨j, hj⟩ := first
  refine ⟨max i j + 1, ?_⟩
  rintro (_|n) h
  · omega
  have all := hi (n+1) (by omega)
  have one := hj (n+1) (by omega)
  simp only [CoreBytes.execute, List.foldl_append] at all one ⊢
  rw [one] at all
  exact all

private theorem substLit (vs : Env) : (vs.map lit).map (substEnvAt 0 []) = vs.map lit := by
  induction vs with
  | nil => rfl
  | cons v vs ih => cases v <;> simp [lit, substEnvAt, ih]

private theorem called {P : Prog} {j : Nat} {fd : Fun} {ranks : List Nat} {m : Image}
    (ok : Admitted P) (linked : Linked P m) (found : P[j]? = some fd)
    (budget : Budgeted P j ranks = true) {vs : Env} (typed : Aligned Good fd.params vs)
    (extra : List Ty) (s : State) (locals : s.locals = vs.map word ++ extra.map freshWord)
    (stack : s.stack = []) (depth : s.depth = 0) :
    ∃ r, Eval P [] (.call j (vs.map lit)) r ∧
      match r with
      | .ok v => ∃ t, Runs m [.call (7+j)] {s with stack := (vs.map word).reverse} (.next t) ∧
          Good fd.ret v ∧ t.stack = [word v] ∧ t.depth = 0 ∧
          t.locals.map laneOf = (fd.params ++ extra).map tag
      | .error c => ∃ o, Runs m [.call (7+j)] {s with stack := (vs.map word).reverse} (.stop o) ∧
          o.status = stopped c := by
  obtain ⟨ranked, small⟩ := graphBudget budget
  obtain ⟨args, arity⟩ := literals (P := P) typed
  obtain ⟨r, enter⟩ : ∃ r, Enter P vs fd r := by
    rcases Termination.finite_function ok ranked j fd found vs typed with ⟨v, _, e⟩ | ⟨c, e⟩
    · exact ⟨_, e⟩
    · exact ⟨_, e⟩
  refine ⟨r, .invoke found arity args enter, ?_⟩
  have reads : Eval P vs (.call j (vars 0 fd.params)) r :=
    .invoke found arity (readArgs _ 0 vs arity (fun k v h => by simpa using h)) enter
  have wordSlots : ∀ (k : Nat) (w : Word), (vs.map word)[k]? = some w → s.locals[0 + k]? = some w := by
    intro k w h
    rw [locals, Nat.zero_add, List.getElem?_append_left (List.getElem?_eq_some_iff.mp h).1]
    exact h
  have layout : Layout P ((fd.params ++ extra).map tag) (paramCtx fd.params)
      (.call j (vars 0 fd.params)) fd.ret (gets 0 fd.params ++ [.call (7+j)]) := by
    refine .call found (packed _ 0 ?_)
    intro k t h
    simp [paramCtx, List.getElem?_map, List.getElem?_zipIdx, h]
  have frame : Frame ((fd.params ++ extra).map tag) (paramCtx fd.params) vs s := by
    refine ⟨?_, argSlots typed _ 0 ?_, by rw [depth]; decide⟩
    · rw [locals, List.map_append, argLane typed, initLane, List.map_append]
    · intro i
      simp [locals]
  have sim := simulation linked reads layout s frame
  have first := getsRun m fd.params 0 (vs.map word) s (by simpa using arity) wordSlots
  rw [stack, List.append_nil] at first
  cases sim with
  | done run post =>
    obtain ⟨good, st, dp, fr⟩ := post
    exact ⟨_, rest run first, good, by rw [st, stack], dp.trans depth, fr.1⟩
  | fail run status => exact ⟨_, rest run first, status⟩
  | limit run hit =>
    exfalso
    obtain ⟨a, stops⟩ := rest run first
    obtain ⟨b, stable⟩ := rankedCall linked ranked j fd found
    have one := stops (max a b) (Nat.le_max_left ..)
    have two := stable (max a b) (Nat.le_max_right ..) {s with stack := (vs.map word).reverse} (by
      change s.depth.toNat + _ ≤ 256
      rw [depth]
      change 0 + (height ranks j + 1) ≤ 256
      omega)
    rw [one] at two
    exact two hit.1

private theorem finished {m : Image} {ret : Ty} {v : Val} {n : Nat} {t : State}
    (good : Good ret v) (stack : t.stack = [word v]) (slot : ∀ x, ret = .bool →
      t.locals[n]? = some x → laneOf x = 127) (room : ret = .bool → n < t.locals.length) :
    ∃ u, Runs m (after n ret) t (.next u) ∧ u.stack = [word v] ∧ u.depth = t.depth ∧
      u.history = t.history := by
  cases ret with
  | int => exact ⟨t, nothing m t, stack, rfl, rfl⟩
  | bool =>
    cases v with
    | i => contradiction
    | b b =>
      have inside := room rfl
      have lane := slot _ rfl (List.getElem?_eq_getElem inside)
      let u : State := {t with locals := t.locals.set n (word (.b b)), stack := []}
      have write : Runs m [.setLocal n] t (.next u) := by
        refine ⟨1, ?_⟩
        rintro (_|k) h
        · omega
        have same : laneOf t.locals[n] = laneOf (word (.b b)) := lane
        simp [CoreBytes.execute, CoreBytes.advance, step, stack, List.getElem?_eq_getElem inside,
          same, u, guard]
      have read : u.locals[n]? = some (word (.b b)) := by
        simp [u, inside]
      have edge := guarded m u (x := if b then 1 else 0) (by rw [read]; rfl)
      rw [ite_eq_right (by cases b <;> decide)] at edge
      exact ⟨_, write.chain (edge.chain (got m u read)), rfl, rfl, rfl⟩

private theorem entered {raw name : CoreBytes.Bytes} {p : Parts} {index : Nat} {fd : Fun} {j : Nat}
    {args : List Word} {f : Flow} {o : Observation}
    (file : scan raw = some p) (named : p.exports.lookup name = some index) (own : 7 ≤ index)
    (code : p.image.funcs[index - 7]? = some (wrapper fd j))
    (lanes : args.map laneOf = fd.params.map tag)
    (run : Runs p.image (loads 0 fd.params ++ ([.call (7+j)] ++ after fd.params.length fd.ret))
      ⟨args ++ (spare fd.ret).map freshWord, [], 0, []⟩ f)
    (seen : (match f with
      | .stop o => some o
      | .next t => match t.stack with
        | [v] => if laneOf v = tag fd.ret then settle (.next ⟨[], [v], t.depth, t.history⟩) else none
        | _ => none) = some o) :
    ∃ k, ∀ n ≥ k, ∀ d, callExport raw name n args d = some o := by
  obtain ⟨k, hk⟩ := run
  refine ⟨k+2, fun n hn d => ?_⟩
  obtain ⟨a, rfl⟩ : ∃ a, n = a + 2 := ⟨n-2, by omega⟩
  have size : fd.params.length = args.reverse.length := by
    simpa using (congrArg List.length lanes).symm
  have taken : (args.reverse.take fd.params.length).reverse = args := by
    rw [size, List.take_length, List.reverse_reverse]
  have none : args.reverse.drop fd.params.length = [] := by rw [size, List.drop_length]
  have inner := hk (a+1) (by omega)
  have six : ¬index < 6 := by omega
  have seven : index ≠ 6 := by omega
  have body : CoreBytes.execute p.image (a+1) (wrapper fd j).code
      ⟨args ++ (spare fd.ret).map freshWord, [], d, []⟩ = some f :=
    (CoreBytes.reset p.image a _ _).trans inner
  simp only [callExport, file, named, Option.bind_eq_bind, Option.bind_some]
  have step : CoreBytes.execute p.image (a+2) [.call index] ⟨[], args.reverse, d, []⟩ =
      invoke p.image (CoreBytes.execute p.image (a+1)) index ⟨[], args.reverse, d, []⟩ := rfl
  rw [step]
  simp only [invoke, six, seven, beq_iff_eq, code, ↓reduceIte, Option.bind_eq_bind,
    Option.bind_some, wrapper, List.length_map, taken, none, lanes, guard, initSlots] at body ⊢
  rw [body]
  cases f with
  | stop o => simpa [settle] using seen
  | next t =>
    simp only at seen ⊢
    split at seen
    · rename_i v only
      split at seen
      · rename_i same
        simpa [only, same] using seen
      · contradiction
    · contradiction

theorem computes {raw : CoreBytes.Bytes} {fuel : Nat} {P : Prog} {S : List Nat} {ranks : List Nat}
    {name : CoreBytes.Bytes} {j : Nat} (functions : certifies raw fuel P S = true)
    (exported : offers raw fuel P S name j = true) (budget : Budgeted P j ranks = true) :
    Computes raw name P j := by
  unfold certifies at functions
  unfold offers at exported
  split at functions <;> try contradiction
  rename_i p file
  rw [file] at exported
  split at exported <;> try contradiction
  rename_i q fd eq found
  cases Option.some.inj eq
  simp only [Bool.and_eq_true, List.all_eq_true, List.contains_iff_mem] at functions exported
  obtain ⟨accepted, own⟩ := functions
  obtain ⟨member, exported⟩ := exported
  split at exported <;> try contradiction
  rename_i index named
  simp only [Bool.and_eq_true, decide_eq_true_eq] at exported
  have ok : Admitted P := fun i f h => accepts_iff.mp (accepted f (List.mem_of_getElem? h))
  -- The image that the source model gives for the whole table. It differs from the
  -- file outside `S` only.
  let ideal := Build.image P 0
  have linked : Linked P ideal := Build.linked ok
  have same : ∀ i ∈ S, ∃ f, ideal.funcs[i]? = some f ∧ p.image.funcs[i]? = some f ∧
      ∃ k, closed S k f.code = true := by
    intro i inside
    have here := own i inside
    split at here <;> try contradiction
    rename_i g atIndex
    simp only [Bool.and_eq_true] at here
    refine ⟨_, ?_, decoded here.1, fuel, here.2⟩
    obtain ⟨bound, rfl⟩ := List.getElem?_eq_some_iff.mp atIndex
    simp [ideal, Build.image, List.getElem?_append_left, bound]
  have move {s f} (h : Runs ideal [.call (7+j)] s f) : Runs p.image [.call (7+j)] s f := by
    obtain ⟨k, hk⟩ := h
    refine ⟨k, fun n hn => ?_⟩
    rw [← agree same n 2 _ s (by simp [closed, member])]
    exact hk n hn
  refine ⟨fd, found, fun args lanes => ?_⟩
  let s : State := ⟨args ++ (spare fd.ret).map freshWord, [], 0, []⟩
  have slots : ∀ (k : Nat) (w : Word), args[k]? = some w → s.locals[0 + k]? = some w := by
    intro k w h
    rw [Nat.zero_add]
    exact (List.getElem?_append_left (List.getElem?_eq_some_iff.mp h).1).trans h
  have enter {f o} := entered (o := o) (f := f) file named exported.1 (decoded exported.2) lanes
  rcases loaded p.image fd.params 0 args s lanes slots with
    ⟨vs, stands, load⟩ | ⟨none, o, run, trap⟩
  · obtain ⟨words, typed⟩ := stands
    obtain ⟨r, ev, outcome⟩ := called ok linked found budget typed (spare fd.ret) s
      (by rw [← words]) rfl rfl
    have steps : Reaches P (.call j (vs.map lit)) r := by
      have := source_steps ev
      simpa only [close, List.map_nil, substEnvAt, substLit] using this
    have load : Runs p.image (loads 0 fd.params) s
        (.next {s with stack := (vs.map word).reverse}) := by
      simpa [s, words] using load
    cases r with
    | error c =>
      obtain ⟨o, run, status⟩ := outcome
      exact ⟨o, .inl ⟨vs, _, ⟨words, typed⟩, ev, steps, status⟩,
        enter (load.chain ((move run).sticky _)) rfl⟩
    | ok v =>
      obtain ⟨t, run, good, stack, depth, locals⟩ := outcome
      have arity := (literals (P := P) typed).2
      have count : t.locals.length = fd.params.length + (spare fd.ret).length := by
        simpa using congrArg List.length locals
      obtain ⟨u, last, st, dp, _⟩ := finished (m := p.image) (n := fd.params.length) good stack
        (by
          intro x eq h
          have := congrArg (fun l : List Nat => l[fd.params.length]?) locals
          simpa [List.getElem?_map, h, eq, spare, tag] using this)
        (by intro eq; rw [count, eq]; simp [spare])
      have lane : laneOf (word v) = tag fd.ret := goodLane good
      have back := enter (o := finish ⟨[], [word v], u.depth, u.history⟩ (.returned
          (match v with | .i x => x | .b b => if b then 1 else 0)))
        (load.chain ((move run).chain last)) (by
          simp only [st, lane, ↓reduceIte]
          cases v with
          | b b => cases b <;> rfl
          | i x =>
            have fits : Kernel0.i64Min ≤ x ∧ x ≤ Kernel0.i64Max := by
              generalize fd.ret = ty at good
              cases ty
              · exact good
              · contradiction
            have eq : (BitVec.ofInt 64 x).toInt = x :=
              BitVec.toInt_ofInt_eq_self (by decide : 0 < 64) fits.1 (Int.lt_of_le_sub_one fits.2)
            simp [settle, word, eq])
      refine ⟨_, .inl ⟨vs, _, ⟨words, typed⟩, ev, steps, ?_⟩, back⟩
      cases v <;> simp [Shows, finish, dp, depth]
  · exact ⟨o, .inr ⟨none, trap⟩, enter (run.sticky _) rfl⟩

#print axioms computes
end Bridge.Entries

namespace KernelStack
open Kernel0

/-- A source text in order: the declarations of certified functions, and text about
    which nothing is said. -/
inductive Piece where
  | declared (i : Nat)
  | other (text : Bytes)

def certified (pieces : List Piece) : List Nat :=
  pieces.filterMap fun
    | .declared i => some i
    | .other _ => none

private def codes (s : String) : Bytes := s.toList.map Char.toNat

private def wordCode (b : Nat) : Bool :=
  b == 95 || (48 ≤ b && b ≤ 57) || (65 ≤ b && b ≤ 90) || (97 ≤ b && b ≤ 122)

-- Both kinds of literal can contain a quote of the other kind. An
-- escaped byte cannot close the literal. LF alone does not close it either.
private def afterLiteral (delimiter : Nat) : Bytes → Option Bytes
  | [] => none
  | 92 :: _ :: rest => afterLiteral delimiter rest
  | b :: rest => if b == delimiter then some rest else afterLiteral delimiter rest

-- Only a declaration keyword needs lookahead. Carry "fn" across whitespace
-- and line comments, but never let a fragment end with the name still due.
-- This also prevents hiding "fn" and its name in adjacent other pieces.
-- Identifiers are ASCII. Outside literals and comments treat non-ASCII
-- bytes as separators, including all bytes of UTF-8 whitespace.
private def foreignTokens (names : List Bytes) : Nat → Bool → Bytes → Bool
  | _, pending, [] => !pending
  | 0, _, _ => false
  | fuel + 1, pending, b :: rest =>
    if b ≤ 32 || b ≥ 127 then foreignTokens names fuel pending rest
    else if b == 47 && rest.head? == some 47 then
      foreignTokens names fuel pending (rest.dropWhile (· != 10))
    else if b == 34 || b == 39 then
      match afterLiteral b rest with
      | none => false
      | some tail => foreignTokens names fuel false tail
    else if wordCode b then
      let token := b :: rest.takeWhile wordCode
      token != codes "module" && !(pending && names.contains token) &&
        foreignTokens names fuel (token == codes "fn") (rest.dropWhile wordCode)
    else foreignTokens names fuel false rest

/-- Each uncertified passage consists of whole lines and starts and ends
    outside a literal or comment. It declares no certified name or module.
    This checks lexical boundaries only, not the validity of other code. -/
private def foreign (names : List String) (text : Bytes) : Bool :=
  text.getLast?.all (· == 10) && foreignTokens (names.map codes) text.length false text

/-- The text with the declaration of each function `i` where the pieces have
    `.declared i`. Each such function and its identity occur once. -/
def excerpt (fuel : Nat) (moduleName : String) (names : List Names) (P : Prog)
    (before : Bytes) (pieces : List Piece) : Option Bytes := do
  guard (dotted moduleName && names.length == P.length)
  let decls := names.zip P
  let own ← (certified pieces).mapM fun i => names[i]?
  let spelled := own.map Names.name
  guard (distinctNames spelled && distinctNames (own.map Names.id) && foreign spelled before)
  let parts ← pieces.mapM fun
    | .declared i => do
      let item ← decls[i]?
      let text ← declarationText moduleName decls fuel item
      return text.map Char.toNat
    | .other text => do
      guard (foreign spelled text)
      return text
  return before ++ (codes "module " ++ (codes moduleName ++ (codes ";\n" ++ parts.flatten)))

private def two : List Names := [⟨"app.half", "half", ["n"], []⟩, ⟨"app.main", "main", [], []⟩]
private def twoFunctions : Prog :=
  [⟨[.int], .int, .arith .div (.var 0) (.intLit 2), [], []⟩, ⟨[], .int, .intLit 0, [], []⟩]

set_option maxRecDepth 4096 in
example : excerpt 4 "app" two twoFunctions (codes "// a\n")
    [.other [10], .declared 0, .other (codes "\nfn half2() -> f64\n")] =
    some (codes ("// a\nmodule app;\n\n@id(\"app.half\")\nfn half(n: i64) -> i64\n{\n    n / 2\n}\n" ++
      "\nfn half2() -> f64\n")) := by decide
-- The other text cannot declare a certified function again or end inside a line.
set_option maxRecDepth 4096 in
example : excerpt 4 "app" two twoFunctions [] [.declared 0, .other (codes "fn half() -> f64\n")] =
    none := by decide
set_option maxRecDepth 4096 in
example : excerpt 4 "app" two twoFunctions [] [.other (codes "// "), .declared 0] = none := by decide
example : excerpt 4 "app" two twoFunctions [] [.declared 0, .declared 0] = none := by decide

-- A line-aligned declaration inside a multiline literal is not a function.
private def automaticMain : List Names := [⟨"auto:app.main", "main", [], []⟩]
private def takesMain (pieces : List Piece) : Bool :=
  (excerpt 4 "app" automaticMain [⟨[], .int, .intLit 3, [], []⟩] [] pieces).isSome

set_option maxRecDepth 8192 in
example : takesMain [.other (codes "fn other() -> i64 { string_len(\"\n"), .declared 0,
      .other (codes "\") }\n")] = false ∧
    takesMain [.other (codes "  fn // split\n\tmain() -> i64 { 7 }\n"), .declared 0] = false ∧
    takesMain [.declared 0, .other (codes "fn // split\n"),
      .other (codes " main() -> i64 { 7 }\n")] = false ∧
    takesMain [.declared 0, .other (codes "  module\n"), .other (codes "other;\n")] = false := by
  decide +kernel

set_option maxRecDepth 8192 in
example : takesMain [.other (codes "// fn main and a stray \"\nfn main2() -> char { '\"' }\n"),
      .declared 0, .other (codes "fn other() -> i64 { string_len(\"\\\"\nfn main\nmodule\") }\n")] =
      true ∧
    takesMain [.other (codes "fn other() -> char { '\n"), .declared 0, .other (codes "' }\n")] =
      false := by decide +kernel
end KernelStack

namespace CoreBytes.Codec
-- A call outside the set counts in a branch that is not taken, and the host does not.
example : closed [3] 4 [.call 5, .call 10] = true := by decide
example : closed [3] 4 [.c32 0, .branch none [.call 11] []] = false := by decide
example : closed [3] 1 [.call 10] = false := by decide
-- A body that is not decoded has no outcome.
example : (load ([124], some 124) [0, 32, 0, 154, 11]).code matches [.simple 1] := by decide
example : execute ⟨[load ([], some 126) [0, 66, 7, 154, 11]], 0⟩ 9 [.call 7] ⟨[], [], 0, []⟩ = none := by
  decide
example : (scan [0, 97, 115, 109, 1, 0, 0, 0]).isNone = true := by decide
end CoreBytes.Codec
