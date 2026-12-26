/- Append after Follow. A program with an image comes to an end, so the source and
   the module agree without a run of either. `every_program` is the result for the
   subset without assignments, loops and early exits: its premise is one computation
   about the file, `isImage`. With them a program need not come to an end, and
   `every_ending` says what holds if it does. -/
namespace Bridge.Speak
open Kernel0 KernelStack CoreBytes

/-- With enough fuel there is a result, and its value has the property. -/
private def Settles (x : Nat → Said α) (T : α → Prop) : Prop :=
  ∃ r w, (∀ v, r = .ok v → T v) ∧ ∃ k, ∀ n ≥ k, x n = some (r, w)

private theorem Settles.now {T : α → Prop} {r : Except Fault α} {w}
    (h : ∀ v, r = .ok v → T v) : Settles (fun _ => tell r w) T :=
  ⟨r, w, h, 0, fun _ _ => rfl⟩

private theorem Settles.value {T : α → Prop} {v : α} {w} (h : T v) :
    Settles (fun _ => tell (.ok v) w) T := .now fun _ eq => by cases eq; exact h

private theorem Settles.later {x : Nat → Said α} {T} (h : Settles (fun n => x (n + 1)) T) :
    Settles x T := by
  obtain ⟨r, w, good, k, run⟩ := h
  refine ⟨r, w, good, k + 1, ?_⟩
  rintro (_|n) h
  · omega
  · exact run n (by omega)

private theorem Settles.next {x : Nat → Said α} {f : Nat → α → Said β} {T : α → Prop} {U}
    (h : Settles x T) (rest : ∀ v, T v → Settles (fun n => f n v) U) :
    Settles (fun n => andThen (x n) (f n)) U := by
  obtain ⟨r, w, good, k, run⟩ := h
  cases r with
  | error c =>
    exact ⟨.error c, w, by simp, k, fun n h => by simp only [run n h, andThen]⟩
  | ok v =>
    obtain ⟨r', w', good', k', run'⟩ := rest v (good v rfl)
    refine ⟨r', w ++ w', good', max k k', fun n h => ?_⟩
    simp only [run n (by omega), andThen, run' n (by omega), Option.map_some]

private theorem Settles.test {a b : Nat → Said α} {T v} (bool : Good .bool v)
    (yes : Settles a T) (no : Settles b T) : Settles (fun n => onBool (a n) (b n) v) T := by
  cases v with
  | i _ => contradiction
  | b v => cases v <;> assumption

/-- The values have the types of the bindings. -/
private abbrev Typed (Γ : Context) (ρ : Env) : Prop :=
  Aligned (fun (p : Nat × Ty) v => Good p.2 v) Γ ρ

private theorem Typed.at {Γ ρ} (h : Typed Γ ρ) : ∀ {j : Nat} {p}, Γ[j]? = some p →
    ∃ v, ρ[j]? = some v ∧ Good p.2 v := by
  induction h with
  | nil => simp
  | cons one _ ih =>
    intro j p found
    cases j with
    | zero => cases found; exact ⟨_, rfl, one⟩
    | succ j => exact ih found

/-- What remains of a call when the arguments are known. -/
private def answers (P : List TalkFun) (fd : TalkFun) (vs : Env) (n : Nat) : Said Val :=
  andThen (sayAll P n 1 vs fd.requires) fun _ =>
  andThen (andThen (sayBody P n vs fd.body) KernelStack.result) fun v =>
  andThen (sayAll P n 2 (v :: vs) fd.ensures) fun _ => tell (.ok v)

private def Below (W : World) (room : Nat) : Prop :=
  ∀ f fd vs, W.P[f]? = some fd → W.rank f < room → Aligned Good fd.params vs →
    Settles (answers W.P fd vs) (Good fd.ret)

private theorem goodArith {op : ArithOp} {x y : Int} (hx : fits x) (hy : fits y) :
    ∀ v, arith op x y = .ok v → Good .int v := by
  intro v eq
  unfold arith at eq
  cases h : CheckedArith.binary op x y with
  | error c => rw [h] at eq; cases eq
  | ok n => rw [h] at eq; cases eq; exact CheckedArith.binary_range op x y hx hy h

private theorem goodNegate {x : Int} (hx : fits x) :
    ∀ v, negate x = .ok v → Good .int v := by
  intro v eq
  unfold negate at eq
  cases h : CheckedArith.unary x with
  | error c => rw [h] at eq; cases eq
  | ok n => rw [h] at eq; cases eq; exact CheckedArith.unary_range x hx h

private theorem asInt {v} (h : Good .int v) : ∃ n, v = .i n ∧ fits n := by
  cases v with
  | i n => exact ⟨n, rfl, h⟩
  | b _ => contradiction

private theorem lengths {R : α → β → Prop} {as bs} (h : Aligned R as bs) :
    as.length = bs.length := by
  induction h with
  | nil => rfl
  | cons _ _ ih => simp [ih]

mutual
private theorem exprSettles {W : World} {S : Site} (ranked : W.ranks ≠ none)
    (below : Below W S.room) {Δ : Context} : ∀ (e : Expr) {Γ ρ i x},
    expr W S Δ Γ i e = some x → Typed Γ ρ → Settles (fun n => say W.P n ρ e) (Good x.ty)
  | .intLit m, Γ, ρ, i, x, made, typed => by
    refine .later ?_
    simp only [say]
    simp only [expr, fitting, decide_eq_true_eq] at made
    split at made
    · rename_i fine
      cases made
      rw [ite_eq_left (show fits m from fine)]
      exact .value fine
    · contradiction
  | .boolLit b, Γ, ρ, i, x, made, typed => by
    refine .later ?_
    simp only [say]
    simp only [expr, Option.some.injEq] at made
    subst made
    exact .value trivial
  | .var j, Γ, ρ, i, x, made, typed => by
    refine .later ?_
    simp only [say]
    simp only [expr, Option.map_eq_some_iff] at made
    obtain ⟨p, found, rfl⟩ := made
    obtain ⟨v, read, good⟩ := typed.at found
    simp only [read]
    exact .value good
  | .arith op a b, Γ, ρ, i, x, made, typed => by
    refine .later ?_
    simp only [say]
    simp only [expr, Option.bind_eq_some_iff] at made
    obtain ⟨x, mx, y, my, made⟩ := made
    split at made
    case isFalse => contradiction
    rename_i side
    cases made
    refine .next (exprSettles ranked below a mx typed) fun v good => ?_
    refine .next (exprSettles ranked below b my typed) fun v' good' => ?_
    rw [side.1] at good
    rw [side.2.1] at good'
    obtain ⟨m, rfl, hm⟩ := asInt good
    obtain ⟨m', rfl, hm'⟩ := asInt good'
    simp only [sayArith]
    rw [ite_eq_left ⟨hm, hm'⟩]
    exact .now (goodArith hm hm')
  | .cmp op a b, Γ, ρ, i, x, made, typed => by
    refine .later ?_
    simp only [say]
    simp only [expr, Option.bind_eq_some_iff] at made
    obtain ⟨x, mx, y, my, made⟩ := made
    split at made
    case isFalse => contradiction
    rename_i side
    cases made
    refine .next (exprSettles ranked below a mx typed) fun v good => ?_
    refine .next (exprSettles ranked below b my typed) fun v' good' => ?_
    rw [← side.1] at good'
    cases eq : x.ty <;> rw [eq] at good good' <;> cases v <;> cases v' <;>
      first | contradiction | skip
    · exact .value trivial
    · have known : op = .eq ∨ op = .ne := by simpa [eq] using side.2
      simp only [sayCmp]
      rw [ite_eq_left known]
      exact .value trivial
  | .neg a, Γ, ρ, i, x, made, typed => by
    refine .later ?_
    simp only [say]
    simp only [expr, Option.bind_eq_some_iff] at made
    obtain ⟨x, mx, made⟩ := made
    split at made
    case isFalse => contradiction
    rename_i side
    cases made
    refine .next (exprSettles ranked below a mx typed) fun v good => ?_
    rw [side.1] at good
    obtain ⟨m, rfl, hm⟩ := asInt good
    simp only [sayNeg]
    rw [ite_eq_left hm]
    exact .now (goodNegate hm)
  | .not a, Γ, ρ, i, x, made, typed => by
    refine .later ?_
    simp only [say]
    simp only [expr, Option.bind_eq_some_iff] at made
    obtain ⟨x, mx, made⟩ := made
    split at made
    case isFalse => contradiction
    rename_i side
    cases made
    refine .next (exprSettles ranked below a mx typed) fun v good => ?_
    exact .test (side ▸ good) (.value trivial) (.value trivial)
  | .and a b, Γ, ρ, i, x, made, typed => by
    refine .later ?_
    simp only [say]
    simp only [expr, Option.bind_eq_some_iff] at made
    obtain ⟨x, mx, y, my, made⟩ := made
    split at made
    case isFalse => contradiction
    rename_i side
    cases made
    refine .next (exprSettles ranked below a mx typed) fun v good => ?_
    have right := exprSettles ranked below b my typed
    rw [side.2] at right
    exact .test (side.1 ▸ good) right (.value trivial)
  | .or a b, Γ, ρ, i, x, made, typed => by
    refine .later ?_
    simp only [say]
    simp only [expr, Option.bind_eq_some_iff] at made
    obtain ⟨x, mx, y, my, made⟩ := made
    split at made
    case isFalse => contradiction
    rename_i side
    cases made
    refine .next (exprSettles ranked below a mx typed) fun v good => ?_
    have right := exprSettles ranked below b my typed
    rw [side.2] at right
    exact .test (side.1 ▸ good) (.value trivial) right
  | .ite c a b, Γ, ρ, i, x, made, typed => by
    refine .later ?_
    simp only [say]
    simp only [expr, Option.bind_eq_some_iff] at made
    obtain ⟨g, mg, x, mx, y, my, made⟩ := made
    split at made
    case isFalse => contradiction
    rename_i side
    cases made
    refine .next (exprSettles ranked below c mg typed) fun v good => ?_
    have left := exprSettles ranked below a mx typed
    have right := exprSettles ranked below b my typed
    rw [← side.2] at right
    exact .test (side.1 ▸ good) left right
  | .letIn a b, Γ, ρ, i, x, made, typed => by
    refine .later ?_
    simp only [say]
    simp only [expr, Option.bind_eq_some_iff] at made
    obtain ⟨x, mx, y, my, made⟩ := made
    split at made
    case isFalse => contradiction
    cases made
    exact .next (exprSettles ranked below a mx typed) fun v good =>
      exprSettles ranked below b (ρ := v :: ρ) (x := y) my (.cons good typed)
  | .call f es, Γ, ρ, i, x, made, typed => by
    refine .later ?_
    simp only [say]
    simp only [expr, Option.bind_eq_some_iff] at made
    obtain ⟨xs, mxs, fd, found, made⟩ := made
    split at made
    case isFalse => contradiction
    rename_i side
    cases made
    refine .next (argsSettle ranked below es mxs typed) fun vs good => ?_
    rw [side.1] at good
    simp only [found, nowEnv_eq]
    simp only [(lengths good).symm, ↓reduceIte]
    exact below f fd vs found (side.2.resolve_left ranked) good

private theorem argsSettle {W : World} {S : Site} (ranked : W.ranks ≠ none)
    (below : Below W S.room) {Δ : Context} : ∀ (es : List Expr) {Γ ρ i x},
    args W S Δ Γ i es = some x → Typed Γ ρ →
    Settles (fun n => sayArgs W.P n ρ es) (Aligned Good x.ty)
  | [], Γ, ρ, i, x, made, typed => by
    refine .later ?_
    simp only [sayArgs]
    simp only [args, Option.some.injEq] at made
    subst made
    exact .value .nil
  | a :: es, Γ, ρ, i, x, made, typed => by
    refine .later ?_
    simp only [sayArgs]
    simp only [args, Option.bind_eq_some_iff] at made
    obtain ⟨x, mx, y, my, made⟩ := made
    cases made
    exact .next (exprSettles ranked below a mx typed) fun v good =>
      .next (argsSettle ranked below es my typed) fun vs goods => .value (.cons good goods)
end

private theorem demandsSettle {W : World} {S : Site} (ranked : W.ranks ≠ none)
    (below : Below W S.room) {c : Nat} : ∀ (qs : List Expr) {Γ ρ i x},
    demands W S Γ i c qs = some x → Typed Γ ρ →
    Settles (fun n => sayAll W.P n c ρ qs) (fun _ => True)
  | [], Γ, ρ, i, x, made, typed => by
    refine .later ?_
    simp only [sayAll]
    exact .value trivial
  | q :: qs, Γ, ρ, i, x, made, typed => by
    refine .later ?_
    simp only [sayAll]
    simp only [demands, Option.bind_eq_some_iff] at made
    obtain ⟨x, mx, y, my, made⟩ := made
    split at made
    case isFalse => contradiction
    rename_i side
    refine .next (exprSettles ranked below q mx typed) fun v good => ?_
    exact .test (side ▸ good) (demandsSettle ranked below qs my typed) (.now fun _ _ => trivial)

private theorem numbersSettle {W : World} {S : Site} (ranked : W.ranks ≠ none)
    (below : Below W S.room) : ∀ (ps : List (Sum (List Nat) Expr)) {Δ Γ ρ i x},
    numbers W S Δ Γ i ps = some x → Typed Γ ρ →
    Settles (fun n => sayParts W.P n ρ ps) (fun _ => True)
  | [], Δ, Γ, ρ, i, x, made, typed => by
    refine .later ?_
    simp only [sayParts]
    exact .value trivial
  | .inl bytes :: ps, Δ, Γ, ρ, i, x, made, typed => by
    refine .later ?_
    simp only [sayParts]
    simp only [numbers, Option.map_eq_some_iff] at made
    obtain ⟨y, my, _⟩ := made
    exact .next (numbersSettle ranked below ps my typed) fun _ _ => .value trivial
  | .inr e :: ps, Δ, Γ, ρ, i, x, made, typed => by
    refine .later ?_
    simp only [sayParts]
    simp only [numbers, Option.bind_eq_some_iff] at made
    obtain ⟨x, mx, y, my, made⟩ := made
    split at made
    case isFalse => contradiction
    rename_i side
    refine .next (exprSettles ranked below e mx typed) fun v good => ?_
    rw [side.1] at good
    obtain ⟨m, rfl, hm⟩ := asInt good
    simp only [hm, ↓reduceIte]
    exact .next (numbersSettle ranked below ps my typed) fun _ _ => .value trivial

/-- How a block ends whose ends all have a value, or none. -/
private def Closed (value : Bool) (ty : Option Ty) (ρ : Env) (e : End) : Prop :=
  match e with
  | .value v => value = true ∧ ∃ ty', ty = some ty' ∧ Good ty' v
  | .past ρ' => value = false ∧ ∃ more, ρ' = more ++ ρ
  | _ => False

private theorem Closed.under {value ty ρ v e} (h : Closed value ty (v :: ρ) e) :
    Closed value ty ρ e := by
  match e, h with
  | .value _, h => exact h
  | .past _, ⟨a, more, b⟩ => exact ⟨a, more ++ [v], by simp [b]⟩

private theorem Settles.weaken {x : Nat → Said α} {T U : α → Prop} (h : Settles x T)
    (convert : ∀ v, T v → U v) : Settles x U := by
  obtain ⟨r, w, good, run⟩ := h
  exact ⟨r, w, fun v eq => convert v (good v eq), run⟩

private theorem Closed.meets {value ty ty' ρ e} (fits : ∀ t, ty = some t → ty' = some t)
    (h : Closed value ty ρ e) : Closed value ty' ρ e := by
  match e, h with
  | .value _, ⟨a, t, b, c⟩ => exact ⟨a, t, fits t b, c⟩
  | .past _, h => exact h

private theorem talkSettles {W : World} {S : Site} (ranked : W.ranks ≠ none)
    (narrow : W.wide = false) (below : Below W S.room) : ∀ (t : Talk) {value L Γ ρ i x},
    L.over = none → talk W S L Γ i t = some x → endsWith value t = true → Typed Γ ρ →
    Settles (fun n => sayBody W.P n ρ t) (Closed value x.ty ρ)
  | .done e, value, L, Γ, ρ, i, x, once, made, ends, typed => by
    refine .later ?_
    simp only [sayBody]
    simp only [talk, ended_plain once, Option.map_eq_some_iff] at made
    obtain ⟨x, made, rfl⟩ := made
    exact .next (exprSettles ranked below e made typed) fun v good =>
      .value ⟨ends, _, rfl, good⟩
  | .close, value, L, Γ, ρ, i, x, once, made, ends, typed => by
    refine .later ?_
    simp only [sayBody]
    exact .value ⟨by simpa [endsWith] using ends, [], rfl⟩
  | .fork c a b, value, L, Γ, ρ, i, x, once, made, ends, typed => by
    refine .later ?_
    simp only [sayBody]
    simp only [talk, Option.bind_eq_some_iff] at made
    obtain ⟨g, mg, x, mx, y, my, ty, joint, made⟩ := made
    split at made
    case isFalse => contradiction
    rename_i side
    cases made
    simp only [endsWith, Bool.and_eq_true] at ends
    refine .next (exprSettles ranked below c mg typed) fun v good => ?_
    have left := talkSettles ranked narrow below a (Labels.deeper_plain once 1) mx ends.1 typed
    have right := talkSettles ranked narrow below b (Labels.deeper_plain once 1) my ends.2 typed
    exact .test (side ▸ good) (left.weaken fun _ => .meets fun _ => (meets joint).1)
      (right.weaken fun _ => .meets fun _ => (meets joint).2)
  | .bind e rest, value, L, Γ, ρ, i, x, once, made, ends, typed
  | .act e rest, value, L, Γ, ρ, i, x, once, made, ends, typed => by
    refine .later ?_
    simp only [sayBody]
    simp only [talk, Option.bind_eq_some_iff] at made
    obtain ⟨x, mx, y, my, made⟩ := made
    split at made
    case isFalse => contradiction
    cases made
    exact .next (exprSettles ranked below e mx typed) fun v good =>
      (talkSettles ranked narrow below rest once my ends (.cons (a := (_, x.ty)) good typed)).weaken fun _ h => h.under
  | .print err line message rest, value, L, Γ, ρ, i, x, once, made, ends, typed => by
    refine .later ?_
    simp only [sayBody]
    simp only [talk, Option.bind_eq_some_iff] at made
    obtain ⟨x, mx, y, my, made⟩ := made
    split at made
    case isFalse => contradiction
    cases made
    exact .next (numbersSettle ranked below message.parts mx typed) fun bytes _ =>
      .next (.value (T := fun _ => True) trivial) fun _ _ =>
      (talkSettles ranked narrow below rest once my ends (.cons (a := (_, .int)) (b := .i 0) KernelStack.zero typed)).weaken fun _ h => h.under
  | .when c a b rest, value, L, Γ, ρ, i, x, once, made, ends, typed => by
    refine .later ?_
    simp only [sayBody]
    simp only [talk, Option.bind_eq_some_iff] at made
    obtain ⟨g, mg, x, mx, y, my, z, mz, made⟩ := made
    split at made
    case isFalse => contradiction
    rename_i side
    cases made
    obtain ⟨bool, joint, _, left, right⟩ := side
    have arm := talkSettles ranked narrow below b (Labels.deeper_plain once 1) my right typed
    refine .next (.next (exprSettles ranked below c mg typed) fun v good =>
      .test (T := Closed false (some .int) ρ) (bool ▸ good)
        ((talkSettles ranked narrow below a (Labels.deeper_plain once 1) mx left typed).weaken fun _ => .meets fun _ =>
          (meets joint).1)
        (arm.weaken fun _ => .meets fun _ => (meets joint).2)) fun last closed => ?_
    match last, closed with
    | .past _, ⟨_, more, rfl⟩ =>
      simp only [KernelStack.resume, same_outer]
      exact (talkSettles ranked narrow below rest once mz ends (.cons (a := (_, .int)) (b := .i 0) KernelStack.zero typed)).weaken fun _ h => h.under
    | .value _, ⟨no, _⟩ => contradiction
  | .turn .., _, _, _, _, _, _, _, made, _, _ => by simp only [talk, reduceCtorEq] at made
  | .set .., _, _, _, _, _, _, _, made, _, _ | .loop .., _, _, _, _, _, _, _, made, _, _
  | .count .., _, _, _, _, _, _, _, made, _, _ | .leave _, _, _, _, _, _, _, _, made, _, _
  | .give _, _, _, _, _, _, _, _, made, _, _ => by
    simp [talk, narrow] at made

private theorem paramsTyped {params : List Ty} {vs : Env} (h : Aligned Good params vs) :
    Typed (paramCtx params) vs := by
  suffices all : ∀ j, Typed ((params.zipIdx j).map fun p => (p.2, p.1)) vs from all 0
  induction h with
  | nil => exact fun _ => .nil
  | cons one _ ih =>
    intro j
    rw [List.zipIdx_cons, List.map_cons]
    exact .cons one (ih (j + 1))

private theorem below {W : World} {M : CoreBytes.Program} {free : Prop} (linked : Linked W M free)
    (ranked : W.ranks ≠ none) (narrow : W.wide = false) (once : W.tails = []) :
    ∀ room, Below W room
  | 0 => fun _ _ _ _ no => absurd no (Nat.not_lt_zero _)
  | room + 1 => by
    intro f fd vs found low given
    obtain ⟨S, extra, _, same, compiled, _⟩ := linked.each f fd found
    simp only [framed, Option.map_eq_some_iff] at compiled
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
      exact below linked ranked narrow once room g gd ws at' (by simp only at lt; omega) aligned
    have typed := paramsTyped given
    refine .next (demandsSettle ranked less _ mpre typed) fun _ _ => ?_
    refine .next (T := Good fd.ret) (.next (talkSettles ranked narrow (S := { S with
        slots := some ((fd.params ++ fd.ret :: extra).map tag)
        home := (fd.params.length, fd.ret)
        held := (paramCtx fd.params).map Prod.fst }) less _ rfl mx side.2.2 typed)
      fun last closed => ?_) fun v good => ?_
    · match last, closed with
      | .value v, ⟨_, _, one, good⟩ =>
        rcases side.1 with no | two
        · cases no.symm.trans one
        · cases two.symm.trans one
          exact .value good
      | .past _, ⟨no, _⟩ => contradiction
    · exact .next (demandsSettle ranked less _ mpost (.cons good typed)) fun _ _ => .value good

/-- A program with an image has a result. -/
theorem image_settles {P main inline m} (built : image P main inline = some m) :
    ∃ r w, ∃ k, ∀ n ≥ k, say P n [] (.call main []) = some (r, w) := by
  have linked := image_linked built
  obtain ⟨fd, _, found, _, params, _, rank, _⟩ := image_parts built
  have ranked : (world P true false).ranks ≠ none := by intro h; cases h
  have rest := below linked ranked rfl rfl 256 main fd [] ((world_P P true false []).symm ▸ found) rank
    (params ▸ .nil)
  rw [world_P] at rest
  obtain ⟨r, w, _, k, run⟩ := rest
  refine ⟨r, w, k + 2, ?_⟩
  rintro (_|_|n) h
  · omega
  · omega
  have := run (n + 1) (by omega)
  have start : ∀ f : List Val → Said Val, andThen (tell (.ok [])) f = f [] := by
    intro f
    simp [andThen, tell]
  simp only [say, sayArgs, start, found, params, nowEnv_eq, List.length_nil, ↓reduceIte]
  exact this

private theorem talk_quiet {W : World} {S : Site} (narrow : W.wide = false) : ∀ (t : Talk) {L Γ i x},
    talk W S L Γ i t = some x → ∃ e, t.quiet = some e
  | .done e, _, _, _, _, _ => ⟨e, rfl⟩
  | .close, _, _, _, _, _ => ⟨_, rfl⟩
  | .fork c a b, _, _, _, _, made => by
    simp only [talk, Option.bind_eq_some_iff] at made
    obtain ⟨_, _, _, ma, _, mb, _⟩ := made
    obtain ⟨_, ha⟩ := talk_quiet narrow a ma
    obtain ⟨_, hb⟩ := talk_quiet narrow b mb
    exact ⟨_, by simp only [Talk.quiet, ha, hb]; rfl⟩
  | .bind _ rest, _, _, _, _, made | .act _ rest, _, _, _, _, made
  | .print _ _ _ rest, _, _, _, _, made => by
    simp only [talk, Option.bind_eq_some_iff] at made
    obtain ⟨_, _, _, mr, _⟩ := made
    obtain ⟨_, hr⟩ := talk_quiet narrow rest mr
    exact ⟨_, by simp only [Talk.quiet, hr]; rfl⟩
  | .when c a b rest, _, _, _, _, made => by
    simp only [talk, Option.bind_eq_some_iff] at made
    obtain ⟨_, _, _, ma, _, mb, _, mr, _⟩ := made
    obtain ⟨_, ha⟩ := talk_quiet narrow a ma
    obtain ⟨_, hb⟩ := talk_quiet narrow b mb
    obtain ⟨_, hr⟩ := talk_quiet narrow rest mr
    exact ⟨_, by simp only [Talk.quiet, ha, hb, hr]; rfl⟩
  | .turn .., _, _, _, _, made => by simp only [talk, reduceCtorEq] at made
  | .set .., _, _, _, _, made | .loop .., _, _, _, _, made | .count .., _, _, _, _, made
  | .leave _, _, _, _, _, made | .give _, _, _, _, _, made => by
    simp [talk, narrow] at made

private theorem quiet_all : ∀ P : List TalkFun,
    (∀ fd ∈ P, ∃ e, fd.body.quiet = some e) → ∃ Q, quiet P = some Q
  | [], _ => ⟨[], rfl⟩
  | fd :: rest, all => by
    obtain ⟨e, he⟩ := all fd List.mem_cons_self
    obtain ⟨Q, hQ⟩ := quiet_all rest fun g mem => all g (List.mem_cons_of_mem _ mem)
    exact ⟨_, by simp only [quiet, TalkFun.quiet, he, hQ]; rfl⟩

/-- Without its output it is a program of Kernel-0. -/
theorem image_quiet {P main inline ranked m} (built : image P main inline ranked = some m) :
    ∃ Q, quiet P = some Q := by
  refine quiet_all P fun fd mem => ?_
  obtain ⟨f, found⟩ := List.mem_iff_getElem?.mp mem
  obtain ⟨_, _, _, _, compiled, _⟩ := (image_linked built).each f fd
    ((world_P P ranked false []).symm ▸ found)
  have once : (world P ranked false).tails = [] := by cases ranked <;> rfl
  simp only [framed, core, once, List.contains_nil, Bool.false_eq_true, ↓reduceIte, inner,
    Option.map_eq_some_iff, Option.bind_eq_some_iff] at compiled
  obtain ⟨_, ⟨_, _, _, body, _⟩, _⟩ := compiled
  exact talk_quiet (by cases ranked <;> rfl) _ body

/-- The source comes to an end with this result and output, by the rules of Kernel-0
    where they speak, and so does the module: with the same value or status and the
    same bytes on each stream, whatever the depth was before. -/
def Same (P : List TalkFun) (main : Nat) (file : CoreBytes.Bytes) : Prop :=
  ∃ Q r w o, quiet P = some Q ∧ Eval Q [] (.call main []) r ∧
    Reaches Q (.call main []) r ∧
    (∃ k, ∀ n ≥ k, say P n [] (.call main []) = some (r, w)) ∧
    answer r = some o.status ∧ (∀ e, stream e (heard o.events) = stream e w) ∧
    ((stream false w).length + (stream true w).length ≤ outputLimit →
      ∃ k, ∀ n ≥ k, ∀ d, performFile file n d = some o)

/-- For every program and every file: if the file is the image of the program, both
    agree. Nothing has to be run. -/
theorem every_program {P : List TalkFun} {main : Nat} {inline : Bool} {file : CoreBytes.Bytes}
    (h : isImage P main inline true file = true) : Same P main file := by
  obtain ⟨m, built, read⟩ := isImage_iff h
  obtain ⟨Q, whole⟩ := image_quiet built
  obtain ⟨r, w, k, said⟩ := image_settles built
  have ev := quiet_eval whole (said k (Nat.le_refl _))
  have steps := source_steps ev
  rw [close, substEnvAt] at steps
  obtain ⟨o, runs, agree⟩ := image_says built (said k (Nat.le_refl _))
  rcases agree with ⟨status, same⟩ | ⟨no, _⟩
  · exact ⟨Q, r, w, o, whole, ev, steps, ⟨k, said⟩, status, same, file_of_image read runs same⟩
  · contradiction

/-- If the source comes to an end, the module agrees or refuses a call that is
    more than 256 deep. -/
def SameOrDeep (P : List TalkFun) (main : Nat) (file : CoreBytes.Bytes) : Prop :=
  ∀ n r w, say P n [] (.call main []) = some (r, w) → ∃ m o,
    decodeProgram file = some m ∧ presses m o ∧
    (Limit o ∨ answer r = some o.status ∧ (∀ e, stream e (heard o.events) = stream e w) ∧
      ((stream false w).length + (stream true w).length ≤ outputLimit →
        ∃ k, ∀ n ≥ k, ∀ d, performFile file n d = some o))

/-- Also when calls can form a cycle. -/
theorem every_finite {P : List TalkFun} {main : Nat} {inline ranked : Bool}
    {file : CoreBytes.Bytes} (h : isImage P main inline ranked file = true) :
    SameOrDeep P main file := by
  intro n r w said
  obtain ⟨m, built, read⟩ := isImage_iff h
  obtain ⟨o, runs, agree⟩ := image_says built said
  refine ⟨m, o, read, runs, ?_⟩
  rcases agree with ⟨status, same⟩ | ⟨_, deep⟩
  · exact .inr ⟨status, same, file_of_image read runs same⟩
  · exact .inl deep

/-- If the source comes to an end, the module does so with the same value or status
    and the same bytes on each stream, whatever the depth was before. When the calls
    are not `ranked` it can also refuse a call that is more than 256 deep. -/
def SameWhenDone (P : List TalkFun) (main : Nat) (ranked : Bool) (file : CoreBytes.Bytes) :
    Prop :=
  ∀ n r w, say P n [] (.call main []) = some (r, w) → ∃ m o,
    decodeProgram file = some m ∧ presses m o ∧
    (ranked = false ∧ Limit o ∨
      answer r = some o.status ∧ (∀ e, stream e (heard o.events) = stream e w) ∧
      ((stream false w).length + (stream true w).length ≤ outputLimit →
        ∃ k, ∀ n ≥ k, ∀ d, performFile file n d = some o))

/-- For every program and every file, also with assignments, loops and early exits:
    if the file is the image of the program, both agree whenever the source comes to
    an end. The module need not be run. That a program with loops comes to an end is
    not shown, and nothing is said about one that does not. -/
theorem every_ending {P : List TalkFun} {main : Nat} {inline ranked wide : Bool} {tails}
    {file : CoreBytes.Bytes} (h : isImage P main inline ranked file wide tails = true) :
    SameWhenDone P main ranked file := by
  intro n r w said
  obtain ⟨m, built, read⟩ := isImage_iff h
  obtain ⟨o, runs, agree⟩ := image_says built said
  refine ⟨m, o, read, runs, ?_⟩
  rcases agree with ⟨status, same⟩ | deep
  · exact .inr ⟨status, same, file_of_image read runs same⟩
  · exact .inl deep

#print axioms image_says
#print axioms image_settles
#print axioms every_program
#print axioms every_finite
#print axioms every_ending
end Bridge.Speak
