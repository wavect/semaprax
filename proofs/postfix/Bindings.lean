import Model

namespace PostfixBindings

structure State where
  registers : Nat → Int
  next : Nat
  stack : List Nat

def valid (s : State) : Prop := ∀ i ∈ s.stack, i < s.next

def projection (s : State) : List Int := s.stack.map s.registers

-- References in an RHS address earlier numbered bindings.
inductive RHS where
  | digit (n : Fin 10)
  | neg (x : Nat)
  | add (x y : Nat)
  | sub (x y : Nat)
  | mul (x y : Nat)

def eval (r : Nat → Int) : RHS → Int
  | .digit n => n.val
  | .neg a => -r a
  | .add a b => r a + r b
  | .sub a b => r a - r b
  | .mul a b => r a * r b

def store (s : State) (rhs : RHS) (rest : List Nat) : State where
  registers := fun i => if i = s.next then eval s.registers rhs else s.registers i
  next := s.next + 1
  stack := s.next :: rest

def lowerStep (ins : Postfix.Instr) (s : State) : Option State :=
  match ins, s.stack with
  | .push n, rest => some (store s (.digit n) rest)
  | .neg, a :: rest => some (store s (.neg a) rest)
  | .add, b :: a :: rest => some (store s (.add a b) rest)
  | .sub, b :: a :: rest => some (store s (.sub a b) rest)
  | .mul, b :: a :: rest => some (store s (.mul a b) rest)
  | _, _ => none

theorem store_valid (s : State) (rhs : RHS) (rest : List Nat)
    (h : ∀ i ∈ rest, i < s.next) : valid (store s rhs rest) := by
  intro i hi
  simp only [store, List.mem_cons] at hi
  simp only [store]
  rcases hi with he | hi
  · omega
  · have := h i hi
    omega

theorem store_projection (s : State) (rhs : RHS) (rest : List Nat)
    (h : ∀ i ∈ rest, i < s.next) :
    projection (store s rhs rest) = eval s.registers rhs :: rest.map s.registers := by
  have preserve : rest.map (store s rhs rest).registers = rest.map s.registers := by
    apply List.map_congr_left
    intro i hi
    have := h i hi
    simp [store, show i ≠ s.next by omega]
  unfold projection
  change (store s rhs rest).registers s.next :: rest.map (store s rhs rest).registers = _
  rw [preserve]
  simp [store]

theorem lower_step_valid (ins : Postfix.Instr) (s t : State)
    (h : valid s) (ht : lowerStep ins s = some t) : valid t := by
  unfold valid at h
  unfold lowerStep at ht
  split at ht <;> first | contradiction | skip
  all_goals
    cases ht
    apply store_valid
    intro i hi
    apply h
    simp_all

theorem lower_step_agrees (ins : Postfix.Instr) (s : State) (h : valid s) :
    (lowerStep ins s).map projection = Postfix.step ins (projection s) := by
  have hs : ∀ i ∈ s.stack, i < s.next := h
  unfold lowerStep
  split
  all_goals
    simp only [Option.map_some, Option.map_none]
    try
      rw [store_projection]
      · simp_all [projection, Postfix.step, eval]
      · intro i hi
        apply h
        simp_all
  all_goals
    cases ins <;> cases e : s.stack with
    | nil => simp_all [projection, Postfix.step]
    | cons x xs =>
      cases xs <;> simp_all [projection, Postfix.step]

def lowerRun : List Postfix.Instr → State → Option State
  | [], s => some s
  | i :: is, s => (lowerStep i s).bind (lowerRun is)

theorem lower_run_agrees (instructions : List Postfix.Instr) (s : State)
    (h : valid s) : (lowerRun instructions s).map projection =
      Postfix.run instructions (projection s) := by
  induction instructions generalizing s with
  | nil => rfl
  | cons i is ih =>
    rw [lowerRun, Postfix.run, ← lower_step_agrees i s h]
    cases ht : lowerStep i s with
    | none => rfl
    | some t => exact ih t (lower_step_valid i s t h ht)

def empty : State := ⟨fun _ => 0, 0, []⟩

theorem compiled_value (e : Postfix.Expr) :
    (lowerRun (Postfix.code e) empty).map projection = some [Postfix.value e] := by
  rw [lower_run_agrees _ empty (by simp [empty, valid]), Postfix.code_correct]
  rfl

example : ¬ valid ⟨fun _ => 0, 0, [0]⟩ := by simp [valid]
example : lowerStep .sub empty = none := rfl
example : eval (fun i => if i = 0 then 7 else 2) (.sub 0 1) ≠
    eval (fun i => if i = 0 then 7 else 2) (.sub 1 0) := by decide

#print axioms lower_step_valid
#print axioms lower_run_agrees
#print axioms compiled_value
end PostfixBindings
