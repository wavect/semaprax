/- Callers keep their locals and operand tail. An early exit propagates
   the callee observation without executing the normal return sequence. -/
namespace Bridge
open Kernel0 KernelStack CoreBytes

private def freshWord : Ty → Word
  | .int => .i64 0
  | .bool => .i32 0

private theorem initSlots (ts : List Ty) :
    (ts.map tag).mapM CoreBytes.zero = some (ts.map freshWord) := by
  induction ts with
  | nil => rfl
  | cons t ts ih =>
    cases t <;> simp only [List.map_cons, List.mapM_cons, ih] <;> rfl

private theorem initLane (ts : List Ty) :
    (ts.map freshWord).map laneOf = ts.map tag := by
  induction ts with
  | nil => rfl
  | cons t ts ih => cases t <;> simp only [List.map_cons, ih] <;> rfl

private theorem argLane {ts vs} (h : Aligned Good ts vs) :
    (vs.map word).map laneOf = ts.map tag := by
  induction h with
  | nil => rfl
  | cons g _ ih => simp only [List.map_cons, goodLane g, ih]

private theorem argSlots {ts vs} (h : Aligned Good ts vs) (xs : List Word)
    (j : Nat) (atIndex : ∀ i, xs[j + i]? = (vs.map word ++ xs.drop (j + vs.length))[i]?) :
    Aligned (fun (p : Nat × Ty) v => Good p.2 v ∧ xs[p.1]? = some (word v))
      ((ts.zipIdx j).map fun p => (p.2, p.1)) vs := by
  induction h generalizing j with
  | nil => exact .nil
  | cons g _ ih =>
    rw [List.zipIdx_cons, List.map_cons]
    refine .cons ⟨g, ?_⟩ (ih (j+1) ?_)
    · simpa using atIndex 0
    · intro i
      simpa [Nat.add_assoc, Nat.add_comm, Nat.add_left_comm] using atIndex (i+1)

private def newFrame (s : State) (vs : Env) (ts : List Ty) : State :=
  ⟨vs.map word ++ ts.map freshWord, [], s.depth, s.history⟩

private theorem initFrame {params vs} (args : Aligned Good params vs) (s : State) (ts : List Ty)
    (depth : (s.depth + 1).toNat ≤ 256) :
    Frame ((params ++ ts).map tag) (paramCtx params) vs
      {newFrame s vs ts with depth := s.depth + 1} := by
  refine ⟨?_, argSlots args _ 0 ?_, depth⟩
  · simp only [newFrame, List.map_append, argLane args, initLane]
  · intro i
    simp [newFrame]

private def resume (s : State) (ret : Ty) : Flow → Option Flow
  | .stop o => some (.stop o)
  | .next callee => do
    let [v] := callee.stack | none
    guard (laneOf v = tag ret)
    return .next ⟨s.locals, v :: s.stack, callee.depth, callee.history⟩

private theorem invokeRun {m : Image} {f : Nat} {params : List Ty} {ret : Ty}
    {locals : List Ty} {body : List Op} {vs : Env} (s : State)
    (code : m.funcs[f]? = some ⟨params.map tag, tag ret, (ret :: locals).map tag, body⟩)
    (args : Aligned Good params vs) {a b : Flow}
    (inner : Runs m body (newFrame s vs (ret :: locals)) a)
    (finish : resume s ret a = some b) :
    Runs m [.call (7+f)] {s with stack := (vs.map word).reverse ++ s.stack} b := by
  obtain ⟨k, hk⟩ := inner
  refine ⟨k+1, ?_⟩
  rintro (_|n) h
  · omega
  have len : params.length = (vs.map word).reverse.length := by
    simpa using congrArg List.length (argLane args).symm
  have taken : (((vs.map word).reverse ++ s.stack).take params.length).reverse = vs.map word := by
    rw [len, List.take_left, List.reverse_reverse]
  have rest : ((vs.map word).reverse ++ s.stack).drop params.length = s.stack := by
    rw [len, List.drop_left]
  change invoke m (execute m n) (7+f) _ = some b
  have ge : ¬7 + f < 6 := by omega
  have ne : 7 + f ≠ 6 := by omega
  have sub : 7 + f - 7 = f := by omega
  have run := hk n (by omega)
  unfold newFrame at run
  simp only [invoke, ge, ne, beq_iff_eq, sub, code, ↓reduceIte,
    Option.bind_eq_bind, Option.bind_some, List.length_map, taken, rest, argLane args,
    initSlots, run]
  exact finish

private theorem getWord {m : Image} {s : State} {i : Nat} {v : Word}
    (atIndex : s.locals[i]? = some v) :
    Runs m [.get i] s (.next {s with stack := v :: s.stack}) := by
  refine ⟨1, ?_⟩
  rintro (_|n) h
  · omega
  simp [CoreBytes.execute, CoreBytes.advance, step, atIndex]

private theorem putWord {m : Image} {s : State} {i : Nat} {v old : Word}
    (atIndex : s.locals[i]? = some old) (same : laneOf old = laneOf v) :
    Runs m [.setLocal i] {s with stack := v :: s.stack}
      (.next {s with locals := s.locals.set i v}) := by
  refine ⟨1, ?_⟩
  rintro (_|n) h
  · omega
  simp [CoreBytes.execute, CoreBytes.advance, step, atIndex, same]

  rfl

private theorem epilogue {m : Image} {i : Nat} {s : State} {v : Word}
    (slot : (s.locals.map laneOf)[i]? = some (laneOf v)) :
    Runs m ([.setLocal i] ++ leave ++ [.get i]) {s with stack := v :: s.stack}
      (.next {s with locals := s.locals.set i v, stack := v :: s.stack, depth := s.depth - 1}) := by
  rw [List.getElem?_map] at slot
  obtain ⟨old, read, eq⟩ := Option.map_eq_some_iff.mp slot
  have bound : i < s.locals.length := by
    exact List.getElem?_eq_some_iff.mp read |>.choose
  have decr : Runs m leave {s with locals := s.locals.set i v}
      (.next {s with locals := s.locals.set i v, depth := s.depth - 1}) := by
    refine ⟨1, ?_⟩
    rintro (_|n) h
    · omega
    exact decrement m n _
  refine ((putWord read eq).chain decr).chain (getWord ?_)
  simp [bound]

private theorem entered (m : Image) (s : State) (h : (s.depth + 1).toNat ≤ 256) :
    Runs m enter s (.next {s with depth := s.depth + 1}) := by
  refine ⟨2, fun n hn => ?_⟩
  obtain ⟨k, rfl⟩ : ∃ k, n = k + 2 := ⟨n-2, by omega⟩
  rw [guard_result, ite_eq_right (by omega)]

private theorem refusedEntry (m : Image) (s : State) (h : (s.depth + 1).toNat = 257) :
    ∃ o, Runs m enter s (.stop o) ∧ Limit o := by
  refine ⟨⟨.depthLimit,257,s.history.reverse ++ [⟨6,[18],none⟩]⟩, ⟨2, ?_⟩, ?_⟩
  · intro n hn
    obtain ⟨k, rfl⟩ : ∃ k, n = k + 2 := ⟨n-2, by omega⟩
    rw [guard_result, h, ite_eq_left (by decide)]
  · simp [Limit]

theorem callFrame {m : Image} {f : Nat} {params : List Ty} {ret : Ty}
    {locals : List Ty} {body : List Op} {r : Result} {vs : Env}
    (s : State) (hd : s.depth.toNat ≤ 256)
    (code : m.funcs[f]? = some ⟨params.map tag, tag ret, (ret :: locals).map tag,
      framedCode params.length body⟩)
    (args : Aligned Good params vs)
    (ih : ∀ t, Frame ((params ++ ret :: locals).map tag) (paramCtx params) vs t →
      Gives m body t (Post ((params ++ ret :: locals).map tag) (paramCtx params) vs t ret) r) :
    Gives m [.call (7+f)] {s with stack := (vs.map word).reverse ++ s.stack} (Pushed s ret) r := by
  let base := newFrame s vs (ret :: locals)
  have plus : (s.depth + 1).toNat = s.depth.toNat + 1 := by
    rw [BitVec.toNat_add]
    change (s.depth.toNat + 1) % 2^32 = _
    exact Nat.mod_eq_of_lt (by omega)
  by_cases h : (s.depth + 1).toNat ≤ 256
  · have pre := entered m base h
    cases ih _ (initFrame args s (ret :: locals) h) with
    | fail run status =>
      exact .fail (invokeRun s code args
        ((((pre.chain run).sticky _).sticky _).sticky _) rfl) status
    | limit run hit =>
      exact .limit (invokeRun s code args
        ((((pre.chain run).sticky _).sticky _).sticky _) rfl) hit
    | @done v t run post =>
      obtain ⟨good, st, dp, lanes, _⟩ := post
      have slot : (t.locals.map laneOf)[params.length]? = some (laneOf (word v)) := by
        rw [lanes, goodLane good, List.getElem?_map]
        simp
      change t.stack = [word v] at st
      let out : State := ⟨t.locals.set params.length (word v), [word v], t.depth - 1, t.history⟩
      have epi : Runs m ([.setLocal params.length] ++ leave ++ [.get params.length]) t (.next out) := by
        have aux := epilogue (m:=m) (s:={t with stack := []}) (i:=params.length) (v:=word v) slot
        have eq : {t with stack := [word v]} = t := by rw [← st]
        change Runs m _ {t with stack := [word v]} (.next out) at aux
        exact eq ▸ aux
      have total : Runs m (framedCode params.length body) base (.next out) := by
        unfold framedCode
        rw [List.append_assoc (enter ++ body), List.append_assoc (enter ++ body)]
        exact (pre.chain run).chain epi
      refine .done (t := ⟨s.locals,word v :: s.stack,t.depth-1,t.history⟩)
        (invokeRun s code args total ?_) ⟨good,rfl,?_,rfl⟩
      · simp [resume, out, goodLane good, guard]
      · change t.depth - 1 = s.depth
        rw [dp, BitVec.add_sub_cancel]
  · have lim : (s.depth + 1).toNat = 257 := by omega
    obtain ⟨o, refusal, hit⟩ := refusedEntry m base lim
    exact .limit (invokeRun s code args
      ((((refusal.sticky _).sticky _).sticky _).sticky _) rfl) hit
end Bridge
