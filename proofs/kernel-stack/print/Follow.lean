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

private theorem calmArith (way : Way) (op : ArithOp) (rhs : Expr) :
    calm (arithmeticCode way op rhs) = true := by
  unfold arithmeticCode
  split
  · cases op <;> cases way <;> rfl
  · split <;> cases way <;> cases op <;> rfl

private theorem zeroValue {P n ρ rhs y w}
    (said : say P n ρ rhs = some (.ok (.i y), w)) (lit : zeroLiteral rhs = true) :
    y = 0 := by
  cases rhs <;> simp only [zeroLiteral, Bool.false_eq_true, decide_eq_true_eq] at lit
  cases n with
  | zero => simp [say] at said
  | succ n =>
    simp only [say] at said
    split at said
    · cases said
      exact lit
    · contradiction

private theorem rawNeutral (add : Bool) {a : Int} (ha : fits a) (frame : Frame slots Γ ρ s) :
    Gives bare [.simple (if add then 0x7c else 0x7d)]
      {s with stack := word (.i 0) :: word (.i a) :: s.stack}
      (Post slots Γ ρ s .int) (arith (if add then .add else .sub) a 0) := by
  have ok : arith (if add then .add else .sub) a 0 = .ok (.i a) := by
    cases add <;> simp [arith, CheckedArith.binary, CheckedArith.checked, ofHost,
      Int.not_lt.mpr ha.1, Int.not_lt.mpr ha.2]
  rw [ok]
  refine .done (t := {s with stack := word (.i a) :: s.stack})
    ⟨1, ?_⟩ ⟨ha, rfl, rfl, frame⟩
  rintro (_|n) h
  · omega
  cases add
  · have eq := BitVec.sub_zero (BitVec.ofInt 64 a)
    exact congrArg (fun x => some (.next {s with stack := .i64 x :: s.stack} : Flow)) eq
  · have eq := BitVec.add_zero (BitVec.ofInt 64 a)
    exact congrArg (fun x => some (.next {s with stack := .i64 x :: s.stack} : Flow)) eq

private theorem positiveValue {P n ρ rhs y w}
    (said : say P n ρ rhs = some (.ok (.i y), w)) (lit : positiveLiteral rhs = true) :
    0 < y := by
  cases rhs <;> simp only [positiveLiteral, Bool.false_eq_true, decide_eq_true_eq] at lit
  cases n with
  | zero => simp [say] at said
  | succ n =>
    simp only [say] at said
    split at said
    · cases said
      exact lit
    · contradiction

-- Execute the single signed instruction on the actual operand stack.
-- The same exclusion justifies the source status and rules out a Wasm trap.
private theorem rawDivide (quotient : Bool) {a b : Int} (ha : fits a) (hb : fits b)
    (positive : 0 < b) (frame : Frame slots Γ ρ s) :
    Gives bare [.simple (if quotient then 0x7f else 0x81)]
      {s with stack := word (.i b) :: word (.i a) :: s.stack}
      (Post slots Γ ρ s .int) (arith (if quotient then .div else .mod) a b) := by
  let x := BitVec.ofInt 64 a
  let y := BitVec.ofInt 64 b
  let z := if quotient then x.sdiv y else x.srem y
  have ex : x.toInt = a := signed ha
  have ey : y.toInt = b := signed hb
  have safe : ¬(y = 0#64 ∨ (x = BitVec.intMin 64 ∧ y = -1#64)) := by
    have pos : 0 < y.toInt := by rwa [ey]
    rintro (zero | ⟨_, minus⟩)
    · rw [zero] at pos
      exact (by decide : ¬(0 < (0#64).toInt)) pos
    · rw [minus] at pos
      exact (by decide : ¬(0 < (-1#64).toInt)) pos
  have ok : arith (if quotient then .div else .mod) a b = .ok (.i z.toInt) := by
    have checked := Inline.checked (if quotient then .div else .mod) x y
    have no : ¬Inline.faults (if quotient then .div else .mod) x y = true := by
      cases quotient <;> exact mt (Inline.divTest x y).mp safe
    rw [ex, ey, ite_eq_right no] at checked
    unfold arith
    rw [checked]
    cases quotient <;> rfl
  rw [ok]
  refine .done (t := {s with stack := .i64 z :: s.stack}) ?_
    ⟨inRange z, by rw [wordOf], rfl, frame⟩
  have clear : ¬(y = 0 ∨ (quotient = true ∧ x = BitVec.intMin 64 ∧ y = -1)) :=
    fun h => safe (h.imp_right And.right)
  have opcode : ∀ t, scalar (if quotient then 0x7f else 0x81) t = divide quotient t := by
    intro t
    cases quotient <;> rfl
  refine ⟨1, ?_⟩
  rintro (_|n) h
  · omega
  change scalar (if quotient then 0x7f else 0x81)
    {s with stack := .i64 y :: .i64 x :: s.stack} = _
  rw [opcode]
  simp only [divide, clear, ↓reduceIte] <;> rfl

private theorem arithmeticRun {way : Way} {P n env rhs w} (op : ArithOp)
    {a b : Int} (ha : fits a) (hb : fits b) (said : say P n env rhs = some (.ok (.i b), w))
    (frame : Frame slots Γ ρ s) (room : ∀ k, way = some k → Scratch slots Γ k) :
    Gives bare (arithmeticCode way op rhs) {s with stack := word (.i b) :: word (.i a) :: s.stack}
      (Post slots Γ ρ s .int) (arith op a b) := by
  have usual := arithRun (m := bare) op a b ha hb frame room
  unfold arithmeticCode
  split
  · rename_i selected
    simp only [Bool.and_eq_true] at selected
    have zero := zeroValue said selected.2
    subst b
    cases op with
    | add => exact rawNeutral true ha frame
    | sub => exact rawNeutral false ha frame
    | _ => exact usual
  · split
    · rename_i selected
      simp only [Bool.and_eq_true] at selected
      have positive := positiveValue said selected.2
      cases op with
      | div => exact rawDivide true ha hb positive frame
      | mod => exact rawDivide false ha hb positive frame
      | _ => exact usual
    · exact usual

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

-- After an instruction that only pushes or replaces operands.
private theorem basic {ops : List Op} {top : List Word} {r : Result}
    (here : Here k slots Δ δ Γ ρ t) (at' : t.stack = top) (depth : t.depth = d)
    (old : Gives bare ops { { t with stack := st } with stack := top }
      (Pushed { t with stack := st } ty) r) (quiet : calm ops = true) :
    Tells M free (ups ops) t [] (Left k slots Δ δ Γ ρ st d ty) r := by
  subst depth
  exact settle here at' (fromPush here.frame old) quiet

/-- No statement changes the bindings whose locals are held. -/
private def Kept (held : List Nat) (Γ : Context) (ρ ρ' : Env) : Prop :=
  ∀ (j : Nat) (p : Nat × Ty), Γ[j]? = some p → p.1 ∈ held → ρ'[j]? = ρ[j]?

/-- The state after some statements of a block: the bindings can have new values. -/
private structure Stays (S : Site) (slots : Slots) (Γ : Context) (ρ : Env) (d : BitVec 32)
    (σ : Env) (t : State) : Prop where
  kept : Kept S.held Γ ρ σ
  here : Here S.room slots [] [] Γ σ t
  depth : t.depth = d

/-- Where the code of a block goes, and the state there. An early exit is a branch
    and `return` leaves its value in the local of the result. -/
private def Fits (S : Site) (L : Labels) (slots : Slots) (Γ : Context) (ρ : Env)
    (st : List Word) (d : BitVec 32) (ty : Option Ty) : End → Go → Prop
  | .value v, .next t => ∃ ty' σ, ty = some ty' ∧ Good ty' v ∧ t.stack = word v :: st ∧
      Stays S slots Γ ρ d σ t
  | .past ρ', .next t => ty = some .int ∧ t.stack = word (.i 0) :: st ∧
      ∃ more σ, ρ' = more ++ σ ∧ Stays S slots Γ ρ d σ t
  | .leave more' ρ', .jump j t => L.back.map (fun k => if more' then k else k + 1) = some j ∧
      ∃ more σ, ρ' = more ++ σ ∧ Stays S slots Γ ρ d σ t
  | .give v, .jump j t => L.out = some j ∧ Good S.home.2 v ∧
      t.locals[S.home.1]? = some (word v) ∧ ∃ σ, Stays S slots Γ ρ d σ t
  | _, _ => False

private def since : Go → List Event
  | .next s | .jump _ s => s.history.reverse
  | .stop o => o.events

/-- `Tells` for the code of a block, which can also branch. -/
private inductive Comes (M : CoreBytes.Program) (free : Prop) (ops : List Ins) (s : State)
    (w : Written) (ok : End → Go → Prop) : Except Fault End → Prop where
  | done {e g} (run : Walks M ops s g) (post : ok e g)
      (wrote : Adds s.history.reverse (since g) w) : Comes M free ops s w ok (.ok e)
  | fail {c o} (run : Walks M ops s (.stop o)) (status : o.status = stopped c)
      (wrote : Adds s.history.reverse o.events w) : Comes M free ops s w ok (.error c)
  | limit {r o} (may : free) (run : Walks M ops s (.stop o)) (hit : Limit o) :
      Comes M free ops s w ok r

section
variable {S : Site} {L : Labels} {held : List Nat} {ρ' σ : Env} {e : End}
  {ok ok' : End → Go → Prop} {r : Except Fault End}

private theorem Kept.refl : Kept held Γ ρ ρ := fun _ _ _ _ => rfl

private theorem Kept.trans (h : Kept held Γ ρ ρ') (h' : Kept held Γ ρ' σ) : Kept held Γ ρ σ :=
  fun j p a b => (h' j p a b).trans (h j p a b)

private theorem Kept.set {p : Nat × Ty} {j : Nat} (at' : Γ[j]? = some p) (no : p.1 ∉ held) :
    Kept held Γ ρ (ρ.set j x) := by
  intro j' p' a b
  by_cases eq : j = j'
  · subst eq
    cases at'.symm.trans a
    exact absurd b no
  · exact List.getElem?_set_ne eq

private theorem Kept.all (h : Kept held Γ ρ σ) (all : ∀ p ∈ Γ, p.1 ∈ held)
    (one : Γ.length = ρ.length) (two : Γ.length = σ.length) : σ = ρ := by
  apply List.ext_getElem?
  intro j
  by_cases lt : j < Γ.length
  · exact h j _ (List.getElem?_eq_getElem lt) (all _ (List.getElem_mem lt))
  · rw [List.getElem?_eq_none (by omega), List.getElem?_eq_none (by omega)]

private theorem Stays.start (h : Here S.room slots [] [] Γ ρ t) :
    Stays S slots Γ ρ t.depth ρ t := ⟨.refl, h, rfl⟩

private theorem Stays.with (h : Stays S slots Γ ρ d σ t) (st : List Word) :
    Stays S slots Γ ρ d σ { t with stack := st } := ⟨h.kept, h.here.with st, h.depth⟩

private theorem Stays.under (h : Stays S slots ((i, ty) :: Γ) (x :: ρ) d σ t) :
    ∃ more σ', σ = more ++ σ' ∧ Stays S slots Γ ρ d σ' t := by
  obtain ⟨kept, here, depth⟩ := h
  cases σ with
  | nil => have := here.long; contradiction
  | cons y σ => exact ⟨[y], σ, rfl, fun j p a b => kept (j + 1) p a b, here.drop, depth⟩

private theorem Fits.maps {Γ' : Context} {ty : Option Ty}
    (move : ∀ σ t, Stays S slots Γ ρ d σ t →
      ∃ more σ', σ = more ++ σ' ∧ Stays S slots Γ' ρ' d σ' t) : ∀ {e g},
    Fits S L slots Γ ρ st d ty e g → Fits S L slots Γ' ρ' st d ty e g
  | .value _, .next _, ⟨ty', _, a, b, c, s⟩ =>
    have ⟨_, σ', _, s'⟩ := move _ _ s
    ⟨ty', σ', a, b, c, s'⟩
  | .past _, .next _, ⟨a, b, more, _, c, s⟩ =>
    have ⟨more', σ', eq, s'⟩ := move _ _ s
    ⟨a, b, more ++ more', σ', by rw [c, eq, List.append_assoc], s'⟩
  | .leave _ _, .jump _ _, ⟨a, more, _, c, s⟩ =>
    have ⟨more', σ', eq, s'⟩ := move _ _ s
    ⟨a, more ++ more', σ', by rw [c, eq, List.append_assoc], s'⟩
  | .give _, .jump _ _, ⟨a, b, c, _, s⟩ =>
    have ⟨_, σ', _, s'⟩ := move _ _ s
    ⟨a, b, c, σ', s'⟩

private theorem Fits.under {ty' : Option Ty} {e g}
    (h : Fits S L slots ((i, ty) :: Γ) (x :: ρ) st d ty' e g) :
    Fits S L slots Γ ρ st d ty' e g := h.maps fun _ _ s => s.under

private theorem Fits.from {ty' : Option Ty} {e g} (h : Fits S L slots Γ ρ' st d ty' e g)
    (kept : Kept S.held Γ ρ ρ') : Fits S L slots Γ ρ st d ty' e g :=
  h.maps fun σ _ s => ⟨[], σ, rfl, kept.trans s.kept, s.here, s.depth⟩

private theorem Comes.maps (h : Comes M free a s w ok r) (convert : ∀ e g, ok e g → ok' e g) :
    Comes M free a s w ok' r := by
  cases h with
  | done run post wrote => exact .done run (convert _ _ post) wrote
  | fail run status wrote => exact .fail run status wrote
  | limit may run hit => exact .limit may run hit

private theorem Walks.leads (run : Walks M a s (.next t))
    (silent : Adds s.history.reverse t.history.reverse w) (rest : Comes M free b t v ok r) :
    Comes M free (a ++ b) s (w ++ v) ok r := by
  cases rest with
  | done run' post wrote => exact .done (run.chain run') post (silent.trans wrote)
  | fail run' status wrote => exact .fail (run.chain run') status (silent.trans wrote)
  | limit may run' hit => exact .limit may (run.chain run') hit

private theorem Tells.leads {fine : α → State → Prop} {y : α}
    (h : Tells M free a s w fine (.ok y))
    (next : ∀ t, fine y t → Comes M free b t v ok r) : Comes M free (a ++ b) s (w ++ v) ok r := by
  cases h with
  | done run post wrote => exact run.leads wrote (next _ post)
  | limit may run hit => exact .limit may (run.sticky b) hit

private theorem Tells.halts {fine : α → State → Prop} {c : Fault}
    (h : Tells M free a s w fine (.error c)) (b : List Ins) :
    Comes M free (a ++ b) s w ok (.error c) := by
  cases h with
  | fail run status wrote => exact .fail (run.sticky b) status wrote
  | limit may run hit => exact .limit may (run.sticky b) hit

private theorem Walks.away {j : Nat} (run : Walks M a s (.jump j t)) (b : List Ins) :
    Walks M (a ++ b) s (.jump j t) := by
  obtain ⟨i, hi⟩ := run
  refine ⟨i+1, ?_⟩
  rintro (_|n) h
  · omega
  have one := hi (n+1) (by omega)
  simp only [perform, List.foldl_append] at one ⊢
  rw [one]
  induction b with
  | nil => rfl
  | cons op rest ih => exact ih

private theorem Walks.block {g g' : Go} (run : Walks M a { s with stack := [] } g)
    (next : joined [] s.stack g = some g') : Walks M [.block a] s g' := by
  obtain ⟨i, hi⟩ := run
  refine ⟨i+1, ?_⟩
  rintro (_|n) h
  · omega
  simp [perform, onward, act, hi n (by omega), next]

private theorem Walks.turn {g g' : Go} (run : Walks M a { s with stack := [] } g)
    (last : ∀ t, g ≠ .jump 0 t) (next : joined [] s.stack g = some g') :
    Walks M [.loop a] s g' := by
  obtain ⟨i, hi⟩ := run
  refine ⟨i+1, ?_⟩
  rintro (_|n) h
  · omega
  simp only [perform, List.foldl_cons, List.foldl_nil, onward, act, hi n (by omega),
    Option.bind_eq_bind, Option.bind_some]
  unfold rejoined
  split
  · exact absurd rfl (last _)
  · exact next

private theorem noneOn (run : List Ins → State → Option Go) (ops : List Ins) :
    ops.foldl (onward M run) none = none := by
  induction ops with
  | nil => rfl
  | cons _ _ ih => exact ih

/-- After one turn the loop goes on as if it started there. -/
private theorem Walks.again {g : Go} (run : Walks M a { s with stack := [] } (.jump 0 t))
    (rest : Walks M (.block [.loop a] :: b) { t with stack := s.stack } g) :
    Walks M (.block [.loop a] :: b) s g := by
  obtain ⟨i, hi⟩ := run
  obtain ⟨j, hj⟩ := rest
  have step : ∀ n (u : State), perform M (n + 1) (.block [.loop a] :: b) u =
      b.foldl (onward M (perform M n))
        (perform M n [.loop a] { u with stack := [] } >>= joined [] u.stack) := fun _ _ => rfl
  have once : ∀ n ≥ i, perform M (n + 1) [.loop a] { s with stack := [] } =
      perform M n [.loop a] { t with stack := [] } := by
    intro n h
    simp only [perform, List.foldl_cons, List.foldl_nil, onward, act, hi n h,
      Option.bind_eq_bind, Option.bind_some, rejoined, nowWords_eq, nowNat_eq,
      BitVec.ofNat_toNat, BitVec.setWidth_eq]
  have first := hj (j + 1) (by omega)
  rw [step] at first
  cases found : perform M j [.loop a] { t with stack := [] } with
  | none =>
    rw [show perform M j [.loop a] { ({ t with stack := s.stack } : State) with stack := [] } =
      none from found] at first
    simp only [Option.bind_eq_bind, Option.bind_none, noneOn, reduceCtorEq] at first
  | some mid =>
    refine ⟨max i j + 2, ?_⟩
    rintro (_|_|n) h
    · omega
    · omega
    have more := hj (n + 2) (by omega)
    rw [step] at more ⊢
    rw [once n (by omega), morePerform M (show j ≤ n by omega) _ _ _ found]
    rw [show perform M (n + 1) [.loop a] { ({ t with stack := s.stack } : State) with stack := [] } =
      some mid from morePerform M (show j ≤ n + 1 by omega) _ _ _ found] at more
    exact more

private theorem meets {x y z : Option Ty} (h : meet x y = some z) {ty' : Ty} :
    (x = some ty' → z = some ty') ∧ (y = some ty' → z = some ty') := by
  cases x <;> cases y <;> simp_all [meet]

private theorem Labels.back_deeper {k j : Nat} {f : Bool} (h : (L.deeper k).back.map
    (fun k => if f then k else k + 1) = some j) :
    ∃ j', j = j' + k ∧ L.back.map (fun k => if f then k else k + 1) = some j' := by
  cases eq : L.back with
  | none => simp [Labels.deeper, eq] at h
  | some b =>
    simp only [Labels.deeper, eq, Option.map_some, Option.some.injEq] at h ⊢
    refine ⟨_, ?_, rfl⟩
    rw [← h]
    split <;> omega

private theorem Labels.out_deeper {k j : Nat} (h : (L.deeper k).out = some j) :
    ∃ j', j = j' + k ∧ L.out = some j' := by
  cases eq : L.out with
  | none => simp [Labels.deeper, eq] at h
  | some b =>
    simp only [Labels.deeper, eq, Option.map_some, Option.some.injEq] at h ⊢
    exact ⟨b, h.symm, rfl⟩

/-- Both arms of an `if` that is a statement. -/
private theorem Comes.arms {test : Bool} {yes no : List Ins} {arm res : Option Ty}
    (top : t.stack = word (.b test) :: st) (fits : ∀ ty', arm = some ty' → res = some ty')
    (inside : Comes M free (if test then yes else no) { t with stack := [] } w
      (Fits S (L.deeper 1) slots Γ ρ [] d arm) r) :
    Comes M free [.arms (res.map tag) yes no] t w (Fits S L slots Γ ρ st d res) r := by
  have go {g g'} (run : Walks M (if test then yes else no) { t with stack := [] } g)
      (next : joined (res.map tag).toList st g = some g') :
      Walks M [.arms (res.map tag) yes no] t g' := by
    obtain ⟨k, steps⟩ := run
    refine ⟨k+1, ?_⟩
    rintro (_|n) hn
    · omega
    have chosen := steps n (by omega)
    cases test <;> simp [perform, onward, act, top, word] at chosen ⊢ <;>
      simp [chosen, next]
  cases inside with
  | fail run status wrote => exact .fail (go run rfl) status wrote
  | limit may run hit => exact .limit may (go run rfl) hit
  | @done e g run fine wrote =>
    match e, g, fine with
    | .value v, .next u, ⟨ty', σ, one, good, stack, s⟩ =>
      cases fits _ one
      exact .done (g := .next { u with stack := word v :: st })
        (go run (by simp [joined, stack, goodLane good, guard]))
        ⟨ty', σ, rfl, good, rfl, s.with _⟩ wrote
    | .past ρ', .next u, ⟨one, stack, more, σ, eq, s⟩ =>
      cases fits _ one
      exact .done (g := .next { u with stack := word (.i 0) :: st })
        (go run (by simp [joined, stack, word, laneOf, tag, guard]))
        ⟨rfl, rfl, more, σ, eq, s.with _⟩ wrote
    | .leave f ρ', .jump j u, ⟨at', more, σ, eq, s⟩ =>
      obtain ⟨j', rfl, found⟩ := Labels.back_deeper at'
      exact .done (g := .jump j' u) (go run rfl) ⟨found, more, σ, eq, s⟩ wrote
    | .give v, .jump j u, ⟨at', good, read, σ, s⟩ =>
      obtain ⟨j', rfl, found⟩ := Labels.out_deeper at'
      exact .done (g := .jump j' u) (go run rfl) ⟨found, good, read, σ, s⟩ wrote

/-- The end of the body of a loop is as good as `continue`. -/
private def looped : End → End
  | .past ρ => .leave true ρ
  | e => e

private theorem looped_turned (n : Nat) (x y : Env → Said End) (e : End) :
    turned n x y (looped e) = turned n x y e := by cases e <;> rfl

/-- After the body of a loop its value is dropped and a branch goes to the top. -/
private theorem Comes.turn {ty : Option Ty}
    (h : Comes M free a s w (Fits S L.inside slots Γ ρ [] d ty) (.ok e))
    (no : ∀ v, e ≠ .value v) :
    Comes M free (a ++ again ty) s w (Fits S L.inside slots Γ ρ [] d none)
      (.ok (looped e)) := by
  cases h with
  | limit may run hit => exact .limit may (run.sticky _) hit
  | @done _ g run fine wrote =>
    match e, g, fine with
    | .value v, _, _ => exact absurd rfl (no v)
    | .leave f ρ', .jump j u, ⟨at', rest⟩ => exact .done (run.away _) ⟨at', rest⟩ wrote
    | .give v, .jump j u, ⟨at', rest⟩ => exact .done (run.away _) ⟨at', rest⟩ wrote
    | .past ρ', .next u, ⟨one, stack, more, σ, eq, s⟩ =>
      subst one
      refine .done (g := .jump 0 { u with stack := [] }) (run.chain ⟨1, ?_⟩)
        ⟨rfl, more, σ, eq, s.with _⟩ wrote
      rintro (_|n) h
      · omega
      simp [again, perform, onward, act, stack]

private theorem Comes.breaks {c : Fault} (h : Comes M free a { s with stack := [] } w ok (.error c)) :
    Comes M free (.block [.loop a] :: b) s w ok' (.error c) := by
  have out {o} (run : Walks M a { s with stack := [] } (.stop o)) :
      Walks M (.block [.loop a] :: b) s (.stop o) :=
    (Walks.block (.turn (s := { s with stack := [] }) run (by simp) rfl) rfl).sticky b
  cases h with
  | fail run status wrote => exact .fail (out run) status wrote
  | limit may run hit => exact .limit may (out run) hit

private theorem Comes.halts {c : Fault} (h : Comes M free a s w ok (.error c)) (b : List Ins) :
    Comes M free (a ++ b) s w ok' (.error c) := by
  cases h with
  | fail run status wrote => exact .fail (run.sticky b) status wrote
  | limit may run hit => exact .limit may (run.sticky b) hit

/-- Code that always leaves early has nothing after it. -/
private theorem Comes.departs (h : Comes M free a s w (Fits S L slots Γ ρ st d none) r)
    (b : List Ins) : Comes M free (a ++ b) s w (Fits S L slots Γ ρ st d none) r := by
  cases h with
  | fail run status wrote => exact .fail (run.sticky b) status wrote
  | limit may run hit => exact .limit may (run.sticky b) hit
  | @done e g run fine wrote =>
    match e, g, fine with
    | .value _, .next _, ⟨_, _, no, _⟩ => cases no
    | .past _, .next _, ⟨no, _⟩ => cases no
    | .leave _ _, .jump _ _, fine => exact .done (run.away b) fine wrote
    | .give _, .jump _ _, fine => exact .done (run.away b) fine wrote

/-- `if` not `test`, out of the loop. -/
private theorem tested {test : Bool} (top : t.stack = word (.b test) :: st) :
    Walks M [.op (.simple 69), .jumpIf 1] t
      (if test then .next { t with stack := st } else .jump 1 { t with stack := st }) := by
  refine ⟨1, ?_⟩
  rintro (_|n) h
  · omega
  obtain ⟨ls, _, d, h⟩ := t
  cases top
  cases test <;> rfl

private theorem erased {R : α → β → Prop} {as : List α} {bs : List β} (h : Aligned R as bs) :
    ∀ j, Aligned R (as.eraseIdx j) (bs.eraseIdx j) := by
  induction h with
  | nil => exact fun _ => .nil
  | cons one rest ih =>
    intro j
    cases j with
    | zero => exact rest
    | succ j => exact .cons one (ih j)

private theorem inserted {R : α → β → Prop} {p : α} {q : β} : ∀ {as : List α} {bs : List β} {j : Nat},
    as.length = bs.length → as[j]? = some p → Aligned R (p :: as.eraseIdx j) (q :: bs.eraseIdx j) →
    Aligned R as (bs.set j q)
  | [], _, _, _, at', _ => by simp at at'
  | _ :: _, [], _, long, _, _ => by simp at long
  | c :: as, b :: bs, 0, _, at', h => by
    cases at'
    exact h
  | c :: as, b :: bs, j + 1, long, at', h => by
    cases h with
    | cons one h => cases h with
      | cons two h => exact .cons two (inserted (Nat.succ.inj long) at' (.cons one h))

/-- An assignment changes one local, and no other binding has it. -/
private theorem replaces {j : Nat} (here : Here k slots [] [] Γ ρ t) (good : Good ty x)
    (top : t.stack = word x :: st) (slot : slots[i]? = some (tag ty)) (at' : Γ[j]? = some (i, ty))
    (alone : i ∉ (Γ.eraseIdx j).map Prod.fst) :
    ∃ u, Walks M [.op (.setLocal i)] t (.next u) ∧
      Adds t.history.reverse u.history.reverse [] ∧
      Here k slots [] [] Γ (ρ.set j x) u ∧ u.stack = st ∧ u.depth = t.depth := by
  obtain ⟨⟨lanes, live, low⟩, long, room⟩ := here
  rw [List.append_nil, List.append_nil] at live
  have less : Here k slots [] [] (Γ.eraseIdx j) (ρ.eraseIdx j) t := by
    refine ⟨⟨lanes, ?_, low⟩, by simp [List.length_eraseIdx, long], room⟩
    rw [List.append_nil, List.append_nil]
    exact erased live j
  obtain ⟨u, run, silent, ⟨⟨lanes', live', low'⟩, _, room'⟩, stack, depth⟩ :=
    keep (M := M) less good top slot (by rwa [List.append_nil])
  refine ⟨u, run, silent, ⟨⟨lanes', ?_, low'⟩, by simp [long], room'⟩, stack, depth⟩
  rw [List.append_nil, List.append_nil] at live' ⊢
  exact inserted long at' live'

private theorem Left.saves {δ' : Env} {Δ' : Context} (known : S.slots = some slots)
    (free' : S.free (Γ ++ Δ') i ty = true) (l : Left k slots Δ' δ' Γ ρ st d ty x t)
    (rest : ∀ u, Here k slots Δ' δ' ((i, ty) :: Γ) (x :: ρ) u → u.stack = st → u.depth = d →
      Comes M free b u w ok r) :
    Comes M free (.op (.setLocal i) :: b) t w ok r := by
  obtain ⟨slot, fresh⟩ := Site.free_iff known free'
  obtain ⟨u, run, silent, here, stack, depth⟩ := keep (M := M) l.here l.good l.top slot fresh
  exact Walks.leads (a := [.op (.setLocal i)]) (w := []) run silent
    (rest u here stack (depth.trans l.depth))

/-- The body of a function leaves its value in the local of the result, by the
    end or by `return`. -/
private theorem Comes.homed {exits : Bool} {ret : Ty} {z : Val} {y : Piece (Option Ty)}
    (home : S.home = (i, ret)) (held : ∀ p ∈ Γ, p.1 ∈ S.held)
    (value : e = .value z ∨ e = .give z) (fits : y.ty = none ∨ y.ty = some ret)
    (slot : slots[i]? = some (tag ret)) (fresh : i ∉ (Γ ++ []).map Prod.fst)
    (here : Here S.room slots [] [] Γ ρ s)
    (out : L.out = if exits then some 0 else none)
    (inside : ∀ s', Here S.room slots [] [] Γ ρ s' → (s' = s ∨ s' = { s with stack := [] }) →
      Comes M free y.ops s' w (Fits S L slots Γ ρ s'.stack s'.depth y.ty) (.ok e)) :
    Tells M free (homed exits i y) s w (fun z' u => z' = z ∧ Good ret z ∧
      Here S.room slots [] [] ((i, ret) :: Γ) (z :: ρ) u ∧ u.stack = s.stack ∧
        u.depth = s.depth) (.ok z) := by
  have all : ∀ {σ d t}, Stays S slots Γ ρ d σ t → σ = ρ := fun s' =>
    s'.kept.all held here.long s'.here.long
  -- Falls through with the value on the stack.
  have falls : ∀ {s' u}, Walks M y.ops s' (.next u) →
      Fits S L slots Γ ρ s'.stack s'.depth y.ty e (.next u) →
      ∃ u', Walks M (y.ops ++ if y.ty.isSome then [.op (.setLocal i)] else []) s' (.next u') ∧
        Adds u.history.reverse u'.history.reverse [] ∧ Good ret z ∧
        Here S.room slots [] [] ((i, ret) :: Γ) (z :: ρ) u' ∧ u'.stack = s'.stack ∧
        u'.depth = s'.depth := by
    intro s' u run fine
    rcases value with rfl | rfl
    · obtain ⟨ty', σ, one, good, stack, s2⟩ := fine
      cases all s2
      rw [one] at fits
      simp only [reduceCtorEq, Option.some.injEq, false_or] at fits
      subst fits
      obtain ⟨u', run', silent, here', stack', depth'⟩ :=
        keep (M := M) s2.here good stack slot fresh
      refine ⟨u', ?_, silent, good, here', stack', depth'.trans s2.depth⟩
      rw [one]
      exact run.chain run'
    · exact fine.elim
  cases exits with
  | false =>
    cases inside s here (.inl rfl) with
    | limit may run hit => exact .limit may (run.sticky _) hit
    | @done _ g run fine wrote =>
      cases g with
      | next u =>
        obtain ⟨u', run', silent, good, here', stack, depth⟩ := falls run fine
        exact .done run' ⟨rfl, good, here', stack, depth⟩ (by
          have := wrote.trans silent; rwa [List.append_nil] at this)
      | jump j u =>
        rcases value with rfl | rfl
        · exact fine.elim
        · exact absurd (out.symm.trans fine.1) (by simp)
      | stop o => rcases value with rfl | rfl <;> exact fine.elim
  | true =>
    cases inside { s with stack := [] } (here.with []) (.inr rfl) with
    | limit may run hit => exact .limit may (.block (run.sticky _) rfl) hit
    | @done _ g run fine wrote =>
      cases g with
      | next u =>
        obtain ⟨u', run', silent, good, here', stack, depth⟩ := falls run fine
        exact .done (t := { u' with stack := s.stack })
          (.block run' (by simp [joined, show u'.stack = [] from stack, guard]))
          ⟨rfl, good, here'.with _, rfl, depth⟩ (by
          have := wrote.trans silent; rwa [List.append_nil] at this)
      | jump j u =>
        rcases value with rfl | rfl
        · exact fine.elim
        obtain ⟨at', good, read, σ, s2⟩ := fine
        cases out.symm.trans at'
        cases all s2
        rw [home] at good read
        refine .done (t := { u with stack := s.stack }) (.block (run.away _) rfl)
          ⟨rfl, good, ?_, rfl, s2.depth⟩ wrote
        obtain ⟨⟨lanes, live, low⟩, long, room⟩ := s2.here
        exact ⟨⟨lanes, .cons ⟨good, read⟩ live, low⟩, congrArg Nat.succ long, room⟩
      | stop o => rcases value with rfl | rfl <;> exact fine.elim

private theorem Comes.homeless {exits : Bool} {y : Piece (Option Ty)} {c : Fault}
    {fine : α → State → Prop} {okay : State → End → Go → Prop} (here : Here S.room slots [] [] Γ ρ s)
    (inside : ∀ s', Here S.room slots [] [] Γ ρ s' → (s' = s ∨ s' = { s with stack := [] }) →
      Comes M free y.ops s' w (okay s') (.error c)) :
    Tells M free (Speak.homed exits i y) s w fine (.error c) := by
  cases exits with
  | false =>
    cases inside s here (.inl rfl) with
    | fail run status wrote => exact .fail (run.sticky _) status wrote
    | limit may run hit => exact .limit may (run.sticky _) hit
  | true =>
    cases inside { s with stack := [] } (here.with []) (.inr rfl) with
    | fail run status wrote => exact .fail (.block (run.sticky _) rfl) status wrote
    | limit may run hit => exact .limit may (.block (run.sticky _) rfl) hit

-- The guard supplies the range proof. In the plain case the actual
-- machine instruction changes only the two top operands.
private theorem incrementRun {way : Way} (p : Int) (hp : fits p) (safe : fits (p + 1))
    (frame : Frame slots Γ ρ s) (room : ∀ k, way = some k → Scratch slots Γ k) :
    Gives bare (increment way) {s with stack := word (.i 1) :: word (.i p) :: s.stack}
      (Post slots Γ ρ s .int) (.ok (.i (p + 1))) := by
  cases way with
  | none =>
    have next : arith .add p 1 = .ok (.i (p + 1)) := by
      simp [arith, CheckedArith.binary, CheckedArith.checked, ofHost,
        Int.not_lt.mpr safe.1, Int.not_lt.mpr safe.2]
    rw [← next]
    exact arithRun .add p 1 hp (by unfold fits; decide) frame room
  | some _ =>
    refine .done (t := {s with stack := word (.i (p + 1)) :: s.stack})
      ⟨1, ?_⟩ ⟨safe, rfl, rfl, frame⟩
    rintro (_|n) h
    · omega
    have result : word (.i (p + 1)) = Word.i64 (BitVec.ofInt 64 p + BitVec.ofInt 64 1) :=
      congrArg Word.i64 (BitVec.ofInt_add p 1)
    rw [result]
    rfl

/-- The start of a turn of a `for`: the number is below the limit and the next one
    is counted, or the loop is left. -/
private theorem spins {way : Way} {c n : Nat} {p q : Int} {tail : Env}
    (here : Here k slots [] [] ((n, .int) :: (c, .int) :: Γ) (.i q :: .i p :: tail) t)
    (empty : t.stack = []) (slot : slots[n + 1]? = some 126) (slot' : slots[c]? = some 126)
    (fresh : n + 1 ∉ (((n, .int) :: (c, .int) :: Γ : Context) ++ []).map Prod.fst)
    (alone : c ∉ ((n, .int) :: Γ : Context).map Prod.fst)
    (room : ∀ k, way = some k → Scratch slots
      (((n + 1, .int) :: (n, .int) :: (c, .int) :: Γ) ++ []) k) :
    if p < q then
      Tells M free (spin way c n (n + 1)) t [] (fun (_ : Unit) u =>
        Here k slots [] [] ((n + 1, .int) :: (n, .int) :: (c, .int) :: Γ)
          (.i p :: .i q :: .i (p + 1) :: tail) u ∧ u.stack = [] ∧ u.depth = t.depth) (.ok ())
    else (∀ u, u.depth = t.depth →
        Here k slots [] [] ((n, .int) :: (c, .int) :: Γ) (.i q :: .i p :: tail) u →
        ok e (.jump 1 u)) → Comes M free (spin way c n (n + 1)) t [] ok (.ok e) := by
  have ints : fits q ∧ fits p := by
    obtain ⟨_, live, _⟩ := here.frame
    cases live with
    | cons a live => cases live with
      | cons b _ => exact ⟨a.1, b.1⟩
  have read (j : Nat) {l v t Γ ρ} (h : Here k slots [] [] Γ ρ t) (a : Γ[j]? = some (l, .int))
      (b : ρ[j]? = some v) : Tells M free [.op (.get l)] t []
        (Left k slots [] [] Γ ρ t.stack t.depth .int) (.ok v) :=
    settle (ops := [.get l]) h rfl (localRead h.frame (by rwa [List.append_nil])
      (by rwa [List.append_nil])) rfl
  have test : Tells M free ([.op (.get c)] ++ ([.op (.get n)] ++ [.op (.simple (cmpByte .int .lt))]))
      t ([] ++ ([] ++ [])) (Left k slots [] [] ((n, .int) :: (c, .int) :: Γ) (.i q :: .i p :: tail)
        [] t.depth .bool) (.ok (.b (evalCmp .lt p q))) := by
    refine (read 1 here rfl rfl).then fun t1 l1 => ?_
    refine (read 0 l1.here rfl rfl).then fun t2 l2 => ?_
    exact basic (ops := [.simple (cmpByte .int .lt)]) l2.here
      (l2.top.trans (congrArg _ (l1.top.trans (congrArg _ empty)))) (l2.depth.trans l1.depth)
      (compareI bare _ .lt _ _ ints.2 ints.1) rfl
  have shape : spin way c n (n + 1) = ([.op (.get c)] ++ ([.op (.get n)] ++
      [.op (.simple (cmpByte .int .lt))])) ++ ([.op (.simple 69), .jumpIf 1] ++
      ([.op (.get c)] ++ (.op (.setLocal (n + 1)) :: ([.op (.get c)] ++ ([.op (.c64 1)] ++
      (ups (increment way) ++ [.op (.setLocal c)])))))) := rfl
  rw [shape]
  split
  · rename_i lt
    rw [show evalCmp .lt p q = true from decide_eq_true lt] at test
    have next : fits (p + 1) := by
      have ⟨_, high⟩ := ints.1
      have ⟨low, _⟩ := ints.2
      unfold fits
      omega
    have quiet : calm (increment way) = true := by cases way <;> rfl
    refine Tells.then (w := []) (v := []) test fun t2 l2 => ?_
    refine Tells.after (w := []) (v := []) (tested l2.top) (.same rfl) ?_
    have at0 := l2.here.with []
    refine Tells.then (w := []) (v := []) (read 1 at0 rfl rfl) fun t3 l3 => ?_
    obtain ⟨t4, run4, silent4, h4, stack4, depth4⟩ := keep (M := M) l3.here l3.good l3.top slot fresh
    refine Tells.after (a := [.op (.setLocal (n + 1))]) (w := []) (v := []) run4 silent4 ?_
    refine Tells.then (w := []) (v := []) (read 2 h4 rfl rfl) fun t5 l5 => ?_
    refine Tells.then (w := []) (v := []) (basic (ops := [.c64 1]) l5.here l5.top l5.depth
      (pushI bare _ 1 (by unfold fits; decide)) rfl) fun t6 l6 => ?_
    have sum := settle (M := M) (free := free) (st := []) l6.here
      (l6.top.trans (by rw [stack4]))
      (incrementRun p ints.2 next (l6.here.with []).frame room) quiet
    refine Tells.then (w := []) (v := []) sum fun t7 l7 => ?_
    obtain ⟨t8, run8, silent8, h8, stack8, depth8⟩ := replaces (M := M) (j := 2) l7.here l7.good
      l7.top slot' rfl (by
        simp only [List.map_cons, List.append_nil, List.mem_cons,
          not_or] at fresh alone
        simp only [List.eraseIdx_cons_succ, List.eraseIdx_cons_zero, List.map_cons, List.mem_cons,
          not_or]
        exact ⟨fun eq => fresh.2.1 eq.symm, alone⟩)
    exact .done run8 ⟨h8, stack8, by
      rw [depth8, l7.depth, l6.depth, depth4, l3.depth]; exact l2.depth⟩ silent8
  · rename_i ge
    rw [show evalCmp .lt p q = false from decide_eq_false ge] at test
    intro fine
    refine Tells.leads (w := []) (v := []) test fun t2 l2 => ?_
    exact .done ((tested l2.top).away _) (fine _ l2.depth (l2.here.with [])) (.same rfl)
end

/-- Every function of the program is in the module, with the code that `framed`
    gives for some choice of locals. -/
structure Linked (W : World) (M : CoreBytes.Program) (free : Prop) : Prop where
  base : M.imports = W.base
  low : 7 ≤ W.base
  loose : W.ranks = none → free
  each : ∀ f fd, W.P[f]? = some fd → ∃ S extra rt, S.room = W.rank f ∧
    framed W S f fd extra = some rt ∧ M.funcs[f]? = some rt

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

private theorem pushed {t : State} {v : Val} (h : Left k slots Δ δ Γ ρ st d ty v t) :
    t.stack = word v :: st := h.top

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

/-- What the rest of a call gives, after the arguments. -/
private def whole (P : List TalkFun) (n : Nat) (fd : TalkFun) (vs : Env) : Said Val :=
  andThen (sayAll P n 1 vs fd.requires) fun _ => andThen (sayBody P n vs fd.body) result

private theorem wholly {P : List TalkFun} {n : Nat} {fd : TalkFun} {vs : Env} {r w}
    (h : andThen (sayAll P n 1 vs fd.requires) (fun _ =>
      andThen (andThen (sayBody P n vs fd.body) result) fun v =>
      andThen (sayAll P n 2 (v :: vs) fd.ensures) fun _ => tell (.ok v)) = some (r, w))
    (none' : fd.ensures = []) : ∃ u v, whole P n fd vs = some (u, v) ∧ u = r ∧ v = w := by
  have last : ∀ v ρ {r w}, andThen (sayAll P n 2 ρ fd.ensures) (fun _ => tell (.ok v)) =
      some (r, w) → r = .ok (v : Val) ∧ w = [] := by
    intro v ρ r w h
    cases n with
    | zero => cases h
    | succ n =>
      simp only [sayAll, none'] at h
      obtain ⟨rfl, rfl⟩ := toldAll (show tell (.ok v) = some (r, w) by simpa [andThen, tell] using h)
      exact ⟨rfl, rfl⟩
  refine ⟨r, w, ?_, rfl, rfl⟩
  unfold whole
  replace h := parted h
  rcases h with ⟨c, a, rfl⟩ | ⟨x, u1, u2, a, h, rfl⟩
  · rw [a]; rfl
  rw [a]
  replace h := parted h
  rcases h with ⟨c, b, rfl⟩ | ⟨v, u3, u4, b, h, rfl⟩
  · simp only [andThen] at b ⊢; rw [b]; rfl
  obtain ⟨rfl, rfl⟩ := last _ _ h
  simp only [andThen] at b ⊢; rw [b, List.append_nil]; rfl

/-- The code goes back to the start of the function with new parameters. What the source
    still has to do is a call with these, and it takes less fuel. -/
private structure Jumps (P : List TalkFun) (M : CoreBytes.Program) (fd : TalkFun) (k : Nat)
    (slots : Slots) (d : BitVec 32) (n lab : Nat) (ops : List Ins) (s : State) (w : Written)
    (r : Except Fault Val) : Prop where
  goes : ∃ t vs w1 w2 m, Walks M ops s (.jump lab t) ∧
    Adds s.history.reverse t.history.reverse w1 ∧ w = w1 ++ w2 ∧ m < n ∧
    whole P m fd vs = some (r, w2) ∧ Here k slots [] [] (paramCtx fd.params) vs t ∧ t.depth = d

section
variable {P : List TalkFun} {fd : TalkFun} {n lab : Nat} {r : Except Fault Val}

private theorem Jumps.grow (h : Jumps P M fd k slots d n lab a s w r) :
    Jumps P M fd k slots d (n + 1) lab a s w r := by
  obtain ⟨t, vs, w1, w2, m, run, wrote, eq, less, rest⟩ := h
  exact ⟨t, vs, w1, w2, m, run, wrote, eq, Nat.lt_succ_of_lt less, rest⟩

private theorem Jumps.away (h : Jumps P M fd k slots d n lab a s w r) (b : List Ins) :
    Jumps P M fd k slots d n lab (a ++ b) s w r := by
  obtain ⟨t, vs, w1, w2, m, run, rest⟩ := h
  exact ⟨t, vs, w1, w2, m, run.away b, rest⟩

private theorem Jumps.after (h : Jumps P M fd k slots d n lab b t v r)
    (run : Walks M a s (.next t)) (silent : Adds s.history.reverse t.history.reverse w) :
    Jumps P M fd k slots d n lab (a ++ b) s (w ++ v) r := by
  obtain ⟨u, vs, w1, w2, m, run', wrote, rfl, rest⟩ := h
  exact ⟨u, vs, w ++ w1, w2, m, run.chain run', silent.trans wrote, (List.append_assoc ..).symm, rest⟩

private theorem Jumps.arms {test : Bool} {yes no : List Ins} {res : Option Nat}
    (top : t.stack = word (.b test) :: st)
    (arm : Jumps P M fd k slots d n (lab + 1) (if test then yes else no)
      { t with stack := [] } w r) :
    Jumps P M fd k slots d n lab [.arms res yes no] t w r := by
  obtain ⟨u, vs, w1, w2, m, ⟨i, steps⟩, rest⟩ := arm
  refine ⟨u, vs, w1, w2, m, ⟨i + 1, ?_⟩, rest⟩
  rintro (_|n) hn
  · omega
  have chosen := steps n (by omega)
  cases test <;> simp [perform, onward, act, top, word] at chosen ⊢ <;> simp [chosen, joined]

private theorem Jumps.block (h : Jumps P M fd k slots d n (lab + 1) a
    { s with stack := [] } w r) : Jumps P M fd k slots d n lab [.block a] s w r := by
  obtain ⟨u, vs, w1, w2, m, run, rest⟩ := h
  exact ⟨u, vs, w1, w2, m, .block run rfl, rest⟩

/-- After code that gives a value. -/
private theorem Tells.over {fine : α → State → Prop} {y : α} {ok : β → State → Prop}
    {r' : Except Fault β} (h : Tells M free a s w fine (.ok y))
    (next : ∀ t, fine y t → Tells M free b t v ok r' ∨ Jumps P M fd k slots d n lab b t v r) :
    Tells M free (a ++ b) s (w ++ v) ok r' ∨ Jumps P M fd k slots d n lab (a ++ b) s (w ++ v) r := by
  cases h with
  | limit may run hit => exact .inl (.limit may (run.sticky b) hit)
  | done run post wrote => exact (next _ post).imp (.after run wrote) (·.after run wrote)

private theorem restarts {st : List Word} : ∀ (i : Nat) (vs : Env) (s : State), i ≤ vs.length →
    s.locals.map laneOf = slots →
    (∀ j x, j < i → vs[j]? = some x → slots[j]? = some (laneOf (word x))) →
    s.stack = ((vs.take i).map word).reverse ++ st →
    ∃ t, Walks M (restart i) s (.next t) ∧ t.history = s.history ∧ t.depth = s.depth ∧
      t.locals.map laneOf = slots ∧ (∀ j, j < i → t.locals[j]? = (vs[j]?).map word) ∧
      ∀ j, i ≤ j → t.locals[j]? = s.locals[j]?
  | 0, _, s, _, lanes, _, _ =>
    ⟨s, still s, rfl, rfl, lanes, fun _ h => absurd h (by omega), fun _ _ => rfl⟩
  | i + 1, vs, s, low, lanes, slot, top => by
    have at' : vs[i]? = some vs[i] := List.getElem?_eq_getElem low
    have lane := slot i _ (Nat.lt_succ_self i) at'
    rw [List.take_add_one, at', Option.toList_some, List.map_append, List.reverse_append] at top
    change s.stack = word vs[i] :: (((vs.take i).map word).reverse ++ st) at top
    rw [← lanes, List.getElem?_map] at lane
    obtain ⟨old, found, same⟩ := Option.map_eq_some_iff.mp lane
    obtain ⟨short, eq⟩ := List.getElem?_eq_some_iff.mp found
    let u : State := { s with
      locals := s.locals.set i (word vs[i])
      stack := ((vs.take i).map word).reverse ++ st }
    have run : Walks M [.op (.setLocal i)] s (.next u) := by
      refine ⟨1, ?_⟩
      rintro (_|n) h
      · omega
      simp [perform, onward, act, flat, step, top, found, same, u, guard]
    have lanes' : u.locals.map laneOf = slots := by
      rw [← lanes]
      apply List.ext_getElem?
      intro j
      simp only [u, List.getElem?_map, List.getElem?_set]
      split
      · rename_i eq'
        subst eq'
        simp [short, eq, same]
      · rfl
    obtain ⟨t, run', hist, depth, lanes'', new, old'⟩ := restarts i vs u (by omega) lanes'
      (fun j x lt => slot j x (by omega)) rfl
    refine ⟨t, Walks.chain (a := [.op (.setLocal i)]) run run', hist, depth, lanes'',
      fun j lt => ?_, fun j ge => ?_⟩
    · rcases Nat.lt_or_eq_of_le (Nat.le_of_lt_succ lt) with lt' | rfl
      · exact new j lt'
      · rw [old' j (Nat.le_refl _), at']
        simp [u, short]
    · rw [old' j (by omega)]
      simp [u, show i ≠ j by omega]

/-- The arguments are on the stack: they become the parameters. -/
private theorem starts {vs : Env} (given : Aligned Good fd.params vs)
    (front : ∀ (j : Nat) (ty : Ty), fd.params[j]? = some ty → slots[j]? = some (tag ty))
    (here : Here k slots [] [] Γ ρ t) (top : t.stack = (vs.map word).reverse ++ st) :
    ∃ u, Walks M (restart fd.params.length) t (.next u) ∧ u.history = t.history ∧
      u.depth = t.depth ∧ Here k slots [] [] (paramCtx fd.params) vs u := by
  have size : fd.params.length = vs.length := by
    simpa using (congrArg List.length (argLane given)).symm
  obtain ⟨u, run, hist, depth, lanes, new, _⟩ := restarts (M := M) (st := st) vs.length vs t
    (Nat.le_refl _) here.frame.1 (fun j x lt at' => by
      have lane := congrArg (·[j]?) (argLane given)
      simp only [List.getElem?_map, at', Option.map_some] at lane
      obtain ⟨ty, found, eq⟩ := Option.map_eq_some_iff.mp lane.symm
      rw [front j ty found, eq]) (by rw [List.take_length]; exact top)
  rw [size]
  refine ⟨u, run, hist, depth, ⟨lanes, ?_, by rw [depth]; exact here.frame.2.2⟩, ?_,
    by rw [depth]; exact here.room⟩
  · rw [List.append_nil, List.append_nil]
    refine argSlots given _ 0 fun j => ?_
    rw [Nat.zero_add, Nat.zero_add]
    by_cases lt : j < vs.length
    · rw [new j lt, List.getElem?_append_left (by simpa using lt), List.getElem?_map]
    · rw [List.getElem?_append_right (by simpa using Nat.le_of_not_lt lt), List.getElem?_drop,
        List.length_map]
      congr 1
      omega
  · simpa [paramCtx] using size
end

/-- The value of the function that the end of its body gives. -/
private def Value : Except Fault End → Except Fault Val → Prop
  | .error c, r => r = .error c
  | .ok (.value v), r | .ok (.give v), r => r = .ok v
  | _, _ => False

/-- A value at the end of a function that starts again: it is there, or the code goes to
    the start with what remains to be done. -/
private theorem finals {W : World} {fd : TalkFun} (none' : fd.ensures = []) :
    ∀ n, (∀ m ≤ n, Follows W M free m) →
    ∀ {ρ e r w}, say W.P n ρ e = some (r, w) → ∀ {S : Site} {slots Γ over i x},
    S.slots = some slots → W.P[S.self]? = some fd →
    (∀ (j : Nat) (ty : Ty), fd.params[j]? = some ty → slots[j]? = some (tag ty)) →
    last W S Γ over i e = some x → ∀ s, Here S.room slots [] [] Γ ρ s →
    Tells M free x.ops s w (Left S.room slots [] [] Γ ρ s.stack s.depth x.ty) r ∨
      Jumps W.P M fd S.room slots s.depth n over x.ops s w r
  | 0, _ => by intro h; cases h
  | n + 1, all => by
    rename_i ρ e r w
    intro h S slots Γ over i x known found front made s here
    have ih := all n (Nat.le_succ _)
    have less := @finals W fd none' n (fun m low => all m (Nat.le_succ_of_le low))
    have plain' : ∀ {x}, expr W S [] Γ i e = some x →
        Tells M free x.ops s w (Left S.room slots [] [] Γ ρ s.stack s.depth x.ty) r ∨
        Jumps W.P M fd S.room slots s.depth (n + 1) over x.ops s w r := fun made =>
      .inl ((all (n + 1) (Nat.le_refl _)).expr h known made s here)
    have true' : ∀ {t : State} {st d} (b : Bool), Here S.room slots [] [] Γ ρ t →
        t.stack = st → t.depth = d →
        Tells M free [.op (.c32 (if b then 1 else 0))] t []
          (Left S.room slots [] [] Γ ρ st d .bool) (.ok (.b b)) := by
      intro t st d b here at' depth
      exact basic (ops := [.c32 (if b then 1 else 0)]) here at' depth (pushB bare { t with stack := st } b) rfl
    -- One arm of an `if`, chosen by `test`.
    have arm : ∀ {test : Bool} {yes no : List Ins} {ty : Ty} {t : State} {w r},
        Left S.room slots [] [] Γ ρ s.stack s.depth .bool (.b test) t →
        (∀ u, Here S.room slots [] [] Γ ρ u →
          Tells M free (if test then yes else no) u w (Left S.room slots [] [] Γ ρ u.stack u.depth ty) r ∨
          Jumps W.P M fd S.room slots u.depth n (over + 1) (if test then yes else no) u w r) →
        Tells M free [.arms (some (tag ty)) yes no] t w (Left S.room slots [] [] Γ ρ s.stack s.depth ty) r ∨
        Jumps W.P M fd S.room slots s.depth (n + 1) over [.arms (some (tag ty)) yes no] t w r := by
      intro test yes no ty t w r l inside
      rcases inside { t with stack := [] } (l.here.with []) with h | h
      · refine .inl (Speak.arms l.top h ?_)
        intro y u left
        exact ⟨y, left.top, left.good, left.good, rfl, left.depth.trans l.depth, left.here.with _⟩
      · exact .inr (.grow (.arms l.top (l.depth ▸ h)))
    cases e with
    | and a b =>
      simp only [say] at h
      simp only [last, Option.bind_eq_some_iff] at made
      obtain ⟨x, mx, y, my, made⟩ := made
      split at made
      case isFalse => contradiction
      rename_i side
      cases made
      replace h := parted h
      rcases h with ⟨c, l, rfl⟩ | ⟨v, u1, u2, l, h, rfl⟩
      · exact .inl ((ih.expr l known mx s here).ends _)
      refine (ih.expr l known mx s here).over fun t1 l1 => ?_
      rw [side.1] at l1
      refine (?_ : _ ∨ _)
      replace h := chose h
      rcases h with ⟨rfl, h⟩ | ⟨rfl, h⟩
      · exact arm (ty := .bool) l1 fun u hu => side.2 ▸ less h known found front my u hu
      · obtain ⟨rfl, rfl⟩ := toldAll h
        exact arm (ty := .bool) l1 fun u hu => .inl (true' false hu rfl rfl)
    | or a b =>
      simp only [say] at h
      simp only [last, Option.bind_eq_some_iff] at made
      obtain ⟨x, mx, y, my, made⟩ := made
      split at made
      case isFalse => contradiction
      rename_i side
      cases made
      replace h := parted h
      rcases h with ⟨c, l, rfl⟩ | ⟨v, u1, u2, l, h, rfl⟩
      · exact .inl ((ih.expr l known mx s here).ends _)
      refine (ih.expr l known mx s here).over fun t1 l1 => ?_
      rw [side.1] at l1
      replace h := chose h
      rcases h with ⟨rfl, h⟩ | ⟨rfl, h⟩
      · obtain ⟨rfl, rfl⟩ := toldAll h
        exact arm (ty := .bool) l1 fun u hu => .inl (true' true hu rfl rfl)
      · exact arm (ty := .bool) l1 fun u hu => side.2 ▸ less h known found front my u hu
    | ite c a b =>
      simp only [say] at h
      simp only [last, Option.bind_eq_some_iff] at made
      obtain ⟨g, mg, x, mx, y, my, made⟩ := made
      split at made
      case isFalse => contradiction
      rename_i side
      cases made
      replace h := parted h
      rcases h with ⟨c, l, rfl⟩ | ⟨v, u1, u2, l, h, rfl⟩
      · exact .inl ((ih.expr l known mg s here).ends _)
      refine (ih.expr l known mg s here).over fun t1 l1 => ?_
      rw [side.1] at l1
      replace h := chose h
      rcases h with ⟨rfl, h⟩ | ⟨rfl, h⟩
      · exact arm l1 fun u hu => less h known found front mx u hu
      · exact arm l1 fun u hu => side.2 ▸ less h known found front my u hu
    | call f es =>
      simp only [last] at made
      split at made
      case isFalse => exact plain' made
      rename_i eq
      subst eq
      simp only [Option.bind_eq_some_iff] at made
      obtain ⟨xs, mxs, fd', found', made⟩ := made
      cases found.symm.trans found'
      split at made
      case isFalse => contradiction
      rename_i same
      cases made
      simp only [say] at h
      replace h := parted h
      rcases h with ⟨c, l, rfl⟩ | ⟨vs, u1, u2, l, h, rfl⟩
      · exact .inl ((ih.args l known mxs s here).ends _)
      refine (ih.args l known mxs s here).over fun t1 ⟨given, top, depth, here1⟩ => .inr ?_
      rw [same] at given
      simp only [found] at h
      split at h
      case isFalse => contradiction
      rw [nowEnv_eq] at h
      obtain ⟨_, _, said, rfl, rfl⟩ := wholly h none'
      obtain ⟨u, run, hist, down, here2⟩ := starts (M := M) given front here1 top
      refine ⟨u, vs, [], _, n, run.chain ⟨1, ?_⟩, .same (by rw [hist]), rfl, Nat.lt_succ_self n,
        said, here2, down.trans depth⟩
      rintro (_|n) h
      · omega
      · rfl
    | _ => exact plain' (by simpa only [last] using made)


/-- The code starts again and gives the result `r` of the block for the function. -/
private def Far (P : List TalkFun) (M : CoreBytes.Program) (fd : TalkFun) (S : Site) (L : Labels)
    (slots : Slots) (d : BitVec 32) (n : Nat) (ops : List Ins) (s : State) (w : Written)
    (r : Except Fault End) : Prop :=
  ∃ k r', L.over = some k ∧ Value r r' ∧ Jumps P M fd S.room slots d n k ops s w r'

/-- `Comes` for the code of a block, or it starts the function again. -/
private def Goes (P : List TalkFun) (M : CoreBytes.Program) (free : Prop) (fd : TalkFun) (S : Site)
    (L : Labels) (slots : Slots) (Γ : Context) (ρ : Env) (st : List Word) (d : BitVec 32)
    (ty : Option Ty) (n : Nat) (ops : List Ins) (s : State) (w : Written)
    (r : Except Fault End) : Prop :=
  Comes M free ops s w (Fits S L slots Γ ρ st d ty) r ∨ Far P M fd S L slots d n ops s w r

section
variable {P : List TalkFun} {fd : TalkFun} {n : Nat} {r : Except Fault End} {S : Site} {L : Labels}
  {ty' : Option Ty} {e : End}

private theorem Labels.over_deeper {j k : Nat} (h : (L.deeper k).over = some j) :
    ∃ j', j = j' + k ∧ L.over = some j' := by
  cases eq : L.over with
  | none => simp [Labels.deeper, eq] at h
  | some b =>
    simp only [Labels.deeper, eq, Option.map_some, Option.some.injEq] at h ⊢
    exact ⟨b, h.symm, rfl⟩

private theorem Goes.maps {Γ' : Context} {ρ' : Env} {st' : List Word} {ty₁ ty₂ : Option Ty}
    (h : Goes P M free fd S L slots Γ ρ st d ty₁ n a s w r)
    (convert : ∀ e g, Fits S L slots Γ ρ st d ty₁ e g → Fits S L slots Γ' ρ' st' d ty₂ e g) :
    Goes P M free fd S L slots Γ' ρ' st' d ty₂ (n + 1) a s w r :=
  h.imp (·.maps convert) fun ⟨k, r', at', same, h⟩ => ⟨k, r', at', same, h.grow⟩

private theorem Goes.grow (h : Goes P M free fd S L slots Γ ρ st d ty' n a s w r) :
    Goes P M free fd S L slots Γ ρ st d ty' (n + 1) a s w r := h.maps fun _ _ => id

private theorem Walks.goes (run : Walks M a s (.next t))
    (silent : Adds s.history.reverse t.history.reverse w)
    (rest : Goes P M free fd S L slots Γ ρ st d ty' n b t v r) :
    Goes P M free fd S L slots Γ ρ st d ty' n (a ++ b) s (w ++ v) r :=
  rest.imp (run.leads silent) fun ⟨k, r', at', same, h⟩ => ⟨k, r', at', same, h.after run silent⟩

private theorem Tells.goes {fine : α → State → Prop} {y : α}
    (h : Tells M free a s w fine (.ok y))
    (next : ∀ t, fine y t → Goes P M free fd S L slots Γ ρ st d ty' n b t v r) :
    Goes P M free fd S L slots Γ ρ st d ty' n (a ++ b) s (w ++ v) r := by
  cases h with
  | done run post wrote => exact run.goes wrote (next _ post)
  | limit may run hit => exact .inl (.limit may (run.sticky b) hit)

private theorem Goes.halts {Γ' : Context} {ρ' : Env} {st' : List Word} {ty₁ ty₂ : Option Ty}
    {c : Fault} (h : Goes P M free fd S L slots Γ ρ st d ty₁ n a s w (.error c)) (b : List Ins) :
    Goes P M free fd S L slots Γ' ρ' st' d ty₂ n (a ++ b) s w (.error c) :=
  h.imp (·.halts b) fun ⟨k, r', at', same, h⟩ => ⟨k, r', at', same, h.away b⟩

private theorem Left.goes (known : S.slots = some slots)
    (free' : S.free (Γ ++ []) i ty = true) {Γ' : Context} {ρ' : Env} {st' : List Word} {d'}
    (l : Left k slots [] [] Γ ρ st d ty x t)
    (rest : ∀ u, Here k slots [] [] ((i, ty) :: Γ) (x :: ρ) u → u.stack = st → u.depth = d →
      Goes P M free fd S L slots Γ' ρ' st' d' ty' n b u w r) :
    Goes P M free fd S L slots Γ' ρ' st' d' ty' n (.op (.setLocal i) :: b) t w r := by
  obtain ⟨slot, fresh⟩ := Site.free_iff known free'
  obtain ⟨u, run, silent, here, stack, depth⟩ := keep (M := M) l.here l.good l.top slot fresh
  exact Walks.goes (a := [.op (.setLocal i)]) (w := []) run silent
    (rest u here stack (depth.trans l.depth))

private theorem Goes.arms {test : Bool} {yes no : List Ins} {arm res : Option Ty}
    (top : t.stack = word (.b test) :: st) (fits : ∀ ty', arm = some ty' → res = some ty')
    (inside : Goes P M free fd S (L.deeper 1) slots Γ ρ [] d arm n (if test then yes else no)
      { t with stack := [] } w r) :
    Goes P M free fd S L slots Γ ρ st d res n [.arms (res.map tag) yes no] t w r :=
  inside.imp (.arms top fits) fun ⟨_, r', at', same, h⟩ =>
    have ⟨k, eq, at''⟩ := Labels.over_deeper at'
    ⟨k, r', at'', same, .arms top (eq ▸ h)⟩

private theorem Goes.turn
    (h : Goes P M free fd S L.inside slots Γ ρ [] d ty' n a s w (.ok e)) (no : ∀ v, e ≠ .value v) :
    Goes P M free fd S L.inside slots Γ ρ [] d none n (a ++ again ty') s w (.ok (looped e)) :=
  h.imp (·.turn no) fun ⟨k, r', at', same, h⟩ => ⟨k, r', at', by
    cases e <;> first | exact same | exact same.elim, h.away _⟩

/-- The start of the function is outside of a loop in its body. -/
private theorem Far.outside {r' : Except Fault End} (b : List Ins)
    (h : Far P M fd S L.inside slots d n a { s with stack := [] } w r)
    (keeps : ∀ x, Value r x → Value r' x) :
    Far P M fd S L slots d n (.block [.loop a] :: b) s w r' := by
  obtain ⟨_, x, at', same, t, vs, w1, w2, m, run, rest⟩ := h
  obtain ⟨k, rfl, at''⟩ := Labels.over_deeper (k := 2) at'
  exact ⟨k, x, at'', keeps x same, t, vs, w1, w2, m,
    (Walks.block (.turn (s := { s with stack := [] }) run (by simp) rfl) rfl).away b, rest⟩

/-- One turn of a loop, and what comes after it. -/
private theorem Goes.around {next back : Env → Said End} {u : Written}
    (h : Goes P M free fd S L.inside slots Γ ρ [] d none n a { s with stack := [] } w (.ok e))
    (long : Γ.length = ρ.length) (said : turned ρ.length back next e = some (r, u))
    (top : ∀ σ t, Stays S slots Γ ρ d σ t → t.stack = s.stack → back σ = some (r, u) →
      Goes P M free fd S L slots Γ ρ s.stack d ty' n (.block [.loop a] :: b) t u r)
    (rest : ∀ σ t, Stays S slots Γ ρ d σ t → t.stack = s.stack → next σ = some (r, u) →
      Goes P M free fd S L slots Γ ρ s.stack d ty' n b t u r) :
    Goes P M free fd S L slots Γ ρ s.stack d ty' n (.block [.loop a] :: b) s (w ++ u) r := by
  have out {g g'} (run : Walks M a { s with stack := [] } g) (no : ∀ t, g ≠ .jump 0 t)
      {mid} (one : joined [] [] g = some mid) (two : joined [] s.stack mid = some g') :
      Walks M [.block [.loop a]] s g' :=
    .block (.turn (s := { s with stack := [] }) run no one) two
  have cut {more σ : Env} {t} (s' : Stays S slots Γ ρ d σ t) : outer ρ.length (more ++ σ) = σ := by
    rw [← long, s'.here.long, same_outer]
  rcases h with h | h
  case inr =>
    have same := h
    obtain ⟨_, _, _, same, _⟩ := same
    match e, same with
    | .value _, _ => contradiction
    | .give v, _ =>
      obtain ⟨rfl, rfl⟩ := toldAll said
      rw [List.append_nil]
      exact .inr (h.outside b fun _ => id)
  cases h with
  | limit may run hit => exact .inl (.limit may ((out run (by simp) rfl rfl).sticky b) hit)
  | @done _ g run fine wrote =>
    match e, g, fine with
    | .leave true ρ', .jump j t, ⟨at', more, σ, eq, s'⟩ =>
      cases at'
      subst eq
      simp only [turned, nowEnv_eq, cut s'] at said
      rcases top σ { t with stack := s.stack } (s'.with _) rfl said with h | h
      · cases h with
        | done run' post wrote' => exact .inl (.done (run.again run') post (wrote.trans wrote'))
        | fail run' status wrote' => exact .inl (.fail (run.again run') status (wrote.trans wrote'))
        | limit may run' hit => exact .inl (.limit may (run.again run') hit)
      · obtain ⟨k, r', at'', same, t', vs, w1, w2, m, run', wrote', rfl, rest'⟩ := h
        exact .inr ⟨k, r', at'', same, t', vs, w ++ w1, w2, m, run.again run', wrote.trans wrote',
          (List.append_assoc ..).symm, rest'⟩
    | .leave false ρ', .jump j t, ⟨at', more, σ, eq, s'⟩ =>
      cases at'
      subst eq
      simp only [turned, cut s'] at said
      exact (out run (by simp) rfl rfl).goes (t := { t with stack := s.stack }) wrote
        (rest σ _ (s'.with _) rfl said)
    | .give v, .jump j t, ⟨at', good, read, σ, s'⟩ =>
      obtain ⟨j', rfl, found⟩ := Labels.out_deeper (k := 2) at'
      obtain ⟨rfl, rfl⟩ := toldAll said
      rw [List.append_nil]
      exact .inl (.done (g := .jump j' t) ((out run (by simp) rfl rfl).away b)
        ⟨found, good, read, σ, s'⟩ wrote)

private theorem Goes.breaks {Γ' : Context} {ρ' : Env} {st' : List Word} {ty₁ ty₂ : Option Ty}
    {c : Fault} (h : Goes P M free fd S L.inside slots Γ ρ st d ty₁ n a { s with stack := [] } w (.error c)) :
    Goes P M free fd S L slots Γ' ρ' st' d ty₂ n (.block [.loop a] :: b) s w (.error c) :=
  h.imp .breaks (·.outside b fun _ => id)

private theorem Goes.resumed {σ : Env} (s' : Stays S slots Γ ρ d σ t) (at' : t.stack = st)
    (h : Goes P M free fd S L slots Γ σ t.stack t.depth ty' n a t w r) :
    Goes P M free fd S L slots Γ ρ st d ty' (n + 1) a t w r := by
  rw [at', s'.depth] at h
  exact h.maps fun _ _ f => f.from s'.kept

private theorem Goes.at {d' : BitVec 32} (eq : d' = d)
    (h : Goes P M free fd S L slots Γ ρ st d' ty' n a s w r) :
    Goes P M free fd S L slots Γ ρ st d ty' n a s w r := eq ▸ h
end

/-- Where `fd` can start again it is the function of the site, with its parameters in front. -/
private def Ready (W : World) (S : Site) (L : Labels) (slots : Slots) (fd : TalkFun) : Prop :=
  L.over ≠ none → W.P[S.self]? = some fd ∧ fd.ensures = [] ∧
    ∀ (j : Nat) (ty : Ty), fd.params[j]? = some ty → slots[j]? = some (tag ty)

private theorem Ready.deeper {W : World} {S : Site} {L : Labels} {fd : TalkFun}
    (h : Ready W S L slots fd) (k : Nat) : Ready W S (L.deeper k) slots fd := fun some' =>
  h fun none' => some' (by simp [Labels.deeper, none'])

/-- What `Follows` says, for blocks. -/
private structure Bodies (W : World) (M : CoreBytes.Program) (free : Prop) (fd : TalkFun)
    (n : Nat) : Prop where
  body : ∀ {ρ t r w}, sayBody W.P n ρ t = some (r, w) → ∀ {S slots L Γ i x},
    S.slots = some slots → Ready W S L slots fd → talk W S L Γ i t = some x →
    ∀ s, Here S.room slots [] [] Γ ρ s →
    Goes W.P M free fd S L slots Γ ρ s.stack s.depth x.ty n x.ops s w r
  turn : ∀ {ρ body rest r w}, sayBody W.P n ρ (.turn body rest) = some (r, w) →
    ∀ {S : Site} {slots L Γ c e j z u}, S.slots = some slots → Ready W S L slots fd →
    let Γ' : Context := (e, .int) :: (c, .int) :: Γ
    talk W S L.inside ((e + 1, .int) :: Γ') (e + 2) body = some z →
    talk W S L Γ' j rest = some u →
    S.free (Γ' ++ []) (e + 1) .int = true → S.scratch (((e + 1, .int) :: Γ') ++ []) = true →
    slots[c]? = some 126 → c ∉ ((e, .int) :: Γ : Context).map Prod.fst → c ∉ S.held →
    ∀ s, Here S.room slots [] [] Γ' ρ s →
    Goes W.P M free fd S L slots Γ' ρ s.stack s.depth u.ty n
      (.block [.loop (spin S.way c e (e + 1) ++ (z.ops ++ again z.ty))] :: u.ops) s w r

private theorem bodies {W : World} (linked : Linked W M free) (fd : TalkFun) :
    ∀ n, (∀ m ≤ n, Follows W M free m) → Bodies W M free fd n
  | 0, _ => by constructor <;> intros <;> contradiction
  | n + 1, all => by
    have low := fun m low => all m (Nat.le_succ_of_le low)
    have ih := low n (Nat.le_refl _)
    have less := bodies linked fd n low
    constructor
    case body =>
      intro ρ t r w h S slots L Γ i x known ready made s here
      have value : ∀ {e r w x}, say W.P n ρ e = some (r, w) → ended W S L Γ i e = some x →
          Tells M free x.ops s w (Left S.room slots [] [] Γ ρ s.stack s.depth x.ty) r ∨
          ∃ k, L.over = some k ∧ Jumps W.P M fd S.room slots s.depth n k x.ops s w r := by
        intro e r w x h made
        unfold ended at made
        split at made
        · exact .inl (ih.expr h known made s here)
        · rename_i k at'
          obtain ⟨found, none', front⟩ := ready (by rw [at']; simp)
          exact (finals none' n low h known found front made s here).imp_right fun h => ⟨k, at', h⟩
      -- The value of `e` is bound and the rest follows.
      have bound : ∀ {e rest r w x}, andThen (say W.P n ρ e) (fun v => sayBody W.P n (v :: ρ) rest)
          = some (r, w) → talk W S L Γ i (.bind e rest) = some x →
          Goes W.P M free fd S L slots Γ ρ s.stack s.depth x.ty (n + 1) x.ops s w r := by
        intro e rest r w x h made
        simp only [talk, Option.bind_eq_some_iff] at made
        obtain ⟨x, mx, y, my, made⟩ := made
        split at made
        case isFalse => contradiction
        rename_i side
        cases made
        replace h := parted h
        rcases h with ⟨c, l, rfl⟩ | ⟨v, u1, u2, l, h, rfl⟩
        · exact .inl ((ih.expr l known mx s here).halts _)
        refine (ih.expr l known mx s here).goes fun t1 l1 => ?_
        refine l1.goes known side fun u hu stack depth => ?_
        have := less.body h known ready my u hu
        rw [stack, depth] at this
        exact this.maps fun _ _ f => f.under
      have zero' : ∀ (t : State) {st d}, Here S.room slots [] [] Γ ρ t → t.stack = st →
          t.depth = d → Tells M free [.op (.c64 0)] t [] (Left S.room slots [] [] Γ ρ st d .int)
            (.ok (.i 0)) := by
        intro t st d here at' depth
        exact basic (ops := [.c64 0]) here at' depth (pushI bare { t with stack := st } 0 zero) rfl
      cases t with
      | turn => simp only [talk, reduceCtorEq] at made
      | done e =>
        simp only [sayBody] at h
        simp only [talk, Option.map_eq_some_iff] at made
        obtain ⟨x, mx, rfl⟩ := made
        replace h := parted h
        rcases h with ⟨c, l, rfl⟩ | ⟨v, u1, u2, l, h, rfl⟩
        · rcases value l mx with l | ⟨k, at', l⟩
          · have := l.halts (ok := Fits S L slots Γ ρ s.stack s.depth (some x.ty)) []
            rw [List.append_nil] at this
            exact .inl this
          · exact .inr ⟨k, _, at', rfl, l.grow⟩
        obtain ⟨rfl, rfl⟩ := toldAll h
        rcases value l mx with l | ⟨k, at', l⟩
        · have := l.leads (b := []) (v := []) (r := .ok (End.value v))
            (ok := Fits S L slots Γ ρ s.stack s.depth (some x.ty))
            fun t2 l2 => .done (still t2) ⟨_, ρ, rfl, l2.good, l2.top, .refl, l2.here, l2.depth⟩
              (.same rfl)
          rw [List.append_nil] at this
          exact .inl this
        · rw [List.append_nil]
          exact .inr ⟨k, _, at', rfl, l.grow⟩
      | close =>
        simp only [sayBody] at h
        simp only [talk, Option.some.injEq] at made
        subst made
        obtain ⟨rfl, rfl⟩ := toldAll h
        exact .inl <| (zero' s here rfl rfl).leads (b := []) (v := []) (r := .ok (End.past ρ))
          fun t2 l2 => .done (still t2) ⟨rfl, l2.top, [], ρ, rfl, .refl, l2.here, l2.depth⟩
            (.same rfl)
      | leave f =>
        simp only [sayBody] at h
        simp only [talk, Option.bind_eq_some_iff] at made
        obtain ⟨k, at', made⟩ := made
        split at made
        case isFalse => contradiction
        cases made
        obtain ⟨rfl, rfl⟩ := toldAll h
        exact .inl <| .done (g := .jump _ s) ⟨1, by rintro (_|n) h; · omega
                                                    · rfl⟩
          ⟨by rw [at']; rfl, [], ρ, rfl, .start here⟩ (.same rfl)
      | give e =>
        simp only [sayBody] at h
        simp only [talk, Option.bind_eq_some_iff] at made
        obtain ⟨x, mx, k, at', made⟩ := made
        split at made
        case isFalse => contradiction
        rename_i side
        cases made
        replace h := parted h
        rcases h with ⟨c, l, rfl⟩ | ⟨v, u1, u2, l, h, rfl⟩
        · exact (value l mx).imp (·.halts _) fun ⟨k, at', l⟩ => ⟨k, _, at', rfl, (l.away _).grow⟩
        obtain ⟨rfl, rfl⟩ := toldAll h
        rcases value l mx with l | ⟨k, at', l⟩
        case inr =>
          rw [List.append_nil]
          exact .inr ⟨k, _, at', rfl, (l.away _).grow⟩
        refine .inl (l.leads fun t1 l1 => ?_)
        refine l1.saves known side.2.2 fun u hu stack depth => ?_
        refine .done (g := .jump k u) ⟨1, by rintro (_|n) h; · omega
                                             · rfl⟩
          ⟨at', side.2.1 ▸ l1.good, ?_, ρ, .refl, hu.drop, depth⟩ (.same rfl)
        obtain ⟨_, live, _⟩ := hu.frame
        cases live with
        | cons head _ => exact head.2
      | set j e rest =>
        simp only [sayBody] at h
        simp only [talk, Option.bind_eq_some_iff] at made
        obtain ⟨x, mx, p, at', y, my, made⟩ := made
        split at made
        case isFalse => contradiction
        rename_i side
        cases made
        obtain ⟨_, same, holds, held, alone⟩ := side
        replace h := parted h
        rcases h with ⟨c, l, rfl⟩ | ⟨v, u1, u2, l, h, rfl⟩
        · exact .inl ((ih.expr l known mx s here).halts _)
        refine (ih.expr l known mx s here).goes fun t1 l1 => ?_
        split at h
        case isFalse => contradiction
        obtain ⟨u, run, silent, hu, stack, depth⟩ := replaces (M := M) (i := p.1) l1.here l1.good
          l1.top (by simpa [Site.holds, known] using holds) (at'.trans (by rw [← same]))
          (by simpa using alone)
        refine Walks.goes (a := [.op (.setLocal p.1)]) (w := []) run silent ?_
        exact (less.body h known ready my u hu).resumed
          ⟨.set at' (by simpa using held), hu, depth.trans l1.depth⟩ stack
      | loop c body rest =>
        have whole := made
        simp only [sayBody] at h
        simp only [talk, Option.bind_eq_some_iff] at made
        obtain ⟨g, mg, x, mx, y, my, made⟩ := made
        split at made
        case isFalse => contradiction
        rename_i side
        cases made
        have at0 := here.with []
        have inside := ready.deeper 2
        replace h := parted h
        rcases h with ⟨c, l, rfl⟩ | ⟨v, u1, u2, l, h, rfl⟩
        · exact .inl ((ih.expr l known mg _ at0).halts (ok := fun _ _ => True) _).breaks
        have test := ih.expr l known mg _ at0
        rw [side.2.1] at test
        have go : ∀ {e u u'}, Goes W.P M free fd S L.inside slots Γ ρ [] s.depth none (n + 1)
              (g.ops ++ ([.op (.simple 69), .jumpIf 1] ++ (x.ops ++ again x.ty)))
              { s with stack := [] } u (.ok e) →
            turned ρ.length (fun ρ => sayBody W.P n ρ (.loop c body rest))
              (fun ρ => sayBody W.P n ρ rest) e = some (r, u') →
            Goes W.P M free fd S L slots Γ ρ s.stack s.depth y.ty (n + 1)
              (.block [.loop (g.ops ++ ([.op (.simple 69), .jumpIf 1] ++
                (x.ops ++ again x.ty)))] :: y.ops) s (u ++ u') r := fun one said =>
          one.around here.long said
            (fun σ t s' at' h => (less.body h known ready whole t s'.here).resumed s' at')
            (fun σ t s' at' h => (less.body h known ready my t s'.here).resumed s' at')
        replace h := chose h
        rcases h with ⟨rfl, h⟩ | ⟨rfl, h⟩
        · replace h := parted h
          have enter : ∀ (t : State), Left S.room slots [] [] Γ ρ [] s.depth .bool (.b true) t →
              Walks M [.op (.simple 69), .jumpIf 1] t (.next { t with stack := [] }) :=
            fun t l => tested l.top
          have turn := fun (t : State) (h : Here S.room slots [] [] Γ ρ t) {r w}
              (l : sayBody W.P n ρ body = some (r, w)) =>
            (less.body l known (L := L.inside) inside mx _ (h.with [])).grow
          rcases h with ⟨c, l', rfl⟩ | ⟨e, u3, u4, l', h, rfl⟩
          · refine Goes.breaks (Γ := Γ) (ρ := ρ) (st := []) (ty₁ := x.ty) (test.goes fun t1 l1 => ?_)
            refine (enter t1 l1).goes (w := []) (.same rfl) ?_
            exact ((turn t1 l1.here l').at l1.depth).halts _
          · rw [← List.append_assoc u1]
            refine go (e := looped e) (u := u1 ++ u3) (u' := u4) (test.goes fun t1 l1 => ?_)
              ((looped_turned ..).trans h)
            refine (enter t1 l1).goes (w := []) (.same rfl) ?_
            exact ((turn t1 l1.here l').at l1.depth).turn (by rintro v rfl; contradiction)
        · have out := go (e := .leave false ρ) (u := u1) (u' := u2) ?_ ?_
          · exact out
          · rw [← List.append_nil u1]
            refine .inl (test.leads fun t1 l1 => ?_)
            exact .done ((tested l1.top).away _)
              ⟨rfl, [], ρ, rfl, .refl, l1.here.with [], l1.depth⟩ (.same rfl)
          · have := same_outer [] ρ
            rw [List.nil_append] at this
            simp only [turned, this]
            exact h
      | count low high body rest =>
        simp only [sayBody] at h
        simp only [talk, Option.bind_eq_some_iff] at made
        obtain ⟨x, mx, y, my, z, mz, u, mu, made⟩ := made
        split at made
        case isFalse => contradiction
        rename_i side
        cases made
        obtain ⟨_, one, two, freeC, freeE, freeI, scratch, held, _⟩ := side
        replace h := parted h
        rcases h with ⟨c, l, rfl⟩ | ⟨p, u1, u2, l, h, rfl⟩
        · exact .inl ((ih.expr l known mx s here).halts _)
        refine (ih.expr l known mx s here).goes fun t1 l1 => ?_
        rw [one] at l1
        refine l1.goes known freeC fun t2 h2 stack2 depth2 => ?_
        replace h := parted h
        rcases h with ⟨c, l, rfl⟩ | ⟨q, u3, u4, l, h, rfl⟩
        · exact .inl ((ih.expr l known my t2 h2).halts _)
        refine (ih.expr l known my t2 h2).goes fun t3 l3 => ?_
        rw [two] at l3
        refine l3.goes known freeE fun t4 h4 stack4 depth4 => ?_
        have ⟨slot, fresh⟩ := Site.free_iff known freeC
        have ⟨_, apart⟩ := Site.free_iff known freeE
        have := less.turn h known ready mz mu freeI scratch slot (by
          simp only [List.map_cons, List.mem_cons, not_or, List.append_nil] at fresh apart ⊢
          exact ⟨fun eq => apart.1 eq.symm, fresh⟩) (by simpa using held) t4 h4
        rw [stack4, depth4, stack2, depth2] at this
        exact this.maps fun _ _ f => f.under.under
      | bind e rest => simp only [sayBody] at h; exact bound h made
      | act e rest => simp only [sayBody] at h; exact bound h made
      | fork c a b =>
        simp only [sayBody] at h
        simp only [talk, Option.bind_eq_some_iff] at made
        obtain ⟨g, mg, x, mx, y, my, ty, joint, made⟩ := made
        split at made
        case isFalse => contradiction
        rename_i side
        cases made
        have inside := ready.deeper 1
        replace h := parted h
        rcases h with ⟨c, l, rfl⟩ | ⟨v, u1, u2, l, h, rfl⟩
        · exact .inl ((ih.expr l known mg s here).halts _)
        refine (ih.expr l known mg s here).goes fun t1 l1 => ?_
        rw [side] at l1
        replace h := chose h
        rcases h with ⟨rfl, h⟩ | ⟨rfl, h⟩
        · exact .arms l1.top (fun _ => (meets joint).1) ((less.body h known inside mx
            { t1 with stack := [] } (l1.here.with [])).grow.at l1.depth)
        · exact .arms l1.top (fun _ => (meets joint).2) ((less.body h known inside my
            { t1 with stack := [] } (l1.here.with [])).grow.at l1.depth)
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
        · exact .inl ((ih.parts l known mx s here).halts _)
        refine (ih.parts l known mx s here).goes fun t1 ⟨sp, st1, d1, h1⟩ => ?_
        replace h := parted h
        rcases h with ⟨c, l', rfl⟩ | ⟨_, u3, u4, l', h, rfl⟩
        · cases l'
        obtain ⟨_, rfl⟩ := toldAll l'
        have whole : spoken t1.locals (glue (x.ty ++ ending line)) =
            some (bytes ++ if line = true then [10] else []) := by
          rw [spokenGlue, spokenAppend, sp]
          cases line <;> simp [ending, spoken]
        obtain ⟨t2, run, wrote, q⟩ := writeRun (linked.base.trans side.1) err _ _ t1 side.2.1 whole
        refine Walks.goes run wrote ?_
        refine (zero' t2 (h1.moved q) (q.1.trans st1) (q.2.2.trans d1)).goes (w := [])
          fun t3 l3 => ?_
        refine l3.goes known side.2.2 fun u hu stack depth => ?_
        have := less.body h known ready my u hu
        rw [stack, depth] at this
        exact this.maps fun _ _ f => f.under
      | «when» c a b rest =>
        simp only [sayBody] at h
        simp only [talk, Option.bind_eq_some_iff] at made
        obtain ⟨g, mg, x, mx, y, my, z, mz, made⟩ := made
        split at made
        case isFalse => contradiction
        rename_i side
        cases made
        obtain ⟨bool, joint, free', _, _⟩ := side
        have inside := ready.deeper 1
        have arms' : ∀ {r w}, andThen (say W.P n ρ c)
            (onBool (sayBody W.P n ρ a) (sayBody W.P n ρ b)) = some (r, w) →
            Goes W.P M free fd S L slots Γ ρ s.stack s.depth (some .int) (n + 1)
              (g.ops ++ [.arms (some 126) x.ops y.ops]) s w r := by
          intro r w h
          replace h := parted h
          rcases h with ⟨c, l, rfl⟩ | ⟨v, u1, u2, l, h, rfl⟩
          · exact .inl ((ih.expr l known mg s here).halts _)
          refine (ih.expr l known mg s here).goes fun t1 l1 => ?_
          rw [bool] at l1
          replace h := chose h
          rcases h with ⟨rfl, h⟩ | ⟨rfl, h⟩
          · exact .arms (res := some .int) l1.top (fun _ => (meets joint).1) ((less.body h known
              inside mx { t1 with stack := [] } (l1.here.with [])).grow.at l1.depth)
          · exact .arms (res := some .int) l1.top (fun _ => (meets joint).2) ((less.body h known
              inside my { t1 with stack := [] } (l1.here.with [])).grow.at l1.depth)
        replace h := parted h
        rcases h with ⟨c, l, rfl⟩ | ⟨last, u1, u2, l, h, rfl⟩
        · exact (arms' l).halts _
        rcases arms' l with l | ⟨k, r', at', same, jump⟩
        case inr =>
          match last, same with
          | .value _, _ => contradiction
          | .give v, same =>
            obtain ⟨rfl, rfl⟩ := toldAll h
            rw [List.append_nil]
            exact .inr ⟨k, r', at', same, jump.away _⟩
        cases l with
        | limit may run hit => exact .inl (.limit may (run.sticky _) hit)
        | @done _ go run fine wrote =>
          match last, go, fine with
          | .value _, _, _ => contradiction
          | .leave f ρ', .jump j t, fine =>
            obtain ⟨rfl, rfl⟩ := toldAll h
            rw [List.append_nil]
            exact .inl (.done (run.away _) fine wrote)
          | .give v, .jump j t, fine =>
            obtain ⟨rfl, rfl⟩ := toldAll h
            rw [List.append_nil]
            exact .inl (.done (run.away _) fine wrote)
          | .past ρ', .next t, ⟨_, top, more, σ, eq, s'⟩ =>
            subst eq
            have long := here.long.symm.trans s'.here.long
            simp only [KernelStack.resume, long, same_outer] at h
            refine run.goes wrote ?_
            have l1 : Left S.room slots [] [] Γ σ s.stack s.depth .int (.i 0) t :=
              ⟨KernelStack.zero, top, s'.depth, s'.here⟩
            refine l1.goes known free' fun u hu stack depth => ?_
            have := less.body h known ready mz u hu
            rw [stack, depth] at this
            exact this.maps fun _ _ f => f.under.from s'.kept
    case turn =>
      intro ρ body rest r w h S slots L Γ c e j z u known ready Γ' mz mu freeI scratch slot alone held
        s here
      have again' := h
      simp only [sayBody] at h
      split at h
      case h_2 => contradiction
      rename_i q p tail
      have ⟨slotI, freshI⟩ := Site.free_iff known freeI
      have start := spins (M := M) (free := free) (way := S.way)
        (e := .leave false (.i q :: .i p :: tail))
        (ok := Fits S L.inside slots Γ' (.i q :: .i p :: tail) [] s.depth none)
        (here.with []) rfl slotI slot freshI alone (Site.scratch_iff known scratch)
      have go : ∀ {e' u1 u2}, Goes W.P M free fd S L.inside slots Γ' (.i q :: .i p :: tail) []
            s.depth none (n + 1) (spin S.way c e (e + 1) ++ (z.ops ++ again z.ty))
            { s with stack := [] } u1 (.ok e') →
          turned (List.length (.i q :: .i p :: tail : Env)) (fun ρ => sayBody W.P n ρ (.turn body rest))
            (fun ρ => sayBody W.P n ρ rest) e' = some (r, u2) →
          Goes W.P M free fd S L slots Γ' (.i q :: .i p :: tail) s.stack s.depth u.ty (n + 1)
            (.block [.loop (spin S.way c e (e + 1) ++ (z.ops ++ again z.ty))] :: u.ops)
            s (u1 ++ u2) r :=
        fun one said => one.around here.long said
          (fun σ t s' at' h => (less.turn h known ready mz mu freeI scratch slot alone held t
            s'.here).resumed s' at')
          (fun σ t s' at' h => (less.body h known ready mu t s'.here).resumed s' at')
      split at h
      · rename_i lt
        rw [ite_eq_left lt] at start
        have kept : Kept S.held Γ' (.i q :: .i p :: tail) (.i q :: .i (p + 1) :: tail) :=
          .set (ρ := .i q :: .i p :: tail) (j := 1) (p := (c, .int)) rfl held
        have turn := fun (t : State) {ρ} h {r w} (l : sayBody W.P n ρ body = some (r, w)) =>
          less.body l known (L := L.inside) (ready.deeper 2) mz t h
        replace h := parted h
        rcases h with ⟨c, l, rfl⟩ | ⟨last, u1, u2, l, h, rfl⟩
        · refine Goes.breaks (Γ := Γ') (ρ := .i q :: .i p :: tail) (st := []) (ty₁ := z.ty)
            (start.goes (w := []) fun t1 ⟨h1, stack, depth⟩ => ?_)
          have := (turn t1 h1 l).grow
          rw [stack, depth] at this
          exact this.halts _
        refine go (e' := looped last) (start.goes (w := []) fun t1 ⟨h1, stack, depth⟩ => ?_)
          ((looped_turned ..).trans h)
        have := turn t1 h1 l
        rw [stack, depth] at this
        exact (this.turn (by rintro v rfl; contradiction)).maps fun _ _ f => f.under.from kept
      · rename_i ge
        rw [ite_eq_right ge] at start
        refine go (e' := .leave false (.i q :: .i p :: tail)) (u1 := []) ?_ ?_
        · exact .inl ((start fun u depth hu => ⟨rfl, [], _, rfl, .refl, hu, depth⟩).departs _)
        · have := same_outer [] (.i q :: .i p :: tail)
          rw [List.nil_append] at this
          simp only [turned, this]
          exact h

/-- A loop whose body goes to its start goes on as if it started there. -/
private theorem Walks.over {g : Go} (run : Walks M a { s with stack := [] } (.jump 0 t))
    (rest : Walks M [.loop a] { t with stack := s.stack } g) : Walks M [.loop a] s g := by
  obtain ⟨i, hi⟩ := run
  obtain ⟨j, hj⟩ := rest
  refine ⟨max i j + 1, ?_⟩
  rintro (_|n) h
  · omega
  simp only [perform, List.foldl_cons, List.foldl_nil, onward, act, hi n (by omega),
    Option.bind_eq_bind, Option.bind_some, rejoined, nowWords_eq, nowNat_eq,
    BitVec.ofNat_toNat, BitVec.setWidth_eq]
  exact hj n (by omega)

/-- The loop of a function that starts again gives what its calls of itself give. -/
private theorem runs {W : World} (linked : Linked W M free) {N : Nat} (all : ∀ m ≤ N, Follows W M free m) {f : Nat}
    {fd : TalkFun} (found : W.P[f]? = some fd) {S : Site} {extra : List Ty} {code : Piece Unit}
    (made : round W { S with slots := some ((fd.params ++ fd.ret :: extra).map tag) } f fd =
      some code) : ∀ n ≤ N, ∀ {vs r w}, whole W.P n fd vs = some (r, w) →
    ∀ t, Here S.room ((fd.params ++ fd.ret :: extra).map tag) [] [] (paramCtx fd.params) vs t →
      Tells M free code.ops t w (fun v u => Good fd.ret v ∧ u.stack = t.stack ∧ u.depth = t.depth ∧
        u.locals[fd.params.length]? = some (word v)) r := by
  intro n
  induction n using Nat.strongRecOn with
  | ind n ih =>
  intro low vs r w h t here
  have made' := made
  simp only [round, Option.bind_eq_some_iff] at made'
  obtain ⟨pre, mpre, x, mx, made'⟩ := made'
  split at made'
  case isFalse => contradiction
  rename_i side
  obtain ⟨fits, room, none'⟩ := side
  cases made'
  have low' : ∀ m ≤ n, Follows W M free m := fun m le => all m (Nat.le_trans le low)
  have now := low' n (Nat.le_refl _)
  have front : ∀ (j : Nat) (ty : Ty), fd.params[j]? = some ty →
      ((fd.params ++ fd.ret :: extra).map tag)[j]? = some (tag ty) := by
    intro j ty at'
    rw [List.getElem?_map, List.getElem?_append_left (List.getElem?_eq_some_iff.mp at').1, at']
    rfl
  -- One round that does not go to the start.
  have once : ∀ {a : List Ins} {r w}, Tells M free a { t with stack := [] } w (fun v u =>
      Good fd.ret v ∧ u.stack = [] ∧ u.depth = t.depth ∧
        u.locals[fd.params.length]? = some (word v)) r →
      Tells M free [.loop a] t w (fun v u => Good fd.ret v ∧ u.stack = t.stack ∧
        u.depth = t.depth ∧ u.locals[fd.params.length]? = some (word v)) r := by
    intro a r w h
    cases h with
    | fail run status wrote => exact .fail (.turn run (by simp) rfl) status wrote
    | limit may run hit => exact .limit may (.turn run (by simp) rfl) hit
    | @done v u run post wrote =>
      obtain ⟨good, stack, depth, read⟩ := post
      exact .done (t := { u with stack := t.stack }) (.turn run (by simp) (by
        simp [joined, stack, guard])) ⟨good, rfl, depth, read⟩ wrote
  have start := here.with []
  have slotsKnown : ({ S with slots := some ((fd.params ++ fd.ret :: extra).map tag) } :
    Site).slots = some ((fd.params ++ fd.ret :: extra).map tag) := rfl
  unfold whole at h
  replace h := parted h
  rcases h with ⟨c, a1, rfl⟩ | ⟨_, v1, v2, a1, h, rfl⟩
  · exact once ((now.all a1 (.inl rfl) slotsKnown mpre _ start).ends _)
  let S' : Site := { S with
    slots := some ((fd.params ++ fd.ret :: extra).map tag)
    home := (fd.params.length, fd.ret)
    held := (paramCtx fd.params).map Prod.fst
    self := f }
  let L : Labels := { out := if leaves fd.body then some 0 else none,
                      over := some (if leaves fd.body then 1 else 0) }
  have ⟨slot, fresh⟩ := Site.free_iff slotsKnown room
  -- The body, for the end of `whole`.
  have body : ∀ t2, t2.stack = [] ∧ t2.depth = t.depth ∧
      Here S.room ((fd.params ++ fd.ret :: extra).map tag) [] [] (paramCtx fd.params) vs t2 →
      Tells M free (homed (leaves fd.body) fd.params.length x) t2 v2 (fun v u =>
        Good fd.ret v ∧ u.stack = [] ∧ u.depth = t.depth ∧
        u.locals[fd.params.length]? = some (word v)) r ∨
      Jumps W.P M fd S.room ((fd.params ++ fd.ret :: extra).map tag) t.depth n 0
        (homed (leaves fd.body) fd.params.length x) t2 v2 r := by
    intro t2 ⟨st2, d2, h2⟩
    obtain ⟨e, said, ends⟩ : ∃ e, sayBody W.P n vs fd.body = some (e, v2) ∧
        ((∃ c, e = .error c ∧ r = .error c) ∨
          ∃ z last, e = .ok last ∧ (last = .value z ∨ last = .give z) ∧ r = .ok z) := by
      replace h := parted h
      rcases h with ⟨c, a2, rfl⟩ | ⟨last, v5, v6, a2, eq, rfl⟩
      · exact ⟨_, a2, .inl ⟨c, rfl, rfl⟩⟩
      · cases last <;> simp only [result] at eq <;> first | contradiction | skip
        · obtain ⟨rfl, rfl⟩ := toldAll eq
          rw [List.append_nil]
          exact ⟨_, a2, .inr ⟨_, _, rfl, .inl rfl, rfl⟩⟩
        · obtain ⟨rfl, rfl⟩ := toldAll eq
          rw [List.append_nil]
          exact ⟨_, a2, .inr ⟨_, _, rfl, .inr rfl, rfl⟩⟩
    have go := fun s' (hs : Here S.room ((fd.params ++ fd.ret :: extra).map tag) [] []
        (paramCtx fd.params) vs s') =>
      (bodies linked fd n low').body (S := S') (L := L) said rfl
        (fun _ => ⟨found, none', front⟩) mx s' hs
    -- Where the body runs.
    let s2 : State := { t2 with stack := [] }
    have same2 : s2 = t2 := by
      obtain ⟨_, _, _, _⟩ := t2
      cases st2
      rfl
    rcases go s2 (h2.with []) with fine | ⟨k, r', at', same, jump⟩
    case' inr => cases at'
    case inr =>
      have same' : r' = r := by
        rcases ends with ⟨c, rfl, rfl⟩ | ⟨z, last, rfl, rfl | rfl, rfl⟩ <;> exact same
      subst same'
      refine .inr ?_
      rw [show s2.depth = t.depth from d2] at jump
      revert jump
      simp only [homed]
      cases leaves fd.body with
      | false =>
        intro jump
        rw [same2] at jump
        exact Jumps.away (lab := 0) jump _
      | true =>
        intro jump
        exact .block (Jumps.away (lab := 1) jump _)
    refine .inl ?_
    have inside : ∀ s', (s' = t2 ∨ s' = { t2 with stack := [] }) → Comes M free x.ops s' v2
        (Fits S' L
          ((fd.params ++ fd.ret :: extra).map tag) (paramCtx fd.params) vs s'.stack s'.depth x.ty) e := by
      rintro s' (rfl | rfl)
      · exact same2 ▸ fine
      · exact fine
    rcases ends with ⟨c, rfl, rfl⟩ | ⟨z, last, rfl, which, rfl⟩
    · exact Comes.homeless (S := S') h2 fun s' _ eq => inside s' eq
    · refine (Comes.homed (S := S') (L := L) rfl (fun p at' => List.mem_map_of_mem at') which fits slot
        fresh h2 rfl
        fun s' _ eq => inside s' eq).maps fun v u ⟨eq, good, hu, stack, down⟩ => ?_
      subst eq
      refine ⟨good, stack.trans st2, down.trans d2, ?_⟩
      obtain ⟨_, live, _⟩ := hu.frame
      cases live with
      | cons head _ => exact head.2
  have run := (now.all a1 (.inl rfl) slotsKnown mpre _ start).over
    (r' := r) (r := r) (ok := fun v u => Good fd.ret v ∧ u.stack = [] ∧ u.depth = t.depth ∧
      u.locals[fd.params.length]? = some (word v)) (fun t2 post => body t2 post)
  rcases run with run | ⟨u, ws, w1, w2, m, run, wrote, eq, less, rest, here', depth⟩
  · exact once run
  rw [eq]
  have := ih m less (Nat.le_trans (Nat.le_of_lt less) low) rest { u with stack := t.stack }
    (here'.with _)
  cases this with
  | done run' post wrote' =>
    obtain ⟨good, stack, down, read⟩ := post
    exact .done (run.over run') ⟨good, stack, down.trans depth, read⟩ (wrote.trans wrote')
  | fail run' status wrote' => exact .fail (run.over run') status (wrote.trans wrote')
  | limit may run' hit => exact .limit may (run.over run') hit

private theorem step {W : World} (linked : Linked W M free) {n : Nat}
    (all : ∀ m ≤ n, Follows W M free m) : Follows W M free (n + 1) := by
    have ih := all n (Nat.le_refl _)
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
              (arithmeticRun op good.1 good.2 m (l2.here.with s.stack).frame
                (Site.scratch_iff known side.2.2)) (calmArith _ _ _)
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
        unfold core at compiled
        split at compiled
        · obtain ⟨u, v, whole, eq, rfl⟩ := wholly h (by
            simp only [round, Option.bind_eq_some_iff] at compiled
            obtain ⟨_, _, _, _, compiled⟩ := compiled
            split at compiled
            case isFalse => contradiction
            rename_i side
            exact side.2.2)
          subst eq
          exact runs linked all found compiled n (Nat.le_refl _) whole t ht
        simp only [inner, Option.bind_eq_some_iff] at compiled
        obtain ⟨pre, mpre, x, mx, post, mpost, compiled⟩ := compiled
        split at compiled
        case isFalse => contradiction
        rename_i fits
        cases compiled
        have block := fun s' {r w} (h : sayBody W.P n vs fd.body = some (r, w)) =>
          ((bodies linked fd n all).body h (S := { S' with
            slots := some ((fd.params ++ fd.ret :: extra).map tag)
            home := (fd.params.length, fd.ret)
            held := (paramCtx fd.params).map Prod.fst }) rfl (fun no => absurd rfl no) mx s' ·
              |>.resolve_right fun ⟨_, _, no, _⟩ => by cases no)
        have slotsKnown : ({ S' with slots := some ((fd.params ++ fd.ret :: extra).map tag) } :
          Site).slots = some ((fd.params ++ fd.ret :: extra).map tag) := rfl
        replace h := parted h
        rcases h with ⟨c, a1, rfl⟩ | ⟨_, v1, v2, a1, h, rfl⟩
        · exact (ih.all a1 (.inl rfl) slotsKnown mpre t ht).ends _
        refine (ih.all a1 (.inl rfl) slotsKnown mpre t ht).then fun t2 ⟨st2, d2, h2⟩ => ?_
        replace h := parted h
        rcases h with ⟨c, a2, rfl⟩ | ⟨v, v3, v4, a2, h, rfl⟩
        · replace a2 := parted a2
          rcases a2 with ⟨c', a2, eq⟩ | ⟨last, v5, v6, a2, eq, rfl⟩
          · cases eq
            exact (Comes.homeless (fine := fun (_ : Val) _ => True) h2
              fun s' hs _ => block s' a2 hs).ends _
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
        have ⟨slot, fresh⟩ := Site.free_iff slotsKnown fits.2.1
        refine (Comes.homed (S := { S' with
            slots := some ((fd.params ++ fd.ret :: extra).map tag)
            home := (fd.params.length, fd.ret)
            held := (paramCtx fd.params).map Prod.fst }) rfl (fun p at' => List.mem_map_of_mem at') ended fits.1 slot fresh h2
          rfl fun s' hs _ => block s' a2 hs).then
          fun u ⟨_, good, hu, stack, down⟩ => ?_
        replace h := parted h
        rcases h with ⟨c, a3, rfl⟩ | ⟨_, v7, v8, a3, h, rfl⟩
        · have := (ih.all a3 (.inr rfl) slotsKnown mpost u hu).ends
            (ok' := fun v u => Good fd.ret v ∧ u.stack = t.stack ∧ u.depth = t.depth ∧
              u.locals[fd.params.length]? = some (word v)) []
          rwa [List.append_nil] at this
        obtain ⟨rfl, rfl⟩ := toldAll h
        rw [List.append_nil]
        have := ih.all a3 (.inr rfl) slotsKnown mpost u hu
        have := this.then (b := []) (v := []) (r := .ok v)
          (ok' := fun v u => Good fd.ret v ∧ u.stack = t.stack ∧ u.depth = t.depth ∧
            u.locals[fd.params.length]? = some (word v)) fun t4 ⟨st4, d4, h4⟩ =>
          .done (still t4) ⟨good, by rw [st4, stack, st2], by rw [d4, down, d2], by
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

private theorem follow {W : World} (linked : Linked W M free) (n : Nat) : Follows W M free n := by
  suffices all : ∀ n, ∀ m ≤ n, Follows W M free m from all n n (Nat.le_refl _)
  intro n
  induction n with
  | zero =>
    intro m low
    cases Nat.le_zero.mp low
    constructor <;> intros <;> contradiction
  | succ n ih =>
    intro m low
    rcases Nat.lt_or_eq_of_le low with lt | rfl
    · exact ih m (Nat.le_of_lt_succ lt)
    · exact step linked ih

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

private theorem world_P (P : List TalkFun) (ranked wide : Bool) (tails : List Nat) : (world P ranked wide tails).P = P := by
  cases ranked <;> rfl

private theorem world_low (P : List TalkFun) (ranked wide : Bool) (tails : List Nat) : 7 ≤ (world P ranked wide tails).base := by
  have : ∀ b : Bool, 7 ≤ (if b then 9 else 7) := by decide
  cases ranked <;> exact this _

private theorem world_loose (P : List TalkFun) (ranked wide : Bool) (tails : List Nat)
    (h : (world P ranked wide tails).ranks = none) : ranked = false := by
  cases ranked
  · rfl
  · cases h

private theorem image_parts {P main inline ranked m wide tails} (h : image P main inline ranked wide tails = some m) :
    ∃ fd fs, P[main]? = some fd ∧ functions (world P ranked wide tails) inline 0 P = some fs ∧
      fd.params = [] ∧ fd.ret = .int ∧ (world P ranked wide tails).rank main < 256 ∧
      m = ⟨(world P ranked wide tails).base, fs ++ [⟨[], 126, [], [.op (.c32 0), .op .globalSet,
        .op (.call ((world P ranked wide tails).base + main))]⟩]⟩ := by
  simp only [image, Option.bind_eq_some_iff] at h
  obtain ⟨fd, found, fs, made, h⟩ := h
  split at h
  · rename_i side
    cases h
    exact ⟨fd, fs, found, made, side.1, side.2.1, side.2.2, rfl⟩
  · contradiction

theorem image_linked {P main inline ranked m wide tails} (h : image P main inline ranked wide tails = some m) :
    Linked (world P ranked wide tails) m (ranked = false) := by
  obtain ⟨_, fs, _, made, _, _, _, rfl⟩ := image_parts h
  refine ⟨rfl, world_low P ranked wide tails, world_loose P ranked wide tails, fun f fd found => ?_⟩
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
theorem image_says {P main inline ranked m n r w wide tails} (built : image P main inline ranked wide tails = some m)
    (said : say P n [] (.call main []) = some (r, w)) :
    ∃ o, presses m o ∧
      ((answer r = some o.status ∧ ∀ e, stream e (heard o.events) = stream e w) ∨
        (ranked = false ∧ Limit o)) := by
  have linked := image_linked built
  obtain ⟨fd, fs, found, _, params, ret, rank, shape⟩ := image_parts built
  let W := world P ranked wide tails
  have made : expr W { slots := some [], way := none, room := 256 } [] [] 0 (.call main []) =
      some ⟨fd.ret, [], [.op (.call (W.base + main))]⟩ := by
    simp only [expr, args, Option.bind_some, show W.P[main]? = some fd from
      (world_P P ranked wide tails).symm ▸ found, params, rank, W, or_true, and_self, ↓reduceIte,
      List.nil_append]
  have told := (follow linked n).expr (W := W) (show say W.P n [] (.call main []) = _ from
    (world_P P ranked wide tails).symm ▸ said) rfl made ⟨[], [], 0, []⟩ ⟨⟨rfl, .nil, by decide⟩, rfl, by decide⟩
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
