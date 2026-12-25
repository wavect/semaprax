/- Append after Eval and Lower. A deterministic executor for the symbolic
   instruction machine. It receives no source program or evaluation proof. -/
namespace KernelStack
open Kernel0

private abbrev Runner := Env → List Instr → List Val → Option Results

-- A call pops exactly its arguments and enters a fresh frame. Only a
-- singleton return stack can restore the untouched suffix of the caller.
private def invokeFrame (T : Table) (run : Runner) (f arity : Nat) (s : List Val) :
    Option Results := do
  let (expected, body) ← T[f]?
  if expected ≠ arity ∨ s.length < arity then none
  else
    match ← run (s.take arity).reverse body [] with
    | .error c => return .error c
    | .ok [v] => return .ok (v :: s.drop arity)
    | .ok _ => none

private def advance (T : Table) (run : Runner) (ρ : Env) :
    Option Results → Instr → Option Results
  | none, _ => none
  | some (.error c), _ => some (.error c)
  | some (.ok s), i =>
    match i, s with
    | .push v, _ => some (.ok (v :: s))
    | .get j, _ => ρ[j]?.map fun v => .ok (v :: s)
    | .arith op, .i y :: .i x :: rest => some (place (arith op x y) rest)
    | .cmp op, .i y :: .i x :: rest => some (.ok (.b (evalCmp op x y) :: rest))
    | .cmp op, .b y :: .b x :: rest =>
      match op with
      | .eq | .ne => some (.ok (.b (evalBoolCmp op x y) :: rest))
      | _ => none
    | .neg, .i x :: rest => some (place (negate x) rest)
    | .flip, .b x :: rest => some (.ok (.b (!x) :: rest))
    | .branch yes no, .b test :: rest => run ρ (if test then yes else no) rest
    | .bind body, v :: rest => run (v :: ρ) body rest
    | .call f arity, _ => invokeFrame T run f arity s
    | .demand _, .b true :: rest => some (.ok rest)
    | .demand k, .b false :: _ => some (.error (.contract k))
    | .result checks, v :: rest =>
      match run (v :: ρ) checks [] with
      | some (.ok []) => some (.ok (v :: rest))
      | some (.error c) => some (.error c)
      | _ => none
    | _, _ => none

/-- Fuel bounds nesting depth. Flat sequencing threads the operand stack
    through each instruction, preserving the first error or invalid state. -/
def execute (T : Table) (fuel : Nat) (ρ : Env) (code : List Instr) (s : List Val) :
    Option Results :=
  match fuel with
  | 0 => if code.isEmpty then some (.ok s) else none
  | n + 1 => code.foldl (advance T (execute T n) ρ) (some (.ok s))

private theorem sticky {T run ρ c} (tail : List Instr) :
    tail.foldl (advance T run ρ) (some (.error c)) = some (.error c) := by
  induction tail with
  | nil => rfl
  | cons _ _ ih => exact ih

private theorem restore {T run f vs body r} (s : List Val)
    (lookup : T[f]? = some (vs.length, body))
    (inner : run vs body [] = some (place r [])) :
    invokeFrame T run f vs.length (vs.reverse ++ s) = some (place r s) := by
  have take : (vs.reverse ++ s).take vs.length = vs.reverse :=
    List.take_left' (by simp)
  have drop : (vs.reverse ++ s).drop vs.length = s :=
    List.drop_left' (by simp)
  simp [invokeFrame, lookup, take, drop, inner]
  cases r <;> rfl

/-- Every finite run determines a result at every sufficiently large depth. -/
theorem eventual {T ρ code s r} (h : Run T ρ code s r) :
    ∃ k, ∀ n ≥ k, execute T n ρ code s = some r := by
  induction h with
  | empty => exact ⟨0, fun n _ => by cases n <;> rfl⟩
  | seq _ _ first next =>
    obtain ⟨ka, a⟩ := first
    obtain ⟨kb, b⟩ := next
    refine ⟨max ka kb + 1, ?_⟩
    rintro (_ | n) hn
    · omega
    have left := a (n + 1) (by omega)
    have right := b (n + 1) (by omega)
    simp only [execute, List.foldl_append] at left right ⊢
    rw [left]
    exact right
  | stop _ first =>
    obtain ⟨k, a⟩ := first
    refine ⟨k + 1, ?_⟩
    rintro (_ | n) hn
    · omega
    have left := a (n + 1) (by omega)
    simp only [execute, List.foldl_append] at left ⊢
    rw [left]
    exact sticky _
  | push | arith | cmpI | neg | flip | demand | broken =>
    exact ⟨1, fun n hn => by cases n <;> first | rfl | omega⟩
  | get read =>
    refine ⟨1, ?_⟩
    rintro (_ | n) hn
    · omega
    simp [execute, advance, read]
  | @cmpB _ _ op _ _ hop =>
    refine ⟨1, ?_⟩
    rintro (_ | n) hn
    · omega
    cases op <;> first | rfl | exact False.elim hop
  | yes _ ih | no _ ih | bind _ ih =>
    obtain ⟨k, inner⟩ := ih
    refine ⟨k + 1, ?_⟩
    rintro (_ | n) hn
    · omega
    exact inner n (by omega)
  | call lookup _ ih =>
    obtain ⟨k, inner⟩ := ih
    refine ⟨k + 1, ?_⟩
    rintro (_ | n) hn
    · omega
    exact restore _ lookup (inner n (by omega))
  | @result _ _ _ _ r _ ih =>
    obtain ⟨k, inner⟩ := ih
    refine ⟨k + 1, ?_⟩
    rintro (_ | n) hn
    · omega
    have checked := inner n (by omega)
    cases r <;> simp only [keep, Except.map] at checked ⊢ <;>
      simp only [execute, List.foldl_cons, List.foldl_nil, advance, checked]

theorem run_unique {T ρ code s a b} (x : Run T ρ code s a) (y : Run T ρ code s b) :
    a = b := by
  obtain ⟨k, hx⟩ := eventual x
  obtain ⟨l, hy⟩ := eventual y
  exact Option.some.inj ((hx (max k l) (Nat.le_max_left _ _)).symm.trans
    (hy (max k l) (Nat.le_max_right _ _)))

theorem eval_unique {P ρ e a b} (x : Eval P ρ e a) (y : Eval P ρ e b) : a = b := by
  have eq := run_unique (simulate x []) (simulate y [])
  cases a <;> cases b <;> simp_all [place, Except.map]

example : (execute [(2, [.get 0, .get 1, .arith .sub])] 2 []
    [.call 0 2] [.i 3, .i 7, .b false]).map (fun r => r.toOption) =
    some (some [.i 4, .b false]) := by decide
example : (execute [] 1 [] [.arith .div, .get 99] [.i 0, .i 1]).map
    (fun r => match r with | .error c => c | .ok _ => .contract 0) =
    some (.arithmetic 4) := by decide

#print axioms eventual
#print axioms run_unique
#print axioms eval_unique
end KernelStack
