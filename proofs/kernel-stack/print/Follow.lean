/- Append after Speak. Each module that `image` gives does what `say` says, for
   every program and not for a list of files. The code of an expression or a block
   is followed by induction on the fuel of `say`. Arithmetic is not proved again:
   `lift` carries the scalar results over to the machine with prints. -/
namespace Bridge.Speak
open Kernel0 KernelStack CoreBytes

private abbrev bare : Image := ⟨[], 0⟩

private def carried : Flow → Go
  | .next s => .next s
  | .stop o => .stop o

def happened : Flow → List Event
  | .next s => s.history.reverse
  | .stop o => o.events

-- No call of the import that reports a depth refusal.
mutual
def calm1 : Op → Bool
  | .call i => i != 6
  | .branch _ yes no => calm yes && calm no
  | _ => true
def calm : List Op → Bool
  | [] => true
  | op :: rest => calm1 op && calm rest
end

private theorem heardAppend (a b : List Event) : heard (a ++ b) = heard a ++ heard b :=
  List.flatMap_append

private theorem nowInts_eq : ∀ (xs : List Int) (k : List Int → α), nowInts xs k = k xs
  | [], _ => rfl
  | _ :: rest, _ => by simp only [nowInts, nowInt_eq, nowInts_eq rest]

private theorem nowEvent_eq (s : State) : nowEvent s = s := by
  unfold nowEvent
  split <;> simp only [nowInts_eq, nowInt_eq] <;> rename_i h <;> rw [← h]

private def Carries (old : CoreBytes.Runner) (new : List Ins → State → Option Go) :
    Prop :=
  ∀ ops s f, old ops s = some f → new (ups ops) s = some (carried f) ∧
    heard (happened f) = heard s.history.reverse ∧
    (calm ops = true → ∀ o, f = .stop o → o.status ≠ .depthLimit)

private theorem quietEvent {slot args r} (h : slot < 7) : chunk ⟨slot, args, r⟩ = [] := by
  unfold chunk
  split <;> first | rfl | (simp only at *; omega)

private theorem noted (s : State) {slot args r} (h : slot < 7) :
    heard (⟨slot, args, r⟩ :: s.history).reverse = heard s.history.reverse := by
  rw [List.reverse_cons, heardAppend]
  simp [heard, quietEvent h]

private theorem flatOf {s : State} {op : Op} {f : Flow}
    (h : step bare (fun _ _ => none) s op = some f) : flat s op = some (carried f) := by
  unfold flat
  rw [show step ⟨[], 0⟩ (fun _ _ => none) s op = some f from h]
  cases f <;> rfl

private theorem carryStep {M : CoreBytes.Program} {old new} (h : Carries old new) (op : Op)
    (s : State) (f : Flow) (ran : step bare old s op = some f) :
    act M new s (up op) = some (carried f) ∧ heard (happened f) = heard s.history.reverse ∧
    (calm1 op = true → ∀ o, f = .stop o → o.status ≠ .depthLimit) := by
  cases op with
  | c32 x | c64 x | globalGet =>
    cases ran
    exact ⟨rfl, rfl, fun _ _ e => by cases e⟩
  | globalSet =>
    simp only [step] at ran
    split at ran
    · cases ran
      rename_i eq
      exact ⟨by simp [up, act, flat, step, eq, carried], rfl, fun _ _ e => by cases e⟩
    · contradiction
  | get i =>
    simp only [step, Option.bind_eq_bind, Option.bind_eq_some_iff] at ran
    obtain ⟨v, found, eq⟩ := ran
    cases eq
    exact ⟨by simp [up, act, flat, step, found, carried], rfl, fun _ _ e => by cases e⟩
  | setLocal i | tee i =>
    have same := ran
    simp only [step] at ran
    split at ran
    · simp only [Option.bind_eq_bind, Option.bind_eq_some_iff] at ran
      obtain ⟨v, found, _, _, eq⟩ := ran
      cases eq
      refine ⟨?_, rfl, fun _ _ e => by cases e⟩
      exact flatOf same
    · contradiction
  | simple n =>
    have same := ran
    change scalar n s = some f at ran
    refine ⟨?_, ?_⟩
    · exact flatOf same
    · unfold scalar at ran
      split at ran
      · cases ran; exact ⟨rfl, fun _ _ e => by cases e; simp [finish]⟩
      · unfold divide at ran
        split at ran
        · split at ran <;> cases ran
          · exact ⟨rfl, fun _ _ e => by cases e; simp [finish]⟩
          · exact ⟨rfl, fun _ _ e => by cases e⟩
        · contradiction
      · unfold divide at ran
        split at ran
        · split at ran <;> cases ran
          · exact ⟨rfl, fun _ _ e => by cases e; simp [finish]⟩
          · exact ⟨rfl, fun _ _ e => by cases e⟩
        · contradiction
      · simp only [Option.bind_eq_bind, Option.bind_eq_some_iff] at ran
        obtain ⟨_, _, eq⟩ := ran
        cases eq
        exact ⟨rfl, fun _ _ e => by cases e⟩
  | call i =>
    change invoke bare old i s = some f at ran
    by_cases low : i < 7
    · have same : invoke ⟨[], 0⟩ (fun _ _ => none) i s = some f := by
        unfold invoke at ran ⊢
        by_cases five : i < 6
        · simp only [five, ↓reduceIte] at ran ⊢; exact ran
        · have six : i = 6 := by omega
          subst six
          exact ran
      refine ⟨?_, ?_⟩
      · simp only [up, act, low, ↓reduceIte, flatOf (op := .call i) same]
        cases f <;> simp [carried, nowEvent_eq]
      · unfold invoke at ran
        by_cases five : i < 6
        · simp only [five, ↓reduceIte, CoreBytes.arithmetic, Option.bind_eq_bind,
            Option.bind_eq_some_iff] at ran
          obtain ⟨_, _, result, _, eq⟩ := ran
          cases result <;> cases eq
          · exact ⟨noted s low, fun _ _ e => by cases e; simp [finish]⟩
          · exact ⟨noted s low, fun _ _ e => by cases e⟩
        · have six : i = 6 := by omega
          subst six
          simp only [Nat.lt_irrefl, ↓reduceIte, beq_self_eq_true] at ran
          split at ran
          · refine ⟨?_, fun no => by simp [calm1] at no⟩
            split at ran
            · cases ran; exact noted s low
            · split at ran
              · cases ran; exact noted s low
              · contradiction
          · contradiction
    · unfold invoke at ran
      have five : ¬ i < 6 := by omega
      have six : ¬ (i == 6) = true := by simp; omega
      simp [five, six] at ran
  | branch ty yes no =>
    simp only [step, branch] at ran
    split at ran
    · rename_i test rest eq
      simp only [Option.bind_eq_bind, Option.bind_eq_some_iff] at ran
      obtain ⟨g, inside, ran⟩ := ran
      obtain ⟨moved, silent, sober⟩ :=
        h (if test == 0 then no else yes) { s with stack := [] } g inside
      have arm : (if test == 0 then ups no else ups yes) = ups (if test == 0 then no else yes) := by
        split <;> rfl
      have calmArm : calm1 (.branch ty yes no) = true →
          calm (if test == 0 then no else yes) = true := by
        simp only [calm1, Bool.and_eq_true]
        intro both
        split
        · exact both.2
        · exact both.1
      cases g with
      | stop o =>
        cases ran
        refine ⟨?_, silent, fun c o e => by cases e; exact sober (calmArm c) _ rfl⟩
        simp only [up, act, eq, arm, moved]
        rfl
      | next t =>
        simp only [Option.bind_eq_some_iff] at ran
        obtain ⟨_, lanes, ran⟩ := ran
        cases ran
        refine ⟨?_, silent, fun _ _ e => by cases e⟩
        simp only [up, act, eq, arm, moved, Option.bind_eq_bind, Option.bind_some, carried, joined]
        rw [lanes]
        rfl
    · contradiction

private theorem carryAll (M : CoreBytes.Program) : ∀ n, Carries (execute bare n) (perform M n)
  | 0 => fun _ _ _ h => by cases h
  | n + 1 => by
    have ih := carryAll M n
    suffices all : ∀ ops (a : Flow) f, ops.foldl (advance bare (execute bare n)) (some a) = some f →
        (ups ops).foldl (onward M (perform M n)) (some (carried a)) = some (carried f) ∧
        heard (happened f) = heard (happened a) ∧
        (calm ops = true → (∀ o, a = .stop o → o.status ≠ .depthLimit) →
          ∀ o, f = .stop o → o.status ≠ .depthLimit) by
      intro ops s f ran
      obtain ⟨one, two, three⟩ := all ops (.next s) f ran
      exact ⟨one, two, fun c => three c fun _ e => by cases e⟩
    intro ops
    induction ops with
    | nil =>
      intro a f ran
      cases ran
      exact ⟨rfl, rfl, fun _ h => h⟩
    | cons op rest more =>
      intro a f ran
      simp only [List.foldl_cons] at ran
      cases a with
      | stop o =>
        obtain ⟨one, two, three⟩ := more (.stop o) f ran
        exact ⟨one, two, fun c => three (by
          simp only [calm, Bool.and_eq_true] at c; exact c.2)⟩
      | next s =>
        change rest.foldl _ (step bare (execute bare n) s op) = some f at ran
        cases first : step bare (execute bare n) s op with
        | none =>
          rw [first] at ran
          have none : ∀ xs : List Op, xs.foldl (advance bare (execute bare n)) none = none := by
            intro xs; induction xs with
            | nil => rfl
            | cons _ _ ih => exact ih
          rw [none] at ran
          contradiction
        | some b =>
          rw [first] at ran
          obtain ⟨moved, silent, sober⟩ := carryStep ih op s b first
          obtain ⟨one, two, three⟩ := more b f ran
          refine ⟨?_, two.trans silent, ?_⟩
          · simp only [ups, List.foldl_cons]
            change (ups rest).foldl _ (act M (perform M n) s (up op)) = _
            rw [moved]
            exact one
          · intro c _
            simp only [calm, Bool.and_eq_true] at c
            exact three c.2 (sober c.1)

/-- What the code comes to, for all larger fuel. -/
def Walks (M : CoreBytes.Program) (ops : List Ins) (s : State) (g : Go) : Prop :=
  ∃ k, ∀ n ≥ k, perform M n ops s = some g

private theorem Walks.chain {M a b s t g} (x : Walks M a s (.next t)) (y : Walks M b t g) :
    Walks M (a ++ b) s g := by
  obtain ⟨i, hi⟩ := x
  obtain ⟨j, hj⟩ := y
  refine ⟨max i j + 1, ?_⟩
  rintro (_|n) h
  · omega
  have one := hi (n+1) (by omega)
  simp only [perform, List.foldl_append] at one ⊢
  rw [one]
  exact hj (n+1) (by omega)

private theorem Walks.sticky {M a s o} (x : Walks M a s (.stop o)) (b : List Ins) :
    Walks M (a ++ b) s (.stop o) := by
  obtain ⟨i, hi⟩ := x
  refine ⟨i+1, ?_⟩
  rintro (_|n) h
  · omega
  have one := hi (n+1) (by omega)
  simp only [perform, List.foldl_append] at one ⊢
  rw [one]
  induction b with
  | nil => rfl
  | cons op rest ih => exact ih

/-- The events of `b` are those of `a` and later ones that write `w`. -/
def Adds (a b : List Event) (w : Written) : Prop :=
  ∀ e, stream e (heard b) = stream e (heard a) ++ stream e w

private theorem streamAppend (e : Bool) (a b : Written) :
    stream e (a ++ b) = stream e a ++ stream e b := by
  simp [stream, List.filter_append, List.flatMap_append]

private theorem Adds.same {a b} (h : heard b = heard a) : Adds a b [] := fun e => by
  rw [h]; simp [stream]

private theorem Adds.trans {a b c w v} (h : Adds a b w) (k : Adds b c v) : Adds a c (w ++ v) :=
  fun e => by rw [k e, h e, streamAppend, List.append_assoc]

/-- The code gives this result and writes `w` before. With `free` the calls may
    also go too deep, which `say` does not know. -/
inductive Tells (M : CoreBytes.Program) (free : Prop) (ops : List Ins) (s : State) (w : Written)
    (ok : α → State → Prop) : Except Fault α → Prop where
  | done {v t} (run : Walks M ops s (.next t)) (post : ok v t)
      (wrote : Adds s.history.reverse t.history.reverse w) : Tells M free ops s w ok (.ok v)
  | fail {c o} (run : Walks M ops s (.stop o)) (status : o.status = stopped c)
      (wrote : Adds s.history.reverse o.events w) : Tells M free ops s w ok (.error c)
  | limit {r o} (may : free) (run : Walks M ops s (.stop o)) (hit : Limit o) :
      Tells M free ops s w ok r

variable {M : CoreBytes.Program} {free : Prop} {a b : List Ins} {s : State} {w v : Written}

private theorem lift {ops : List Op} {ok : α → State → Prop} {r}
    (old : Gives bare ops s ok r) (quiet : calm ops = true) : Tells M free (ups ops) s [] ok r := by
  have go {f} (run : Runs bare ops s f) : Walks M (ups ops) s (carried f) ∧
      heard (happened f) = heard s.history.reverse ∧
      ∀ o, f = .stop o → o.status ≠ .depthLimit := by
    obtain ⟨k, hk⟩ := run
    have facts := fun n h => carryAll M n _ _ _ (hk n h)
    exact ⟨⟨k, fun n h => (facts n h).1⟩, (facts k (Nat.le_refl _)).2.1,
      (facts k (Nat.le_refl _)).2.2 quiet⟩
  cases old with
  | done run post => exact .done (go run).1 post (.same (go run).2.1)
  | fail run status => exact .fail (go run).1 status (.same (go run).2.1)
  | limit run hit => exact absurd hit.1 ((go run).2.2 _ rfl)

private theorem carriedRun {ops : List Op} {f} (run : Runs bare ops s f) :
    Walks M (ups ops) s (carried f) ∧ Adds s.history.reverse (happened f) [] := by
  obtain ⟨k, hk⟩ := run
  have facts := fun n h => carryAll M n _ _ _ (hk n h)
  exact ⟨⟨k, fun n h => (facts n h).1⟩, .same (facts k (Nat.le_refl _)).2.1⟩

private theorem Tells.maps {ok ok' : α → State → Prop} {r}
    (h : Tells M free a s w ok r) (convert : ∀ v t, ok v t → ok' v t) :
    Tells M free a s w ok' r := by
  cases h with
  | done run post wrote => exact .done run (convert _ _ post) wrote
  | fail run status wrote => exact .fail run status wrote
  | limit may run hit => exact .limit may run hit

private theorem Tells.then {ok : α → State → Prop} {ok' : β → State → Prop} {x} {r : Except Fault β}
    (h : Tells M free a s w ok (.ok x))
    (next : ∀ t, ok x t → Tells M free b t v ok' r) :
    Tells M free (a ++ b) s (w ++ v) ok' r := by
  cases h with
  | done run post wrote =>
    cases next _ post with
    | done run' post' wrote' => exact .done (run.chain run') post' (wrote.trans wrote')
    | fail run' status wrote' => exact .fail (run.chain run') status (wrote.trans wrote')
    | limit may run' hit => exact .limit may (run.chain run') hit
  | limit may run hit => exact .limit may (run.sticky b) hit

private theorem Tells.ends {ok : α → State → Prop} {ok' : β → State → Prop} {c : Fault}
    (h : Tells M free a s w ok (.error c)) (b : List Ins) :
    Tells M free (a ++ b) s w ok' (.error c) := by
  cases h with
  | fail run status wrote => exact .fail (run.sticky b) status wrote
  | limit may run hit => exact .limit may (run.sticky b) hit

private theorem Tells.after {t : State} {ok : α → State → Prop} {r : Except Fault α}
    (run : Walks M a s (.next t)) (silent : Adds s.history.reverse t.history.reverse w)
    (rest : Tells M free b t v ok r) : Tells M free (a ++ b) s (w ++ v) ok r := by
  cases rest with
  | done run' post wrote => exact .done (run.chain run') post (silent.trans wrote)
  | fail run' status wrote => exact .fail (run.chain run') status (silent.trans wrote)
  | limit may run' hit => exact .limit may (run.chain run') hit

/-- The state has the bindings `Γ` with the values `ρ`, the numbers `Δ` with `δ`
    of an unfinished print, and room for `k` more calls. -/
structure Here (k : Nat) (slots : Slots) (Δ : Context) (δ : Env) (Γ : Context) (ρ : Env)
    (s : State) : Prop where
  frame : Frame slots (Γ ++ Δ) (ρ ++ δ) s
  long : Γ.length = ρ.length
  room : s.depth.toNat + k ≤ 256

/-- The code has left the value of an expression on the stack `st`. -/
structure Left (k : Nat) (slots : Slots) (Δ : Context) (δ : Env) (Γ : Context) (ρ : Env)
    (st : List Word) (d : BitVec 32) (ty : Ty) (v : Val) (t : State) : Prop where
  good : Good ty v
  top : t.stack = word v :: st
  depth : t.depth = d
  here : Here k slots Δ δ Γ ρ t

variable {k : Nat} {slots : Slots} {Δ : Context} {δ : Env} {Γ : Context} {ρ : Env}
  {st : List Word} {d : BitVec 32} {ty : Ty} {t u : State} {x : Val} {i : Nat}

private theorem Here.with (h : Here k slots Δ δ Γ ρ t) (st : List Word) :
    Here k slots Δ δ Γ ρ { t with stack := st } := ⟨h.frame, h.long, h.room⟩

private theorem Here.drop (h : Here k slots Δ δ ((i, ty) :: Γ) (x :: ρ) t) :
    Here k slots Δ δ Γ ρ t := by
  obtain ⟨⟨lanes, live, low⟩, long, room⟩ := h
  cases live with
  | cons _ rest => exact ⟨⟨lanes, rest, low⟩, Nat.succ.inj long, room⟩

private theorem middle {R : α → β → Prop} {p : α} {q : β} {cs : List α} {ds : List β} :
    ∀ {as : List α} {bs : List β}, as.length = bs.length →
      (Aligned R (p :: (as ++ cs)) (q :: (bs ++ ds)) ↔ Aligned R (as ++ p :: cs) (bs ++ q :: ds))
  | [], [], _ => Iff.rfl
  | [], _ :: _, h | _ :: _, [], h => by simp at h
  | c :: as, e :: bs, h => by
    have ih := middle (R := R) (p := p) (q := q) (cs := cs) (ds := ds) (Nat.succ.inj h)
    constructor
    · intro m
      cases m with
      | cons one m => cases m with
        | cons two m => exact .cons two (ih.mp (.cons one m))
    · intro m
      cases m with
      | cons two m =>
        cases ih.mpr m with
        | cons one m => exact .cons one (.cons two m)

private theorem Here.aside (h : Here k slots Δ δ ((i, ty) :: Γ) (x :: ρ) t) :
    Here k slots ((i, ty) :: Δ) (x :: δ) Γ ρ t := by
  obtain ⟨⟨lanes, live, low⟩, long, room⟩ := h
  exact ⟨⟨lanes, (middle (Nat.succ.inj long)).mp live, low⟩, Nat.succ.inj long, room⟩

private theorem Here.back (h : Here k slots ((i, ty) :: Δ) (x :: δ) Γ ρ t) :
    Here k slots Δ δ Γ ρ t ∧ t.locals[i]? = some (word x) := by
  obtain ⟨⟨lanes, live, low⟩, long, room⟩ := h
  cases (middle long).mpr live with
  | cons one rest => exact ⟨⟨⟨lanes, rest, low⟩, long, room⟩, one.2⟩

-- The results about arithmetic speak of a state whose operands are pushed.
private theorem settle {ops : List Op} {top : List Word} {r : Result}
    (here : Here k slots Δ δ Γ ρ t) (at' : t.stack = top)
    (old : Gives bare ops { { t with stack := st } with stack := top }
      (Post slots (Γ ++ Δ) (ρ ++ δ) { t with stack := st } ty) r)
    (quiet : calm ops = true) :
    Tells M free (ups ops) t [] (Left k slots Δ δ Γ ρ st t.depth ty) r := by
  subst at'
  refine (lift old quiet).maps fun v u ⟨good, top, depth, frame⟩ => ⟨good, top, depth, frame, here.long, ?_⟩
  rw [depth]; exact here.room

private theorem arms {test : Bool} {yes no : List Ins} {ok ok' : α → State → Prop} {r}
    (top : t.stack = word (.b test) :: st)
    (arm : Tells M free (if test then yes else no) { t with stack := [] } w ok' r)
    (post : ∀ y u, ok' y u → ∃ x, u.stack = [word x] ∧ Good ty x ∧
      ok y { u with stack := word x :: st }) :
    Tells M free [.arms (some (tag ty)) yes no] t w ok r := by
  have go {g g'} (run : Walks M (if test then yes else no) { t with stack := [] } g)
      (next : joined [tag ty] st g = some g') :
      Walks M [.arms (some (tag ty)) yes no] t g' := by
    obtain ⟨k, steps⟩ := run
    refine ⟨k+1, ?_⟩
    rintro (_|n) hn
    · omega
    have chosen := steps n (by omega)
    cases test <;> simp [perform, onward, act, top, word] at chosen ⊢ <;>
      simp [chosen, next]
  cases arm with
  | fail run status wrote => exact .fail (go run rfl) status wrote
  | limit may run hit => exact .limit may (go run rfl) hit
  | @done y u run fine wrote =>
    obtain ⟨x, one, good, fine⟩ := post _ _ fine
    exact .done (go run (by simp [joined, one, goodLane good, guard])) fine wrote

private theorem keep (here : Here k slots Δ δ Γ ρ t) (good : Good ty x)
    (top : t.stack = word x :: st) (slot : slots[i]? = some (tag ty))
    (fresh : i ∉ (Γ ++ Δ).map Prod.fst) :
    ∃ u, Walks M [.op (.setLocal i)] t (.next u) ∧
      Adds t.history.reverse u.history.reverse [] ∧
      Here k slots Δ δ ((i, ty) :: Γ) (x :: ρ) u ∧ u.stack = st ∧ u.depth = t.depth := by
  obtain ⟨u, run, frame, stack, depth⟩ := store (m := bare) (s := { t with stack := st })
    here.frame good slot fresh
  have same : { { t with stack := st } with stack := word x :: st } = t := by rw [← top]
  rw [show ({ t with stack := st } : State).stack = st from rfl, same] at run
  obtain ⟨run, silent⟩ := carriedRun (M := M) run
  refine ⟨u, run, silent, ⟨frame, congrArg Nat.succ here.long, ?_⟩, stack, depth⟩
  rw [depth]; exact here.room

private theorem Site.free_iff {S : Site} (known : S.slots = some slots) {Γ : Context}
    (h : S.free Γ i ty = true) : slots[i]? = some (tag ty) ∧ i ∉ Γ.map Prod.fst := by
  simpa [Site.free, Site.holds, known] using h

private theorem Site.scratch_iff {S : Site} (known : S.slots = some slots) {Γ : Context}
    (h : S.scratch Γ = true) : ∀ k, S.way = some k → Scratch slots Γ k := by
  intro k eq j low high
  simp only [Site.scratch, eq, Bool.and_eq_true] at h
  obtain ⟨⟨a, b⟩, c⟩ := h
  rcases (by omega : j = k ∨ j = k + 1 ∨ j = k + 2) with rfl | rfl | rfl
  · exact Site.free_iff known a
  · exact Site.free_iff known b
  · exact Site.free_iff known c

private theorem calmArith (way : Way) (op : ArithOp) : calm (arithCode way op) = true := by
  cases way <;> cases op <;> rfl

private theorem calmNeg (way : Way) : calm (negCode way) = true := by cases way <;> rfl

private theorem upsAppend : ∀ a b : List Op, ups (a ++ b) = ups a ++ ups b
  | [], _ => rfl
  | x :: rest, b => by simp only [List.cons_append, ups, upsAppend rest b]

private theorem zeros (ts : List Ty) : (ts.map tag).map zeroOf = ts.map freshWord := by
  induction ts with
  | nil => rfl
  | cons t ts ih => cases t <;> simp only [List.map_cons, ih] <;> rfl

private theorem walkCall {f : Nat} {params : List Ty} {ret : Ty} {locals : List Ty}
    {body : List Ins} {vs : Env} (s : State) (low : 7 ≤ M.imports)
    (code : M.funcs[f]? = some ⟨params.map tag, tag ret, (ret :: locals).map tag, body⟩)
    (given : Aligned Good params vs) {g g' : Go}
    (inside : Walks M body (newFrame s vs (ret :: locals)) g)
    (next : (match g with
      | .stop o => some (Go.stop o)
      | .jump .. => none
      | .next frame => match frame.stack with
        | [v] => if laneOf v = tag ret then
            some (.next ⟨s.locals, v :: s.stack, frame.depth, frame.history⟩) else none
        | _ => none) = some g') :
    Walks M [.op (.call (M.imports + f))]
      { s with stack := (vs.map word).reverse ++ s.stack } g' := by
  obtain ⟨k, hk⟩ := inside
  refine ⟨k+1, ?_⟩
  rintro (_|n) h
  · omega
  have len : params.length = (vs.map word).reverse.length := by
    simpa using congrArg List.length (argLane given).symm
  have taken : (((vs.map word).reverse ++ s.stack).take params.length).reverse = vs.map word := by
    rw [len, List.take_left, List.reverse_reverse]
  have rest : ((vs.map word).reverse ++ s.stack).drop params.length = s.stack := by
    rw [len, List.drop_left]
  change act M (perform M n) _ (.op (.call (M.imports + f))) = some g'
  have a : ¬ M.imports + f < 7 := by omega
  have b : ¬ M.imports + f < M.imports := by omega
  have c : M.imports + f - M.imports = f := by omega
  have run := hk n (by omega)
  unfold newFrame at run
  simp only [act, a, b, c, ↓reduceIte, code, Option.bind_some, called, List.length_map, taken,
    argLane given, nowWords_eq, nowNat_eq, zeros, BitVec.ofNat_toNat, BitVec.setWidth_eq, run,
    Option.bind_eq_bind, guard, pure, rest]
  cases g with
  | stop o => exact next
  | jump => contradiction
  | next frame =>
    simp only at next ⊢
    split at next
    · split at next
      · rename_i eq lane
        try rw [eq]
        simp only [lane, ↓reduceIte, Option.bind_some]
        exact next
      · contradiction
    · contradiction

/-- A call returns with the result, or goes too deep when the ranks do not
    exclude it. `r` is the room of the function that is called. -/
private theorem calling {f : Nat} {params : List Ty} {ret : Ty} {locals : List Ty}
    {body : List Ins} {vs : Env} {res : Nat} {r : Result} (low : 7 ≤ M.imports)
    (code : M.funcs[f]? = some ⟨params.map tag, tag ret, (ret :: locals).map tag,
      ups enter ++ (body ++ ups (leave ++ [.get params.length]))⟩)
    (given : Aligned Good params vs) (room : s.depth.toNat + k ≤ 256)
    (allowed : (free ∧ res = 0) ∨ res < k)
    (inside : ∀ t, Here res ((params ++ ret :: locals).map tag) [] [] (paramCtx params) vs t →
      Tells M free body t w (fun v u => Good ret v ∧ u.stack = t.stack ∧ u.depth = t.depth ∧
        u.locals[params.length]? = some (word v)) r) :
    Tells M free [.op (.call (M.imports + f))]
      { s with stack := (vs.map word).reverse ++ s.stack } w
      (fun v u => Good ret v ∧ u.stack = word v :: s.stack ∧ u.depth = s.depth ∧
        u.locals = s.locals) r := by
  let base := newFrame s vs (ret :: locals)
  have plus : (s.depth + 1).toNat = s.depth.toNat + 1 := by
    rw [BitVec.toNat_add]
    change (s.depth.toNat + 1) % 2^32 = _
    exact Nat.mod_eq_of_lt (by omega)
  have lengths : (paramCtx params).length = vs.length := by
    have := congrArg List.length (argLane given)
    simpa [paramCtx] using this.symm
  by_cases h : (s.depth + 1).toNat ≤ 256
  · obtain ⟨pre, silent⟩ := carriedRun (M := M) (entered bare base h)
    have start := initFrame given s (ret :: locals) h
    have here : Here res ((params ++ ret :: locals).map tag) [] [] (paramCtx params) vs
        { base with depth := s.depth + 1 } := by
      refine ⟨?_, lengths, ?_⟩
      · rw [List.append_nil, List.append_nil]; exact start
      · change (s.depth + 1).toNat + res ≤ 256
        rcases allowed with ⟨_, rfl⟩ | lt <;> omega
    cases inside _ here with
    | fail run status wrote =>
      exact .fail (walkCall s low code given (pre.chain (run.sticky _)) rfl) status
        (Adds.trans (w := []) silent wrote)
    | limit may run hit =>
      exact .limit may (walkCall s low code given (pre.chain (run.sticky _)) rfl) hit
    | @done v t run post wrote =>
      obtain ⟨good, stack, depth, read⟩ := post
      change t.stack = [] at stack
      obtain ⟨last, quiet⟩ := carriedRun (M := M) (epilogue (m := bare) read)
      refine .done (t := ⟨s.locals, word v :: s.stack, t.depth - 1, t.history⟩)
        (walkCall s low code given (pre.chain (run.chain last)) ?_) ⟨good, rfl, ?_, rfl⟩
        (Adds.trans (w := []) silent wrote)
      · simp [carried, stack, goodLane good]
      · change t.depth - 1 = s.depth
        rw [depth]
        change s.depth + 1 - 1 = s.depth
        rw [BitVec.add_sub_cancel]
  · have may : free := by
      rcases allowed with ⟨may, _⟩ | lt
      · exact may
      · omega
    obtain ⟨o, refusal, hit⟩ := refusedEntry bare base
      (show (s.depth + 1).toNat = 257 by omega)
    exact .limit may
      (walkCall s low code given ((carriedRun (M := M) refusal).1.sticky _) rfl) hit

/-- Nothing but the events differs. -/
private def Quiet (s t : State) : Prop :=
  t.stack = s.stack ∧ t.locals = s.locals ∧ t.depth = s.depth

private theorem Here.moved (h : Here k slots Δ δ Γ ρ s) (q : Quiet s t) :
    Here k slots Δ δ Γ ρ t := by
  obtain ⟨_, locals, depth⟩ := q
  refine ⟨?_, h.long, by rw [depth]; exact h.room⟩
  have := h.frame
  unfold Frame at this ⊢
  rw [locals, depth]
  exact this

private theorem still (s : State) : Walks M [] s (.next s) :=
  ⟨1, by rintro (_|n) h; · omega
         · rfl⟩

private theorem Adds.cast {p q : List Event} (h : Adds p q w)
    (same : ∀ e, stream e w = stream e v) : Adds p q v := fun e => by rw [h e, same e]

private theorem Adds.event (h : List Event) (e : Event) :
    Adds h.reverse (e :: h).reverse (chunk e) := fun err => by
  rw [List.reverse_cons, heardAppend, streamAppend]
  simp [heard]

private theorem streamOne (e err : Bool) (p q : List Nat) :
    stream e ([(err, p)] ++ [(err, q)]) = stream e [(err, p ++ q)] := by
  cases e <;> cases err <;> simp [stream]

private theorem streamNil (e err : Bool) : stream e [] = stream e [(err, [])] := by
  cases e <;> cases err <;> rfl

private theorem unpack : ∀ bytes : List Nat, bytes.all (· < 256) = true →
    lowBytes bytes.length (packed bytes) = bytes
  | [], _ => rfl
  | b :: bs, h => by
    simp only [List.all_cons, Bool.and_eq_true, decide_eq_true_eq] at h
    have low : (b + 256 * packed bs) % 256 = b := by omega
    have high : (b + 256 * packed bs) / 256 = packed bs := by omega
    simp only [List.length_cons, lowBytes, packed, low, high, unpack bs h.2]

private theorem packedBelow : ∀ bytes : List Nat, bytes.all (· < 256) = true →
    packed bytes < 256 ^ bytes.length
  | [], _ => by decide
  | b :: bs, h => by
    simp only [List.all_cons, Bool.and_eq_true, decide_eq_true_eq] at h
    have := packedBelow bs h.2
    simp only [packed, List.length_cons, Nat.pow_succ]
    omega

private theorem countFacts : ∀ err : Bool, ∀ n < 8,
    let c := BitVec.ofInt 32 (16 * stderrBit err + ((n + 1 : Nat) : Int))
    printCount c.toInt = true ∧ decide (16 ≤ c.toInt) = err ∧ c.toInt.toNat % 16 = n + 1 := by
  decide

private theorem oneWord (nine : M.imports = 9) (err : Bool) (bytes : List Nat) (s : State)
    (some' : bytes ≠ []) (few : bytes.length ≤ 8) (small : bytes.all (· < 256) = true) :
    ∃ t, Walks M [.op (.c64 (BitVec.ofNat 64 (packed bytes)).toInt),
        .op (.c32 (16 * stderrBit err + bytes.length)), .op (.call 7)] s (.next t) ∧
      Adds s.history.reverse t.history.reverse [(err, bytes)] ∧ Quiet s t := by
  let c := BitVec.ofInt 32 (16 * stderrBit err + bytes.length)
  let e : Event := ⟨7, [(BitVec.ofNat 64 (packed bytes)).toInt, c.toInt], none⟩
  obtain ⟨m, eq⟩ : ∃ m, bytes.length = m + 1 := by
    cases bytes with
    | nil => contradiction
    | cons b bs => exact ⟨bs.length, rfl⟩
  obtain ⟨valid, side, count⟩ := countFacts err m (by omega)
  rw [← eq] at valid side count
  refine ⟨{ s with history := e :: s.history }, ⟨1, ?_⟩, ?_, rfl, rfl, rfl⟩
  · rintro (_|n) h
    · omega
    have valid' : printCount c.toInt = true := valid
    simp [perform, onward, act, flat, step, put, nine, nowEvent_eq, guard, c, e] at valid' ⊢
    simp [valid']
  · refine (Adds.event s.history e).cast fun err' => ?_
    have low : packed bytes < 2 ^ 64 :=
      Nat.lt_of_lt_of_le (packedBelow bytes small)
        (Nat.le_trans (Nat.pow_le_pow_right (by decide) few) (by decide))
    have side' : decide (16 ≤ c.toInt) = err := side
    have count' : c.toInt.toNat % 16 = bytes.length := count
    simp only [chunk, e, side', count', BitVec.ofInt_toInt, BitVec.toNat_ofNat,
      Nat.mod_eq_of_lt low, unpack bytes small]

private theorem literalRun (nine : M.imports = 9) (err : Bool) : ∀ fuel bytes (s : State),
    bytes.length ≤ fuel → bytes.all (· < 256) = true →
    ∃ t, Walks M (literal err fuel bytes) s (.next t) ∧
      Adds s.history.reverse t.history.reverse [(err, bytes)] ∧ Quiet s t
  | 0, [], s, _, _ | _ + 1, [], s, _, _ =>
    ⟨s, still s, (Adds.same rfl).cast fun e => streamNil e err, rfl, rfl, rfl⟩
  | 0, _ :: _, _, long, _ => by simp at long
  | fuel + 1, b :: bs, s, long, small => by
    have halves := List.take_append_drop 8 (b :: bs)
    rw [← halves, List.all_append, Bool.and_eq_true] at small
    obtain ⟨t, run, wrote, q⟩ := oneWord nine err ((b :: bs).take 8) s (by simp)
      (by rw [List.length_take]; omega) small.1
    obtain ⟨u, run', wrote', q'⟩ := literalRun nine err fuel ((b :: bs).drop 8) t
      (by rw [List.length_drop]; simp only [List.length_cons] at long ⊢; omega) small.2
    refine ⟨u, run.chain run', (wrote.trans wrote').cast fun e => ?_, q'.1.trans q.1,
      q'.2.1.trans q.2.1, q'.2.2.trans q.2.2⟩
    rw [streamOne, halves]

/-- The text of the parts, with the numbers that the locals hold. -/
def spoken (locals : List Word) : List Part → Option (List Nat)
  | [] => some []
  | .inl bytes :: rest => (spoken locals rest).map (bytes ++ ·)
  | .inr i :: rest =>
    match locals[i]? with
    | some (.i64 n) => (spoken locals rest).map (digits n.toInt ++ ·)
    | _ => none

private theorem spokenAppend (locals : List Word) (q : List Part) : ∀ p,
    spoken locals (p ++ q) = (spoken locals p).bind fun a => (spoken locals q).map (a ++ ·)
  | [] => by cases h : spoken locals q <;> simp [spoken, h]
  | .inl bytes :: rest => by
    simp only [List.cons_append, spoken, spokenAppend locals q rest]
    cases spoken locals rest <;> cases spoken locals q <;> simp
  | .inr i :: rest => by
    simp only [List.cons_append, spoken, spokenAppend locals q rest]
    split
    · cases spoken locals rest <;> cases spoken locals q <;> simp
    · rfl

private theorem spokenGlue (locals : List Word) : ∀ p, spoken locals (glue p) = spoken locals p
  | [] => rfl
  | .inr i :: rest => by simp only [glue, spoken, spokenGlue locals rest]
  | .inl a :: rest => by
    have ih := spokenGlue locals rest
    simp only [glue]
    split
    · rename_i b more eq
      rw [eq] at ih
      simp only [spoken, ← ih]
      cases spoken locals more <;> simp
    · simp only [spoken, ih]

private theorem streamFacts : ∀ err : Bool,
    let c := BitVec.ofInt 32 (stderrBit err)
    (c = 0 ∨ c = 1) ∧ decide (c.toInt = 1) = err := by decide

private theorem writeRun (nine : M.imports = 9) (err : Bool) : ∀ parts bytes (s : State),
    clean parts = true → spoken s.locals parts = some bytes →
    ∃ t, Walks M (write err parts) s (.next t) ∧
      Adds s.history.reverse t.history.reverse [(err, bytes)] ∧ Quiet s t
  | [], bytes, s, _, h => by
    cases h
    exact ⟨s, still s, (Adds.same rfl).cast fun e => streamNil e err, rfl, rfl, rfl⟩
  | .inl a :: rest, bytes, s, ok, h => by
    simp only [clean, Bool.and_eq_true] at ok
    simp only [spoken, Option.map_eq_some_iff] at h
    obtain ⟨more, h, rfl⟩ := h
    obtain ⟨t, run, wrote, q⟩ := literalRun nine err a.length a s (Nat.le_refl _) ok.1
    obtain ⟨u, run', wrote', q'⟩ := writeRun nine err rest more t ok.2 (by rw [q.2.1]; exact h)
    exact ⟨u, run.chain run', (wrote.trans wrote').cast fun e => streamOne e err a more,
      q'.1.trans q.1, q'.2.1.trans q.2.1, q'.2.2.trans q.2.2⟩
  | .inr i :: rest, bytes, s, ok, h => by
    simp only [spoken] at h
    split at h
    · rename_i n found
      simp only [Option.map_eq_some_iff] at h
      obtain ⟨more, h, rfl⟩ := h
      let c := BitVec.ofInt 32 (stderrBit err)
      let e : Event := ⟨8, [n.toInt, c.toInt], none⟩
      let t : State := { s with history := e :: s.history }
      obtain ⟨valid, side⟩ := streamFacts err
      have run : Walks M [.op (.get i), .op (.c32 (stderrBit err)), .op (.call 8)] s
          (.next t) := by
        refine ⟨1, ?_⟩
        rintro (_|k) h
        · omega
        simp [perform, onward, act, flat, step, put, nine, nowEvent_eq, found, guard, pure,
          t, e, c]
        rw [ite_eq_left (show BitVec.ofInt 32 (stderrBit err) = 0#32 ∨
          BitVec.ofInt 32 (stderrBit err) = 1#32 from valid)]
        rfl
      have wrote : Adds s.history.reverse t.history.reverse [(err, digits n.toInt)] := by
        refine (Adds.event s.history e).cast fun err' => ?_
        have side' : decide (c.toInt = 1) = err := side
        simp only [chunk, e, side']
      obtain ⟨u, run', wrote', q'⟩ := writeRun nine err rest more t ok h
      exact ⟨u, run.chain run', (wrote.trans wrote').cast fun e => streamOne e err _ more,
        q'.1, q'.2.1, q'.2.2⟩
    · contradiction

private theorem parted {x : Said α} {f : α → Said β} {r w} (h : andThen x f = some (r, w)) :
    (∃ c, x = some (.error c, w) ∧ r = .error c) ∨
      ∃ a u v, x = some (.ok a, u) ∧ f a = some (r, v) ∧ w = u ++ v := by
  unfold andThen at h
  split at h
  · contradiction
  · cases h; exact .inl ⟨_, rfl, rfl⟩
  · obtain ⟨p, found, eq⟩ := Option.map_eq_some_iff.mp h
    cases eq
    exact .inr ⟨_, _, _, rfl, found, rfl⟩

private theorem toldAll {a r : Except Fault α} {w u : Written} (h : tell a w = some (r, u)) :
    r = a ∧ u = w := by
  cases h; exact ⟨rfl, rfl⟩

/-- The value that the code of a block leaves. -/
private def Ends (ρ : Env) : End → Val → Prop
  | .value v, u => u = v
  | .past ρ', u => u = .i 0 ∧ ∃ more, ρ' = more ++ ρ
  | _, _ => False

private theorem Ends.under {ρ v e u} (h : Ends (v :: ρ) e u) : Ends ρ e u := by
  match e, h with
  | .value _, h => exact h
  | .past _, ⟨a, more, b⟩ => exact ⟨a, more ++ [v], by simp [b]⟩

/-- Every function of the program is in the module, with the code that `framed`
    gives for some choice of locals. -/
structure Linked (W : World) (M : CoreBytes.Program) (free : Prop) : Prop where
  base : M.imports = W.base
  low : 7 ≤ W.base
  loose : W.ranks = none → free
  each : ∀ f fd, W.P[f]? = some fd → ∃ S extra rt, S.room = W.rank f ∧
    framed W S fd extra = some rt ∧ M.funcs[f]? = some rt

private structure Follows (W : World) (M : CoreBytes.Program) (free : Prop) (n : Nat) :
    Prop where
  expr : ∀ {ρ e r w}, say W.P n ρ e = some (r, w) → ∀ {S slots Δ δ Γ i x},
    S.slots = some slots → expr W S Δ Γ i e = some x → ∀ s, Here S.room slots Δ δ Γ ρ s →
    Tells M free x.ops s w (Left S.room slots Δ δ Γ ρ s.stack s.depth x.ty) r
  args : ∀ {ρ es r w}, sayArgs W.P n ρ es = some (r, w) → ∀ {S slots Δ δ Γ i x},
    S.slots = some slots → args W S Δ Γ i es = some x → ∀ s, Here S.room slots Δ δ Γ ρ s →
    Tells M free x.ops s w (fun vs t => Aligned Good x.ty vs ∧
      t.stack = (vs.map word).reverse ++ s.stack ∧ t.depth = s.depth ∧
      Here S.room slots Δ δ Γ ρ t) r
  all : ∀ {ρ c qs r w}, sayAll W.P n c ρ qs = some (r, w) → (c = 1 ∨ c = 2) →
    ∀ {S slots Γ i x},
    S.slots = some slots → demands W S Γ i c qs = some x → ∀ s, Here S.room slots [] [] Γ ρ s →
    Tells M free x.ops s w (fun _ t => t.stack = s.stack ∧ t.depth = s.depth ∧
      Here S.room slots [] [] Γ ρ t) r
  parts : ∀ {ρ ps r w}, sayParts W.P n ρ ps = some (r, w) → ∀ {S slots Δ δ Γ i x},
    S.slots = some slots → numbers W S Δ Γ i ps = some x → ∀ s, Here S.room slots Δ δ Γ ρ s →
    Tells M free x.ops s w (fun bytes t => spoken t.locals x.ty = some bytes ∧
      t.stack = s.stack ∧ t.depth = s.depth ∧ Here S.room slots Δ δ Γ ρ t) r
  body : ∀ {ρ t r w}, sayBody W.P n ρ t = some (r, w) → ∀ {S slots Γ i x},
    S.slots = some slots → talk W S Γ i t = some x → ∀ s, Here S.room slots [] [] Γ ρ s →
    Tells M free x.ops s w (fun e t => ∃ v, Ends ρ e v ∧
      Left S.room slots [] [] Γ ρ s.stack s.depth x.ty v t) r

private theorem pushed {t : State} {v : Val} (h : Left k slots Δ δ Γ ρ st d ty v t) :
    t.stack = word v :: st := h.top

-- After an instruction that only pushes or replaces operands.
private theorem basic {ops : List Op} {top : List Word} {r : Result}
    (here : Here k slots Δ δ Γ ρ t) (at' : t.stack = top) (depth : t.depth = d)
    (old : Gives bare ops { { t with stack := st } with stack := top }
      (Pushed { t with stack := st } ty) r) (quiet : calm ops = true) :
    Tells M free (ups ops) t [] (Left k slots Δ δ Γ ρ st d ty) r := by
  subst depth
  exact settle here at' (fromPush here.frame old) quiet

private theorem demandCarried (s : State) {c : Nat} (known : c = 1 ∨ c = 2) (b : Bool)
    (top : s.stack = word (.b b) :: st) :
    if b then ∃ t, Walks M (ups (demandCode c)) s (.next t) ∧
        Adds s.history.reverse t.history.reverse [] ∧ t = { s with stack := st }
    else ∃ o, Walks M (ups (demandCode c)) s (.stop o) ∧
        Adds s.history.reverse o.events [] ∧ o.status = .contract c := by
  have same : { { s with stack := st } with stack := word (.b b) :: st } = s := by rw [← top]
  have run := demandRun bare { s with stack := st } known b
  rw [show ({ s with stack := st } : State).stack = st from rfl, same] at run
  obtain ⟨go, silent⟩ := carriedRun (M := M) run
  cases b
  · exact ⟨_, go, silent, rfl⟩
  · exact ⟨_, go, silent, rfl⟩

private theorem Tells.bare {ops : List Ins} {ok : α → State → Prop} {r}
    (h : Tells M free ops s [] ok r) (t : List Ins) (eq : ops = t) : Tells M free t s [] ok r :=
  eq ▸ h

-- The value goes to a local of its own and the rest runs with it in scope.
private theorem binds {ok : α → State → Prop} {r : Except Fault α} {S : Site}
    (known : S.slots = some slots) (free' : S.free (Γ ++ Δ) i ty = true)
    (l : Left k slots Δ δ Γ ρ st d ty x t)
    (rest : ∀ u, Here k slots Δ δ ((i, ty) :: Γ) (x :: ρ) u → u.stack = st → u.depth = d →
      Tells M free b u w ok r) :
    Tells M free (.op (.setLocal i) :: b) t w ok r := by
  obtain ⟨slot, fresh⟩ := Site.free_iff known free'
  obtain ⟨u, run, silent, here, stack, depth⟩ := keep (M := M) l.here l.good l.top slot fresh
  exact Tells.after (a := [.op (.setLocal i)]) (w := []) run silent
    (rest u here stack (depth.trans l.depth))

private theorem Left.drop {t' : State} {i' : Nat} {ty' : Ty} {x' : Val}
    (l : Left k slots Δ δ ((i', ty') :: Γ) (x' :: ρ) st d ty x t') :
    Left k slots Δ δ Γ ρ st d ty x t' := ⟨l.good, l.top, l.depth, l.here.drop⟩

-- Both arms of an `if` with a value.
private theorem chooses {test : Bool} {yes no : List Ins} {ok : α → Val → Prop}
    {r : Except Fault α}
    (l : Left k slots Δ δ Γ ρ st d .bool (.b test) t)
    (arm : ∀ u, Here k slots Δ δ Γ ρ u → Tells M free (if test then yes else no) u w
      (fun y u' => ∃ v, ok y v ∧ Left k slots Δ δ Γ ρ u.stack u.depth ty v u') r) :
    Tells M free [.arms (some (tag ty)) yes no] t w
      (fun y u' => ∃ v, ok y v ∧ Left k slots Δ δ Γ ρ st d ty v u') r := by
  refine arms l.top (arm _ (l.here.with [])) ?_
  rintro y u ⟨v, fine, left⟩
  exact ⟨v, left.top, left.good, v, fine, left.good, rfl, left.depth.trans l.depth,
    left.here.with _⟩

private theorem plain {ops : List Ins} {r : Result}
    (h : Tells M free ops s w (fun y u' => ∃ v, y = v ∧ Left k slots Δ δ Γ ρ st d ty v u') r) :
    Tells M free ops s w (Left k slots Δ δ Γ ρ st d ty) r :=
  h.maps fun _ _ ⟨_, eq, l⟩ => eq ▸ l

private theorem wrap {ops : List Ins} {r : Result}
    (h : Tells M free ops s w (Left k slots Δ δ Γ ρ st d ty) r) :
    Tells M free ops s w (fun y u' => ∃ v, y = v ∧ Left k slots Δ δ Γ ρ st d ty v u') r :=
  h.maps fun _ _ l => ⟨_, rfl, l⟩

private theorem follow {W : World} (linked : Linked W M free) : ∀ n, Follows W M free n
  | 0 => by constructor <;> intros <;> contradiction
  | n + 1 => by
    have ih := follow linked n
    constructor
    case expr =>
      intro ρ e r w h S slots Δ δ Γ i x known made s here
      have true' : ∀ {t : State} {st d} (b : Bool), Here S.room slots Δ δ Γ ρ t →
          t.stack = st → t.depth = d →
          Tells M free [.op (.c32 (if b then 1 else 0))] t []
            (Left S.room slots Δ δ Γ ρ st d .bool) (.ok (.b b)) := by
        intro t st d b here at' depth
        exact basic (ops := [.c32 (if b then 1 else 0)]) here at' depth (pushB bare { t with stack := st } b) rfl
      cases e with
      | intLit n =>
        simp only [say] at h
        simp only [expr, fitting, decide_eq_true_eq] at made
        split at h
        · rename_i fine
          split at made
          · cases made
            obtain ⟨rfl, rfl⟩ := toldAll h
            exact basic (ops := [.c64 n]) here rfl rfl (pushI bare _ n fine) rfl
          · contradiction
        · contradiction
      | boolLit b =>
        simp only [say] at h
        simp only [expr, Option.some.injEq] at made
        subst made
        obtain ⟨rfl, rfl⟩ := toldAll h
        exact true' b here rfl rfl
      | var j =>
        simp only [say] at h
        simp only [expr, Option.map_eq_some_iff] at made
        obtain ⟨p, found, rfl⟩ := made
        split at h
        · contradiction
        · rename_i v read
          obtain ⟨rfl, rfl⟩ := toldAll h
          have at1 : (Γ ++ Δ)[j]? = some (p.1, p.2) := by
            rw [List.getElem?_append_left (List.getElem?_eq_some_iff.mp found).1]; exact found
          have at2 : (ρ ++ δ)[j]? = some v := by
            rw [List.getElem?_append_left (List.getElem?_eq_some_iff.mp read).1]; exact read
          exact settle (ops := [.get p.1]) here rfl (localRead here.frame at1 at2) rfl
      | arith op a b =>
        simp only [say] at h
        simp only [expr, Option.bind_eq_some_iff] at made
        obtain ⟨x, mx, y, my, made⟩ := made
        split at made
        case isFalse => contradiction
        rename_i side
        cases made
        replace h := parted h
        rcases h with ⟨c, l, rfl⟩ | ⟨v, u1, u2, l, h, rfl⟩
        · exact (ih.expr l known mx s here).ends _
        refine (ih.expr l known mx s here).then fun t1 l1 => ?_
        replace h := parted h
        rcases h with ⟨c, m, rfl⟩ | ⟨v', u3, u4, m, h, rfl⟩
        · exact (ih.expr m known my t1 l1.here).ends _
        refine (ih.expr m known my t1 l1.here).then fun t2 l2 => ?_
        unfold sayArith at h
        split at h
        · split at h
          · rename_i good
            obtain ⟨rfl, rfl⟩ := toldAll h
            have := settle (M := M) (free := free) (st := s.stack) l2.here
              (l2.top.trans (congrArg _ l1.top))
              (arithRun op _ _ good.1 good.2 (l2.here.with s.stack).frame
                (Site.scratch_iff known side.2.2)) (calmArith _ _)
            rwa [l2.depth, l1.depth] at this
          · contradiction
        · contradiction
      | cmp op a b =>
        simp only [say] at h
        simp only [expr, Option.bind_eq_some_iff] at made
        obtain ⟨x, mx, y, my, made⟩ := made
        split at made
        case isFalse => contradiction
        rename_i side
        cases made
        replace h := parted h
        rcases h with ⟨c, l, rfl⟩ | ⟨v, u1, u2, l, h, rfl⟩
        · exact (ih.expr l known mx s here).ends _
        refine (ih.expr l known mx s here).then fun t1 l1 => ?_
        replace h := parted h
        rcases h with ⟨c, m, rfl⟩ | ⟨v', u3, u4, m, h, rfl⟩
        · exact (ih.expr m known my t1 l1.here).ends _
        refine (ih.expr m known my t1 l1.here).then fun t2 l2 => ?_
        have top := l2.top.trans (congrArg _ l1.top)
        have depth := l2.depth.trans l1.depth
        have g1 := l1.good
        have g2 := l2.good
        rw [← side.1] at g2
        unfold sayCmp at h
        split at h
        · obtain ⟨rfl, rfl⟩ := toldAll h
          cases eq : x.ty with
          | bool => rw [eq] at g1; contradiction
          | int =>
            rw [eq] at g1 g2
            exact basic (ops := [.simple (cmpByte .int op)]) l2.here top depth (compareI bare _ op _ _ g1 g2) rfl
        · split at h
          · rename_i eqOp
            obtain ⟨rfl, rfl⟩ := toldAll h
            cases eq : x.ty with
            | int => rw [eq] at g1; contradiction
            | bool =>
              exact basic (ops := [.simple (cmpByte .bool op)]) l2.here top depth
                (compareB bare _ op _ _ (by rcases eqOp with rfl | rfl <;> trivial)) rfl
          · contradiction
        · contradiction
      | neg a =>
        simp only [say] at h
        simp only [expr, Option.bind_eq_some_iff] at made
        obtain ⟨x, mx, made⟩ := made
        split at made
        case isFalse => contradiction
        rename_i side
        cases made
        replace h := parted h
        rcases h with ⟨c, l, rfl⟩ | ⟨v, u1, u2, l, h, rfl⟩
        · exact (ih.expr l known mx s here).ends _
        refine (ih.expr l known mx s here).then fun t1 l1 => ?_
        unfold sayNeg at h
        split at h
        · split at h
          · rename_i good
            obtain ⟨rfl, rfl⟩ := toldAll h
            have := settle (M := M) (free := free) (st := s.stack) l1.here l1.top
              (negRun _ good (l1.here.with s.stack).frame (Site.scratch_iff known side.2))
              (calmNeg _)
            rwa [l1.depth] at this
          · contradiction
        · contradiction
      | not a =>
        simp only [say] at h
        simp only [expr, Option.bind_eq_some_iff] at made
        obtain ⟨x, mx, made⟩ := made
        split at made
        case isFalse => contradiction
        cases made
        replace h := parted h
        rcases h with ⟨c, l, rfl⟩ | ⟨v, u1, u2, l, h, rfl⟩
        · exact (ih.expr l known mx s here).ends _
        refine (ih.expr l known mx s here).then fun t1 l1 => ?_
        replace h := chose h
        rcases h with ⟨rfl, h⟩ | ⟨rfl, h⟩ <;> obtain ⟨rfl, rfl⟩ := toldAll h
        · exact basic (ops := [.simple 69]) l1.here l1.top l1.depth (invert bare _ true) rfl
        · exact basic (ops := [.simple 69]) l1.here l1.top l1.depth (invert bare _ false) rfl
      | and a b =>
        simp only [say] at h
        simp only [expr, Option.bind_eq_some_iff] at made
        obtain ⟨x, mx, y, my, made⟩ := made
        split at made
        case isFalse => contradiction
        rename_i side
        cases made
        replace h := parted h
        rcases h with ⟨c, l, rfl⟩ | ⟨v, u1, u2, l, h, rfl⟩
        · exact (ih.expr l known mx s here).ends _
        refine (ih.expr l known mx s here).then fun t1 l1 => ?_
        rw [side.1] at l1
        replace h := chose h
        rcases h with ⟨rfl, h⟩ | ⟨rfl, h⟩
        · refine plain (chooses (ty := .bool) l1 fun u hu => wrap ?_)
          have := ih.expr h known my u hu
          rwa [side.2] at this
        · obtain ⟨rfl, rfl⟩ := toldAll h
          exact plain (chooses (ty := .bool) l1 fun u hu => wrap (true' false hu rfl rfl))
      | or a b =>
        simp only [say] at h
        simp only [expr, Option.bind_eq_some_iff] at made
        obtain ⟨x, mx, y, my, made⟩ := made
        split at made
        case isFalse => contradiction
        rename_i side
        cases made
        replace h := parted h
        rcases h with ⟨c, l, rfl⟩ | ⟨v, u1, u2, l, h, rfl⟩
        · exact (ih.expr l known mx s here).ends _
        refine (ih.expr l known mx s here).then fun t1 l1 => ?_
        rw [side.1] at l1
        replace h := chose h
        rcases h with ⟨rfl, h⟩ | ⟨rfl, h⟩
        · obtain ⟨rfl, rfl⟩ := toldAll h
          exact plain (chooses (ty := .bool) l1 fun u hu => wrap (true' true hu rfl rfl))
        · refine plain (chooses (ty := .bool) l1 fun u hu => wrap ?_)
          have := ih.expr h known my u hu
          rwa [side.2] at this
      | ite a b c =>
        simp only [say] at h
        simp only [expr, Option.bind_eq_some_iff] at made
        obtain ⟨g, mg, x, mx, y, my, made⟩ := made
        split at made
        case isFalse => contradiction
        rename_i side
        cases made
        replace h := parted h
        rcases h with ⟨c, l, rfl⟩ | ⟨v, u1, u2, l, h, rfl⟩
        · exact (ih.expr l known mg s here).ends _
        refine (ih.expr l known mg s here).then fun t1 l1 => ?_
        rw [side.1] at l1
        replace h := chose h
        rcases h with ⟨rfl, h⟩ | ⟨rfl, h⟩
        · exact plain (chooses l1 fun u hu => wrap (ih.expr h known mx u hu))
        · refine plain (chooses l1 fun u hu => wrap ?_)
          have := ih.expr h known my u hu
          rwa [← side.2] at this
      | letIn a b =>
        simp only [say] at h
        simp only [expr, Option.bind_eq_some_iff] at made
        obtain ⟨x, mx, y, my, made⟩ := made
        split at made
        case isFalse => contradiction
        rename_i side
        cases made
        replace h := parted h
        rcases h with ⟨c, l, rfl⟩ | ⟨v, u1, u2, l, h, rfl⟩
        · exact (ih.expr l known mx s here).ends _
        refine (ih.expr l known mx s here).then fun t1 l1 => ?_
        refine binds known side l1 fun u hu stack depth => ?_
        have := ih.expr h known my u hu
        rw [stack, depth] at this
        exact this.maps fun _ _ l => l.drop
      | call f es =>
        simp only [say] at h
        simp only [expr, Option.bind_eq_some_iff] at made
        obtain ⟨xs, mxs, fd, found, made⟩ := made
        split at made
        case isFalse => contradiction
        rename_i side
        cases made
        replace h := parted h
        rcases h with ⟨c, l, rfl⟩ | ⟨vs, u1, u2, l, h, rfl⟩
        · exact (ih.args l known mxs s here).ends _
        refine (ih.args l known mxs s here).then fun t1 ⟨given, top, depth, here1⟩ => ?_
        rw [side.1] at given
        simp only [found] at h
        split at h
        case isFalse => contradiction
        rw [nowEnv_eq] at h
        obtain ⟨S', extra, rt, room, compiled, placed⟩ := linked.each f fd found
        simp only [framed, Option.map_eq_some_iff] at compiled
        obtain ⟨code, compiled, rfl⟩ := compiled
        have run := calling (M := M) (free := free) (s := { t1 with stack := s.stack })
          (body := code.ops) (w := u2) (r := r) (linked.base ▸ linked.low) placed given here1.room
          (res := W.rank f) ?_ ?_
        · rw [show ({ t1 with stack := s.stack } : State).stack = s.stack from rfl] at run
          have same : { { t1 with stack := s.stack } with
              stack := (vs.map word).reverse ++ s.stack } = t1 := by rw [← top]
          rw [same, linked.base] at run
          refine run.maps fun v u ⟨good, stack, down, locals⟩ => ⟨good, stack, down.trans depth, ?_⟩
          have moved := here1.moved (t := { u with stack := t1.stack }) ⟨rfl, locals, down⟩
          exact moved.with u.stack
        · rcases side.2 with none | lt
          · exact .inl ⟨linked.loose none, by simp [World.rank, none]⟩
          · exact .inr lt
        intro t ht
        rw [← room] at ht
        simp only [inner, Option.bind_eq_some_iff] at compiled
        obtain ⟨pre, mpre, x, mx, post, mpost, compiled⟩ := compiled
        split at compiled
        case isFalse => contradiction
        rename_i fits
        cases compiled
        have slotsKnown : ({ S' with slots := some ((fd.params ++ fd.ret :: extra).map tag) } :
          Site).slots = some ((fd.params ++ fd.ret :: extra).map tag) := rfl
        replace h := parted h
        rcases h with ⟨c, a1, rfl⟩ | ⟨_, v1, v2, a1, h, rfl⟩
        · exact Tells.ends (ok := fun (_ : Val) _ => True)
            ((ih.all a1 (.inl rfl) slotsKnown mpre t ht).ends _) _
        rw [List.append_assoc]
        refine (ih.all a1 (.inl rfl) slotsKnown mpre t ht).then fun t2 ⟨st2, d2, h2⟩ => ?_
        replace h := parted h
        rcases h with ⟨c, a2, rfl⟩ | ⟨v, v3, v4, a2, h, rfl⟩
        · replace a2 := parted a2
          rcases a2 with ⟨c', a2, eq⟩ | ⟨last, v5, v6, a2, eq, rfl⟩
          · cases eq
            exact (ih.body a2 slotsKnown mx t2 h2).ends _
          · cases last <;> simp only [result] at eq <;> first | contradiction | cases (toldAll eq).1
        replace a2 := parted a2
        rcases a2 with ⟨c', a2, eq⟩ | ⟨last, v5, v6, a2, eq, rfl⟩
        · cases eq
        have ended : last = .value v ∨ last = .give v := by
          cases last <;> simp only [result] at eq <;>
            first | contradiction | (cases (toldAll eq).1; simp)
        have silent : v6 = [] := by
          rcases ended with rfl | rfl <;> exact (toldAll eq).2
        subst silent
        rw [List.append_nil]
        refine (ih.body a2 slotsKnown mx t2 h2).then fun t3 ⟨v', means, l3⟩ => ?_
        have same : v' = v := by
          rcases ended with rfl | rfl
          · exact means
          · exact means.elim
        subst same
        rw [fits.1] at l3
        refine binds slotsKnown fits.2.1 l3 fun u hu stack down => ?_
        replace h := parted h
        rcases h with ⟨c, a3, rfl⟩ | ⟨_, v7, v8, a3, h, rfl⟩
        · have := (ih.all a3 (.inr rfl) slotsKnown mpost u hu).ends
            (ok' := fun v u => Good fd.ret v ∧ u.stack = t.stack ∧ u.depth = t.depth ∧
              u.locals[fd.params.length]? = some (word v)) []
          rwa [List.append_nil] at this
        obtain ⟨rfl, rfl⟩ := toldAll h
        rw [List.append_nil]
        have := ih.all a3 (.inr rfl) slotsKnown mpost u hu
        have := this.then (b := []) (v := []) (r := .ok v')
          (ok' := fun v u => Good fd.ret v ∧ u.stack = t.stack ∧ u.depth = t.depth ∧
            u.locals[fd.params.length]? = some (word v)) fun t4 ⟨st4, d4, h4⟩ =>
          .done (still t4) ⟨l3.good, by rw [st4, stack, st2], by rw [d4, down, d2], by
            obtain ⟨_, live, _⟩ := h4.frame
            cases live with
            | cons head _ => exact head.2⟩ (.same rfl)
        rwa [List.append_nil, List.append_nil] at this
    case args =>
      intro ρ es r w h S slots Δ δ Γ i x known made s here
      cases es with
      | nil =>
        simp only [sayArgs] at h
        simp only [args, Option.some.injEq] at made
        subst made
        obtain ⟨rfl, rfl⟩ := toldAll h
        exact .done (still s) ⟨.nil, rfl, rfl, here⟩ (.same rfl)
      | cons a tail =>
        simp only [sayArgs] at h
        simp only [args, Option.bind_eq_some_iff] at made
        obtain ⟨x, mx, y, my, made⟩ := made
        cases made
        replace h := parted h
        rcases h with ⟨c, l, rfl⟩ | ⟨v, u1, u2, l, h, rfl⟩
        · exact (ih.expr l known mx s here).ends _
        refine (ih.expr l known mx s here).then fun t1 l1 => ?_
        replace h := parted h
        rcases h with ⟨c, m, rfl⟩ | ⟨vs, u3, u4, m, h, rfl⟩
        · have := (ih.args m known my t1 l1.here).ends (ok' := fun vs t =>
            Aligned Good (x.ty :: y.ty) vs ∧ t.stack = (vs.map word).reverse ++ s.stack ∧
              t.depth = s.depth ∧ Here S.room slots Δ δ Γ ρ t) []
          rwa [List.append_nil] at this
        obtain ⟨rfl, rfl⟩ := toldAll h
        have := (ih.args m known my t1 l1.here).then (b := []) (v := []) (r := .ok (v :: vs))
          (ok' := fun vs t =>
            Aligned Good (x.ty :: y.ty) vs ∧ t.stack = (vs.map word).reverse ++ s.stack ∧
              t.depth = s.depth ∧ Here S.room slots Δ δ Γ ρ t) fun t2 ⟨g, st, dp, h2⟩ =>
          .done (still t2) ⟨.cons l1.good g, by
            simp only [st, l1.top, List.map_cons, List.reverse_cons, List.append_assoc,
              List.singleton_append], dp.trans l1.depth, h2⟩ (.same rfl)
        rwa [List.append_nil] at this
    case all =>
      intro ρ c qs r w h side S slots Γ i x known made s here
      cases qs with
      | nil =>
        simp only [sayAll] at h
        simp only [demands, Option.some.injEq] at made
        subst made
        obtain ⟨rfl, rfl⟩ := toldAll h
        exact .done (still s) ⟨rfl, rfl, here⟩ (.same rfl)
      | cons q tail =>
        simp only [sayAll] at h
        simp only [demands, Option.bind_eq_some_iff] at made
        obtain ⟨x, mx, y, my, made⟩ := made
        split at made
        case isFalse => contradiction
        rename_i boolean
        cases made
        replace h := parted h
        rcases h with ⟨c, l, rfl⟩ | ⟨v, u1, u2, l, h, rfl⟩
        · exact (ih.expr l known mx s here).ends _
        refine (ih.expr l known mx s here).then fun t1 l1 => ?_
        replace h := chose h
        rcases h with ⟨rfl, h⟩ | ⟨rfl, h⟩
        · obtain ⟨t2, run, silent, rfl⟩ := demandCarried (M := M) t1 side true l1.top
          refine Tells.after (w := []) run silent ?_
          refine (ih.all h side known my _ (l1.here.with s.stack)).maps ?_
          rintro _ u ⟨st, dp, hu⟩
          exact ⟨st, dp.trans l1.depth, hu⟩
        · obtain ⟨rfl, rfl⟩ := toldAll h
          obtain ⟨o, run, silent, status⟩ := demandCarried (M := M) t1 side false l1.top
          exact .fail (run.sticky _) status silent
    case parts =>
      intro ρ ps r w h S slots Δ δ Γ i x known made s here
      cases ps with
      | nil =>
        simp only [sayParts] at h
        simp only [numbers, Option.some.injEq] at made
        subst made
        obtain ⟨rfl, rfl⟩ := toldAll h
        exact .done (still s) ⟨rfl, rfl, rfl, here⟩ (.same rfl)
      | cons p tail =>
        cases p with
        | inl bytes =>
          simp only [sayParts] at h
          simp only [numbers, Option.map_eq_some_iff] at made
          obtain ⟨y, my, rfl⟩ := made
          replace h := parted h
          rcases h with ⟨c, l, rfl⟩ | ⟨rest, u1, u2, l, h, rfl⟩
          · have := (ih.parts l known my s here).ends (ok' := fun bytes' t =>
              spoken t.locals (.inl bytes :: y.ty) = some bytes' ∧
              t.stack = s.stack ∧ t.depth = s.depth ∧ Here S.room slots Δ δ Γ ρ t) []
            rwa [List.append_nil] at this
          obtain ⟨rfl, rfl⟩ := toldAll h
          have := (ih.parts l known my s here).then (b := []) (v := []) (r := .ok (bytes ++ rest))
            (ok' := fun bytes' t => spoken t.locals (.inl bytes :: y.ty) = some bytes' ∧
              t.stack = s.stack ∧ t.depth = s.depth ∧ Here S.room slots Δ δ Γ ρ t)
            fun t2 ⟨sp, st, dp, h2⟩ =>
              .done (still t2) ⟨by simp only [spoken, sp, Option.map_some], st, dp, h2⟩ (.same rfl)
          rwa [List.append_nil] at this
        | inr e =>
          simp only [sayParts] at h
          simp only [numbers, Option.bind_eq_some_iff] at made
          obtain ⟨x, mx, y, my, made⟩ := made
          split at made
          case isFalse => contradiction
          rename_i side
          cases made
          replace h := parted h
          rcases h with ⟨c, l, rfl⟩ | ⟨v, u1, u2, l, h, rfl⟩
          · exact (ih.expr l known mx s here).ends _
          refine (ih.expr l known mx s here).then fun t1 l1 => ?_
          rw [side.1] at l1
          refine binds known side.2 l1 fun u hu stack depth => ?_
          split at h
          · rename_i m
            split at h
            case isFalse => contradiction
            rename_i good
            have back : (BitVec.ofInt 64 m).toInt = m := signed good
            replace h := parted h
            rcases h with ⟨c, a, rfl⟩ | ⟨rest, u3, u4, a, h, rfl⟩
            · have := (ih.parts a known my u hu.aside).ends (ok' := fun bytes' t =>
                spoken t.locals (.inr (i + x.extra.length) :: y.ty) = some bytes' ∧
                t.stack = s.stack ∧ t.depth = s.depth ∧ Here S.room slots Δ δ Γ ρ t) []
              rwa [List.append_nil] at this
            obtain ⟨rfl, rfl⟩ := toldAll h
            have := (ih.parts a known my u hu.aside).then (b := []) (v := [])
              (r := .ok (digits m ++ rest)) (ok' := fun bytes' t =>
                spoken t.locals (.inr (i + x.extra.length) :: y.ty) = some bytes' ∧
                t.stack = s.stack ∧ t.depth = s.depth ∧ Here S.room slots Δ δ Γ ρ t)
              fun t2 ⟨sp, st, dp, h2⟩ => .done (still t2) ⟨by
                simp only [spoken, h2.back.2, word, back, sp, Option.map_some],
                st.trans stack, dp.trans depth, h2.back.1⟩ (.same rfl)
            rwa [List.append_nil] at this
          · contradiction
    case body =>
      intro ρ t r w h S slots Γ i x known made s here
      have bound : ∀ {e rest r w x}, andThen (say W.P n ρ e) (fun v => sayBody W.P n (v :: ρ) rest)
          = some (r, w) → talk W S Γ i (.bind e rest) = some x →
          Tells M free x.ops s w (fun e t => ∃ v, Ends ρ e v ∧
            Left S.room slots [] [] Γ ρ s.stack s.depth x.ty v t) r := by
        intro e rest r w x h made
        simp only [talk, Option.bind_eq_some_iff] at made
        obtain ⟨x, mx, y, my, made⟩ := made
        split at made
        case isFalse => contradiction
        rename_i side
        cases made
        replace h := parted h
        rcases h with ⟨c, l, rfl⟩ | ⟨v, u1, u2, l, h, rfl⟩
        · exact (ih.expr l known mx s here).ends _
        refine (ih.expr l known mx s here).then fun t1 l1 => ?_
        refine binds known side l1 fun u hu stack depth => ?_
        have := ih.body h known my u hu
        rw [stack, depth] at this
        exact this.maps fun _ _ ⟨v, ends, l⟩ => ⟨v, ends.under, l.drop⟩
      have zero' : ∀ (t : State) {st d}, Here S.room slots [] [] Γ ρ t → t.stack = st →
          t.depth = d → Tells M free [.op (.c64 0)] t [] (Left S.room slots [] [] Γ ρ st d .int)
            (.ok (.i 0)) := by
        intro t st d here at' depth
        exact basic (ops := [.c64 0]) here at' depth (pushI bare { t with stack := st } 0 zero) rfl
      cases t with
      | set | loop | count | turn | leave | give => simp only [talk, reduceCtorEq] at made
      | done e =>
        simp only [sayBody] at h
        simp only [talk] at made
        replace h := parted h
        rcases h with ⟨c, l, rfl⟩ | ⟨v, u1, u2, l, h, rfl⟩
        · have := (ih.expr l known made s here).ends (ok' := fun e t => ∃ v, Ends ρ e v ∧
            Left S.room slots [] [] Γ ρ s.stack s.depth x.ty v t) []
          rwa [List.append_nil] at this
        obtain ⟨rfl, rfl⟩ := toldAll h
        have := (ih.expr l known made s here).then (b := []) (v := []) (r := .ok (End.value v))
          (ok' := fun e t => ∃ v, Ends ρ e v ∧
            Left S.room slots [] [] Γ ρ s.stack s.depth x.ty v t)
          fun t2 l2 => .done (still t2) ⟨v, rfl, l2⟩ (.same rfl)
        rwa [List.append_nil] at this
      | close =>
        simp only [sayBody] at h
        simp only [talk, Option.some.injEq] at made
        subst made
        obtain ⟨rfl, rfl⟩ := toldAll h
        exact (zero' s here rfl rfl).then (b := []) (v := []) (r := .ok (End.past ρ))
          (ok' := fun e t => ∃ v, Ends ρ e v ∧
            Left S.room slots [] [] Γ ρ s.stack s.depth .int v t)
          fun t2 l2 => .done (still t2) ⟨.i 0, ⟨rfl, [], rfl⟩, l2⟩ (.same rfl)
      | bind e rest => simp only [sayBody] at h; exact bound h made
      | act e rest => simp only [sayBody] at h; exact bound h made
      | fork c a b =>
        simp only [sayBody] at h
        simp only [talk, Option.bind_eq_some_iff] at made
        obtain ⟨g, mg, x, mx, y, my, made⟩ := made
        split at made
        case isFalse => contradiction
        rename_i side
        cases made
        replace h := parted h
        rcases h with ⟨c, l, rfl⟩ | ⟨v, u1, u2, l, h, rfl⟩
        · exact (ih.expr l known mg s here).ends _
        refine (ih.expr l known mg s here).then fun t1 l1 => ?_
        rw [side.1] at l1
        replace h := chose h
        rcases h with ⟨rfl, h⟩ | ⟨rfl, h⟩
        · exact chooses l1 fun u hu => ih.body h known mx u hu
        · refine chooses l1 fun u hu => ?_
          have := ih.body h known my u hu
          rwa [← side.2] at this
      | print err line message rest =>
        simp only [sayBody] at h
        simp only [talk, Option.bind_eq_some_iff] at made
        obtain ⟨x, mx, y, my, made⟩ := made
        split at made
        case isFalse => contradiction
        rename_i side
        cases made
        replace h := parted h
        rcases h with ⟨c, l, rfl⟩ | ⟨bytes, u1, u2, l, h, rfl⟩
        · exact (ih.parts l known mx s here).ends _
        refine (ih.parts l known mx s here).then fun t1 ⟨sp, st1, d1, h1⟩ => ?_
        replace h := parted h
        rcases h with ⟨c, l', rfl⟩ | ⟨_, u3, u4, l', h, rfl⟩
        · cases l'
        obtain ⟨_, rfl⟩ := toldAll l'
        have whole : spoken t1.locals (glue (x.ty ++ ending line)) =
            some (bytes ++ if line = true then [10] else []) := by
          rw [spokenGlue, spokenAppend, sp]
          cases line <;> simp [ending, spoken]
        obtain ⟨t2, run, wrote, q⟩ := writeRun (linked.base.trans side.1) err _ _ t1 side.2.1 whole
        refine Tells.after run wrote ?_
        refine (zero' t2 (h1.moved q) (q.1.trans st1) (q.2.2.trans d1)).then (w := [])
          fun t3 l3 => ?_
        refine binds known side.2.2 l3 fun u hu stack depth => ?_
        have := ih.body h known my u hu
        rw [stack, depth] at this
        exact this.maps fun _ _ ⟨v, ends, l⟩ => ⟨v, ends.under, l.drop⟩
      | «when» c a b rest =>
        simp only [sayBody] at h
        simp only [talk, Option.bind_eq_some_iff] at made
        obtain ⟨g, mg, x, mx, y, my, z, mz, made⟩ := made
        split at made
        case isFalse => contradiction
        rename_i side
        cases made
        have arms' : ∀ {r w}, andThen (say W.P n ρ c)
            (onBool (sayBody W.P n ρ a) (sayBody W.P n ρ b)) = some (r, w) →
            Tells M free (g.ops ++ [.arms (some 126) x.ops y.ops]) s w
              (fun e t => ∃ v, Ends ρ e v ∧
                Left S.room slots [] [] Γ ρ s.stack s.depth .int v t) r := by
          intro r w h
          replace h := parted h
          rcases h with ⟨c, l, rfl⟩ | ⟨v, u1, u2, l, h, rfl⟩
          · exact (ih.expr l known mg s here).ends _
          refine (ih.expr l known mg s here).then fun t1 l1 => ?_
          rw [side.1] at l1
          replace h := chose h
          rcases h with ⟨rfl, h⟩ | ⟨rfl, h⟩
          · refine chooses (ty := .int) l1 fun u hu => ?_
            have := ih.body h known mx u hu
            rwa [side.2.1] at this
          · refine chooses (ty := .int) l1 fun u hu => ?_
            have := ih.body h known my u hu
            rwa [side.2.2.1] at this
        replace h := parted h
        rcases h with ⟨c, l, rfl⟩ | ⟨last, u1, u2, l, h, rfl⟩
        · exact (arms' l).ends _
        refine (arms' l).then fun t1 ⟨v, ends, l1⟩ => ?_
        cases last with
        | value v => contradiction
        | leave | give => exact ends.elim
        | past ρ' =>
          obtain ⟨rfl, more, rfl⟩ := ends
          simp only [KernelStack.resume, same_outer] at h
          refine binds known side.2.2.2.1 l1 fun u hu stack depth => ?_
          have := ih.body h known mz u hu
          rw [stack, depth] at this
          exact this.maps fun _ _ ⟨v, ends, l⟩ => ⟨v, ends.under, l.drop⟩

private theorem functions_get {W : World} {inline : Bool} : ∀ {f l fs},
    functions W inline f l = some fs → fs.length = l.length ∧
      ∀ i fd, l[i]? = some fd → ∃ rt, function W inline (f + i) fd = some rt ∧ fs[i]? = some rt
  | _, [], _, h => by cases h; exact ⟨rfl, by simp⟩
  | f, first :: rest, fs, h => by
    simp only [functions, Option.bind_eq_some_iff, Option.map_eq_some_iff] at h
    obtain ⟨x, hx, tail, ht, rfl⟩ := h
    obtain ⟨long, get⟩ := functions_get ht
    refine ⟨by simp [long], fun i fd found => ?_⟩
    cases i with
    | zero => cases found; exact ⟨x, hx, rfl⟩
    | succ i =>
      obtain ⟨rt, made, placed⟩ := get i fd found
      exact ⟨rt, by rw [← made]; congr 1; omega, placed⟩

private theorem world_P (P : List TalkFun) (ranked : Bool) : (world P ranked).P = P := by
  cases ranked <;> rfl

private theorem world_low (P : List TalkFun) (ranked : Bool) : 7 ≤ (world P ranked).base := by
  have : ∀ b : Bool, 7 ≤ (if b then 9 else 7) := by decide
  cases ranked <;> exact this _

private theorem world_loose (P : List TalkFun) (ranked : Bool)
    (h : (world P ranked).ranks = none) : ranked = false := by
  cases ranked
  · rfl
  · cases h

private theorem image_parts {P main inline ranked m} (h : image P main inline ranked = some m) :
    ∃ fd fs, P[main]? = some fd ∧ functions (world P ranked) inline 0 P = some fs ∧
      fd.params = [] ∧ fd.ret = .int ∧ (world P ranked).rank main < 256 ∧
      m = ⟨(world P ranked).base, fs ++ [⟨[], 126, [], [.op (.c32 0), .op .globalSet,
        .op (.call ((world P ranked).base + main))]⟩]⟩ := by
  simp only [image, Option.bind_eq_some_iff] at h
  obtain ⟨fd, found, fs, made, h⟩ := h
  split at h
  · rename_i side
    cases h
    exact ⟨fd, fs, found, made, side.1, side.2.1, side.2.2, rfl⟩
  · contradiction

theorem image_linked {P main inline ranked m} (h : image P main inline ranked = some m) :
    Linked (world P ranked) m (ranked = false) := by
  obtain ⟨_, fs, _, made, _, _, _, rfl⟩ := image_parts h
  refine ⟨rfl, world_low P ranked, world_loose P ranked, fun f fd found => ?_⟩
  rw [world_P] at found
  obtain ⟨long, get⟩ := functions_get made
  obtain ⟨rt, compiled, placed⟩ := get f fd found
  simp only [function, Option.bind_eq_some_iff, Nat.zero_add] at compiled
  obtain ⟨x, _, compiled⟩ := compiled
  refine ⟨_, _, rt, rfl, compiled, ?_⟩
  rw [List.getElem?_append_left (List.getElem?_eq_some_iff.mp placed).1]
  exact placed

/-- What the exported function does, whatever the depth was before. -/
def presses (m : CoreBytes.Program) (o : Observation) : Prop :=
  ∃ ops, opening m = some ops ∧
    ∃ k, ∀ n ≥ k, ∀ d, (perform m n ops ⟨[], [], d, []⟩).bind closing = some o

/-- For every program that has an image, whatever `say` gives. -/
theorem image_says {P main inline ranked m n r w} (built : image P main inline ranked = some m)
    (said : say P n [] (.call main []) = some (r, w)) :
    ∃ o, presses m o ∧
      ((answer r = some o.status ∧ ∀ e, stream e (heard o.events) = stream e w) ∨
        (ranked = false ∧ Limit o)) := by
  have linked := image_linked built
  obtain ⟨fd, fs, found, _, params, ret, rank, shape⟩ := image_parts built
  let W := world P ranked
  have made : expr W ⟨some [], none, 256⟩ [] [] 0 (.call main []) =
      some ⟨fd.ret, [], [.op (.call (W.base + main))]⟩ := by
    simp only [expr, args, Option.bind_some, show W.P[main]? = some fd from
      (world_P P ranked).symm ▸ found, params, rank, W, or_true, and_self, ↓reduceIte,
      List.nil_append]
  have told := (follow linked n).expr (W := W) (show say W.P n [] (.call main []) = _ from
    (world_P P ranked).symm ▸ said) rfl made ⟨[], [], 0, []⟩ ⟨⟨rfl, .nil, by decide⟩, rfl, by decide⟩
  have opens : opening m = some [.op (.c32 0), .op .globalSet, .op (.call (W.base + main))] := by
    rw [shape]
    simp [opening, W]
  have press {g o} (run : Walks m [.op (.call (W.base + main))] ⟨[], [], 0, []⟩ g)
      (last : closing g = some o) : presses m o := by
    obtain ⟨k, hk⟩ := run
    refine ⟨_, opens, k + 1, ?_⟩
    rintro (_|n) h d
    · omega
    have eq : perform m (n + 1) [.op (.c32 0), .op .globalSet, .op (.call (W.base + main))]
        ⟨[], [], d, []⟩ = perform m (n + 1) [.op (.call (W.base + main))] ⟨[], [], 0, []⟩ := rfl
    rw [eq, hk (n + 1) (by omega)]
    exact last
  have whole {evs : List Event} (wrote : Adds [] evs w) :
      ∀ e, stream e (heard evs) = stream e w := fun e => wrote e
  cases told with
  | fail run status wrote =>
    refine ⟨_, press run rfl, .inl ⟨?_, whole wrote⟩⟩
    rw [status]
    rename_i c _
    cases c <;> rfl
  | limit may run hit => exact ⟨_, press run rfl, .inr ⟨may, hit⟩⟩
  | @done v t run left wrote =>
    have good := left.good
    simp only [ret] at good
    cases v with
    | b _ => contradiction
    | i x =>
      refine ⟨finish t (.returned x), press run ?_, .inl ⟨rfl, whole wrote⟩⟩
      simp [closing, publish, left.top, word, show (BitVec.ofInt 64 x).toInt = x from signed good]

private theorem sides : ∀ w : Written, (w.map fun c => c.2.length).sum =
    (stream false w).length + (stream true w).length
  | [] => rfl
  | (e, bytes) :: rest => by
    have ih := sides rest
    cases e <;> simp [stream] at ih ⊢ <;> omega

theorem file_of_image {file : CoreBytes.Bytes} {m : CoreBytes.Program} {o : Observation} {w : Written}
    (read : decodeProgram file = some m) (runs : presses m o)
    (same : ∀ e, stream e (heard o.events) = stream e w)
    (few : (stream false w).length + (stream true w).length ≤ outputLimit) :
    ∃ k, ∀ n ≥ k, ∀ d, performFile file n d = some o := by
  obtain ⟨ops, opens, k, hk⟩ := runs
  refine ⟨k, fun n h d => ?_⟩
  have run := hk n h d
  rw [Option.bind_eq_some_iff] at run
  obtain ⟨g, run, last⟩ := run
  have fits : ((heard o.events).map fun c => c.2.length).sum ≤ outputLimit := by
    rw [sides, same, same]; exact few
  simp [performFile, read, opens, run, last, fits, guard]
end Bridge.Speak
