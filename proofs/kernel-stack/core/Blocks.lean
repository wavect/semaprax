/- The instructions that the compiler emits for `i64` arithmetic when it does
   not call the import (`src/wasm/checked_i64.rs`), and their execution. Three
   scratch locals at `k` hold the left operand, the right operand and the
   result. No live binding may use them. -/
namespace Bridge
open Kernel0 KernelStack CoreBytes CoreBytes.Inline

/-- `zeroOrMinusOne` of the local `i`. -/
def nearZeroCode (i : Nat) : List Op :=
  [.get i, .c64 1, .simple 0x7c, .c64 1, .simple 0x58]

def negateTest (k : Nat) : List Op :=
  [.tee k, .c64 (-9223372036854775808), .simple 0x51]

def negateCode (k : Nat) : List Op :=
  negateTest k ++ [.branch (some 126) [.get k, .call 5] [.c64 0, .get k, .simple 0x7d]]

/-- Call the import on the saved operands if the test on the stack holds. -/
def hostIf (k : Nat) (op : ArithOp) (other : List Op) : List Op :=
  [.branch (some 126) [.get k, .get (k+1), .call (binarySlot op)] other]

def signCode (k first second : Nat) : List Op :=
  [.get k, .get first, .simple 0x85, .get second, .get (k+2), .simple 0x85, .simple 0x83,
    .c64 0, .simple 0x53]

def smallCode (k : Nat) : List Op :=
  [.get k, .c64 2147483648, .simple 0x7c, .get (k+1), .c64 2147483648, .simple 0x7c,
    .simple 0x84, .c64 32, .simple 0x88, .c64 0, .simple 0x51]

def storeCode (k op : Nat) : List Op :=
  [.get k, .get (k+1), .simple op, .setLocal (k+2)]

/-- The test for a fault and the result, with both operands in their locals. -/
def blockCode (k : Nat) : ArithOp → List Op
  | .add => storeCode k 0x7c ++ (signCode k (k+2) (k+1) ++ hostIf k .add [.get (k+2)])
  | .sub => storeCode k 0x7d ++ (signCode k (k+1) k ++ hostIf k .sub [.get (k+2)])
  | .mul => storeCode k 0x7e ++ (smallCode k ++ [.branch (some 126) [.get (k+2)]
      ((nearZeroCode k ++ [.branch (some 127)
        [.get k, .c64 (-1), .simple 0x51, .get (k+1), .c64 (-9223372036854775808), .simple 0x51,
          .simple 0x71]
        [.get (k+2), .get k, .simple 0x7f, .get (k+1), .simple 0x52]]) ++
        hostIf k .mul [.get (k+2)])])
  | .div => divideTest k ++ hostIf k .div [.get k, .get (k+1), .simple 0x7f]
  | .mod => divideTest k ++ hostIf k .mod [.get k, .get (k+1), .simple 0x81]
where
  divideTest (k : Nat) : List Op := nearZeroCode (k+1) ++ [.branch (some 127)
    [.get (k+1), .simple 0x50, .get k, .c64 (-9223372036854775808), .simple 0x51, .simple 0x72]
    [.c32 0]]

def binaryCode (k : Nat) (op : ArithOp) : List Op :=
  [.setLocal (k+1), .setLocal k] ++ blockCode k op

private theorem signedWord {x : Int} (h : fits x) : (BitVec.ofInt 64 x).toInt = x :=
  BitVec.toInt_ofInt_eq_self (by decide : 0 < 64) h.1 (Int.lt_of_le_sub_one h.2)

private theorem inRange (x : BitVec 64) : fits x.toInt :=
  ⟨BitVec.le_toInt x, Int.le_sub_one_of_lt BitVec.toInt_lt⟩

private theorem wordOf (x : BitVec 64) : word (.i x.toInt) = .i64 x := by
  rw [word, BitVec.ofInt_toInt]

/-- Three `i64` locals outside the live bindings. -/
def Scratch (slots : Slots) (Γ : Context) (k : Nat) : Prop :=
  ∀ i, k ≤ i → i < k + 3 → slots[i]? = some 126 ∧ i ∉ Γ.map Prod.fst

theorem Frame.write {slots Γ ρ s} {i : Nat} (h : Frame slots Γ ρ s) (w : BitVec 64)
    (slot : slots[i]? = some 126) (fresh : i ∉ Γ.map Prod.fst) (stack : List Word) :
    Frame slots Γ ρ {s with locals := s.locals.set i (.i64 w), stack := stack} := by
  obtain ⟨hs, elem⟩ := List.getElem?_eq_some_iff.mp slot
  refine ⟨?_, preserveBindings _ h.2.1 fresh, h.2.2⟩
  change (s.locals.set i (.i64 w)).map laneOf = slots
  rw [List.map_set, h.1]
  change slots.set i 126 = slots
  rw [← elem, List.set_getElem_self hs]

theorem Frame.lane {slots Γ ρ s} {i : Nat} (h : Frame slots Γ ρ s)
    (slot : slots[i]? = some 126) : ∃ w, s.locals[i]? = some (.i64 w) := by
  rw [← h.1, List.getElem?_map] at slot
  obtain ⟨w, read, lane⟩ := Option.map_eq_some_iff.mp slot
  cases w with
  | i32 _ => cases lane
  | i64 w => exact ⟨w, read⟩

private theorem written {ls : List Word} {i : Nat} {old : Word} (w : Word)
    (h : ls[i]? = some old) : (ls.set i w)[i]? = some w :=
  List.getElem?_set_self (List.getElem?_eq_some_iff.mp h).choose

private theorem kept {ls : List Word} {i j : Nat} {old : Word} (w : Word)
    (h : ls[i]? = some old) (ne : j ≠ i) : (ls.set j w)[i]? = some old :=
  (List.getElem?_set_ne ne).trans h

theorem Gives.after {m a b s t} {ok : α → State → Prop} {r : Except Nat α}
    (run : Runs m a s (.next t)) (rest : Gives m b t ok r) : Gives m (a ++ b) s ok r := by
  cases rest with
  | done next post => exact .done (run.chain next) post
  | fail next status => exact .fail (run.chain next) status
  | limit next hit => exact .limit (run.chain next) hit

-- One level of nested control is enough for every test.
private theorem straight {m : Image} {ops s f}
    (h : ∀ n, CoreBytes.execute m (n+2) ops s = some f) : Runs m ops s f := by
  refine ⟨2, ?_⟩
  intro n hn
  obtain ⟨j, rfl⟩ : ∃ j, n = j + 2 := ⟨n-2, by omega⟩
  exact h j

variable {m : Image} {ls st : List Word} {d : BitVec 32} {h : List Event}

private theorem flag (b : Bool) : word (.b b) = .i32 (if b then 1 else 0) := rfl

private theorem lowest : BitVec.ofInt 64 (-9223372036854775808) = BitVec.intMin 64 := by decide

local macro "run_block" "[" ts:Lean.Parser.Tactic.simpLemma,* "]" : tactic =>
  `(tactic| (
    apply straight
    intro n
    simp only [CoreBytes.execute, List.foldl_cons, List.foldl_nil, List.cons_append,
      List.nil_append, CoreBytes.advance, step, scalar, numeric, Option.bind_eq_bind,
      Option.bind_some, Option.pure_def, $ts,*]))

theorem nearZeroRun {i : Nat} {w : BitVec 64} (read : ls[i]? = some (.i64 w)) :
    Runs m (nearZeroCode i) ⟨ls, st, d, h⟩
      (.next ⟨ls, word (.b (zeroOrMinusOne w)) :: st, d, h⟩) := by
  run_block [nearZeroCode, read]
  simp only [flag, zeroOrMinusOne, BitVec.ule, decide_eq_true_eq]
  rfl

theorem negateRun {k : Nat} {w old : BitVec 64} (read : ls[k]? = some (.i64 old)) :
    Runs m (negateTest k) ⟨ls, .i64 w :: st, d, h⟩
      (.next ⟨ls.set k (.i64 w), word (.b (w == BitVec.intMin 64)) :: st, d, h⟩) := by
  run_block [negateTest, read, laneOf, guard, lowest]
  simp only [flag, beq_iff_eq]
  rfl

theorem storeRun {k op : Nat} {x y z old : BitVec 64} (hx : ls[k]? = some (.i64 x))
    (hy : ls[k+1]? = some (.i64 y)) (hz : ls[k+2]? = some (.i64 old))
    (compute : ∀ s, scalar op ⟨ls, .i64 y :: .i64 x :: s, d, h⟩ = some (.next ⟨ls, .i64 z :: s, d, h⟩)) :
    Runs m (storeCode k op) ⟨ls, st, d, h⟩ (.next ⟨ls.set (k+2) (.i64 z), st, d, h⟩) := by
  apply straight
  intro n
  simp only [CoreBytes.execute, storeCode, List.foldl_cons, List.foldl_nil, CoreBytes.advance,
    step, hx, hy, hz, compute, laneOf, guard, Option.bind_eq_bind, Option.bind_some,
    Option.pure_def, ↓reduceIte]

theorem signRun {k a b : Nat} {x p q z : BitVec 64} (hx : ls[k]? = some (.i64 x))
    (ha : ls[a]? = some (.i64 p)) (hb : ls[b]? = some (.i64 q))
    (hz : ls[k+2]? = some (.i64 z)) :
    Runs m (signCode k a b) ⟨ls, st, d, h⟩
      (.next ⟨ls, word (.b (((x ^^^ p) &&& (q ^^^ z)).slt 0#64)) :: st, d, h⟩) := by
  run_block [signCode, hx, ha, hb, hz]
  simp only [flag, BitVec.slt, decide_eq_true_eq]
  rfl

theorem smallRun {k : Nat} {x y : BitVec 64} (hx : ls[k]? = some (.i64 x))
    (hy : ls[k+1]? = some (.i64 y)) :
    Runs m (smallCode k) ⟨ls, st, d, h⟩ (.next ⟨ls, word (.b (small x y)) :: st, d, h⟩) := by
  run_block [smallCode, hx, hy]
  simp only [flag, small, beq_iff_eq]
  rfl

/-- A block that computes a flag without touching a local. -/
private theorem flagBlock {yes no : List Op} (b r : Bool)
    (run : Runs m (if b then yes else no) ⟨ls, [], d, h⟩ (.next ⟨ls, [word (.b r)], d, h⟩)) :
    Runs m [.branch (some 127) yes no] ⟨ls, word (.b b) :: st, d, h⟩
      (.next ⟨ls, word (.b r) :: st, d, h⟩) := by
  obtain ⟨k, steps⟩ := run
  refine ⟨k+1, ?_⟩
  rintro (_|n) hn
  · omega
  have chosen := steps n (by omega)
  cases b <;> simp [CoreBytes.execute, CoreBytes.advance, step, branch, word] at chosen ⊢ <;>
    simp [chosen, laneOf, guard]

private theorem bothFlags (p q : Prop) [Decidable p] [Decidable q] :
    (if p then (1 : BitVec 32) else 0) &&& (if q then 1 else 0) = if p ∧ q then 1 else 0 := by
  by_cases a : p <;> by_cases b : q <;> simp [a, b]

private theorem anyFlag (p q : Prop) [Decidable p] [Decidable q] :
    (if p then (1 : BitVec 32) else 0) ||| (if q then 1 else 0) = if p ∨ q then 1 else 0 := by
  by_cases a : p <;> by_cases b : q <;> simp [a, b]

private theorem divideAt {quotient : Bool} {op i j : Nat} {a b : BitVec 64}
    (code : ∀ s, scalar op s = divide quotient s) (ha : ls[i]? = some (.i64 a))
    (hb : ls[j]? = some (.i64 b))
    (safe : ¬(b = 0#64 ∨ (a = BitVec.intMin 64 ∧ b = -1#64))) :
    Runs m [.get i, .get j, .simple op] ⟨ls, st, d, h⟩
      (.next ⟨ls, .i64 (if quotient then a.sdiv b else a.srem b) :: st, d, h⟩) := by
  have safe : ¬(b = 0 ∨ (quotient = true ∧ a = BitVec.intMin 64 ∧ b = -1)) := fun t =>
    safe (t.imp_right And.right)
  apply straight
  intro n
  simp only [CoreBytes.execute, List.foldl_cons, List.foldl_nil, CoreBytes.advance, step, ha, hb,
    code, divide, Option.bind_eq_bind, Option.bind_some, Option.pure_def, safe, ↓reduceIte]

theorem divideRun {k : Nat} {x y : BitVec 64} (hx : ls[k]? = some (.i64 x))
    (hy : ls[k+1]? = some (.i64 y)) :
    Runs m (blockCode.divideTest k) ⟨ls, st, d, h⟩
      (.next ⟨ls, word (.b (faults .div x y)) :: st, d, h⟩) := by
  refine (nearZeroRun hy).chain (flagBlock _ _ ?_)
  cases b : zeroOrMinusOne y with
  | true =>
    simp only [↓reduceIte]
    run_block [hx, hy, flag, faults, b, lowest, ↓reduceIte, Bool.or_eq_true, beq_iff_eq, anyFlag]
    rfl
  | false =>
    simp only [Bool.false_eq_true, ↓reduceIte]
    run_block [flag, faults, b, Bool.false_eq_true, ↓reduceIte]
    rfl

theorem backRun {k : Nat} {x y : BitVec 64} (hx : ls[k]? = some (.i64 x))
    (hy : ls[k+1]? = some (.i64 y)) (hz : ls[k+2]? = some (.i64 (x * y)))
    (big : small x y = false) :
    Runs m (nearZeroCode k ++ [.branch (some 127)
        [.get k, .c64 (-1), .simple 0x51, .get (k+1), .c64 (-9223372036854775808), .simple 0x51,
          .simple 0x71]
        [.get (k+2), .get k, .simple 0x7f, .get (k+1), .simple 0x52]]) ⟨ls, st, d, h⟩
      (.next ⟨ls, word (.b (faults .mul x y)) :: st, d, h⟩) := by
  refine (nearZeroRun hx).chain (flagBlock _ _ ?_)
  cases b : zeroOrMinusOne x with
  | true =>
    simp only [↓reduceIte]
    run_block [hx, hy, flag, faults, b, big, lowest, Bool.false_eq_true, ↓reduceIte,
      Bool.and_eq_true, beq_iff_eq, bothFlags]
    rfl
  | false =>
    have n := mt (isZeroOrMinusOne x).mpr (by rw [b]; exact Bool.false_ne_true)
    simp only [Bool.false_eq_true, ↓reduceIte]
    refine (divideAt (quotient := true) (fun _ => rfl) hz hx
      fun t => n (t.imp_right And.right)).chain (b := [.get (k+1), .simple 0x52]) ?_
    run_block [hy, flag, faults, b, big, Bool.false_eq_true, ↓reduceIte, bne_iff_ne]

variable {slots : Slots} {Γ : Context} {ρ : Env} {s : State}

/-- After a run of the test, the import decides the outcome in either arm. -/
private theorem hostIfBlock {k : Nat} {op : ArithOp} {other : List Op} {x y : BitVec 64}
    (frame : Frame slots Γ ρ s) (hx : s.locals[k]? = some (.i64 x))
    (hy : s.locals[k+1]? = some (.i64 y))
    (inline : faults op x y = false → Runs m other {s with stack := []}
      (.next {s with stack := [.i64 (value op x y)]})) :
    Gives m (hostIf k op other) {s with stack := word (.b (faults op x y)) :: s.stack}
      (Post slots Γ ρ s .int) (arith op x.toInt y.toInt) := by
  refine selectHere (ty := .int) _ ?_
  cases b : faults op x y with
  | true =>
    have gets : Runs m [.get k, .get (k+1)] {s with stack := []}
        (.next {s with stack := [word (.i y.toInt), word (.i x.toInt)]}) := by
      rw [wordOf, wordOf]
      run_block [hx, hy]
    exact .after gets (fromPush (s := {s with stack := []}) frame
      (Bridge.binary m {s with stack := []} op _ _ (inRange x) (inRange y)))
  | false =>
    have result : arith op x.toInt y.toInt = .ok (.i (value op x y).toInt) := by
      unfold arith
      rw [checked, b]
      rfl
    rw [result]
    exact .done (inline b) ⟨inRange _, by rw [wordOf], rfl, frame⟩

theorem negateBlock {k : Nat} (x : Int) (hx : fits x) (frame : Frame slots Γ ρ s)
    (room : Scratch slots Γ k) :
    Gives m (negateCode k) {s with stack := word (.i x) :: s.stack}
      (Post slots Γ ρ s .int) (negate x) := by
  obtain ⟨slot, fresh⟩ := room k (Nat.le_refl _) (by omega)
  obtain ⟨old, at_⟩ := frame.lane slot
  let w := BitVec.ofInt 64 x
  have back : w.toInt = x := signedWord hx
  let t : State := {s with locals := s.locals.set k (.i64 w)}
  have ht : Frame slots Γ ρ t := frame.write w slot fresh s.stack
  have read : t.locals[k]? = some (.i64 w) := written _ at_
  refine .after (negateRun at_) ?_
  suffices g : Gives m [.branch (some 126) [.get k, .call 5] [.c64 0, .get k, .simple 0x7d]]
      {t with stack := word (.b (w == BitVec.intMin 64)) :: t.stack}
      (Post slots Γ ρ t .int) (negate x) from g
  refine selectHere (ty := .int) _ ?_
  cases b : w == BitVec.intMin 64 with
  | true =>
    have gets : Runs m [.get k] {t with stack := []}
        (.next {t with stack := [word (.i x)]}) := by
      run_block [read]
      rfl
    exact .after gets (fromPush (s := {t with stack := []}) ht (Bridge.unary m {t with stack := []} _ hx))
  | false =>
    have result : negate x = .ok (.i (0#64 - w).toInt) := by
      have u := imported_unary w
      rw [CoreBytes.Inline.unary, b, back] at u
      unfold negate
      rw [← Option.some.inj u]
      rfl
    rw [result]
    refine .done (t := {t with stack := [.i64 (0#64 - w)]}) ?_
      ⟨inRange _, by rw [wordOf], rfl, ht⟩
    simp only [Bool.false_eq_true, ↓reduceIte]
    run_block [read]
    rfl

theorem binaryBlock {k : Nat} (op : ArithOp) (a b : Int) (ha : fits a) (hb : fits b)
    (frame : Frame slots Γ ρ s) (room : Scratch slots Γ k) :
    Gives m (binaryCode k op) {s with stack := word (.i b) :: word (.i a) :: s.stack}
      (Post slots Γ ρ s .int) (arith op a b) := by
  obtain ⟨slot0, fresh0⟩ := room k (Nat.le_refl _) (by omega)
  obtain ⟨slot1, fresh1⟩ := room (k+1) (by omega) (by omega)
  obtain ⟨slot2, fresh2⟩ := room (k+2) (by omega) (by omega)
  obtain ⟨_, at0⟩ := frame.lane slot0
  obtain ⟨_, at1⟩ := frame.lane slot1
  obtain ⟨old, at2⟩ := frame.lane slot2
  let x := BitVec.ofInt 64 a
  let y := BitVec.ofInt 64 b
  have ex : x.toInt = a := signedWord ha
  have ey : y.toInt = b := signedWord hb
  let t : State := {s with locals := (s.locals.set (k+1) (.i64 y)).set k (.i64 x)}
  have ht : Frame slots Γ ρ t :=
    (frame.write y slot1 fresh1 s.stack).write x slot0 fresh0 s.stack
  have hx : t.locals[k]? = some (.i64 x) := written _ (kept _ at0 (by omega))
  have hy : t.locals[k+1]? = some (.i64 y) := kept _ (written _ at1) (by omega)
  have hz : t.locals[k+2]? = some (.i64 old) := kept _ (kept _ at2 (by omega)) (by omega)
  have save : Runs m [.setLocal (k+1), .setLocal k]
      {s with stack := word (.i b) :: word (.i a) :: s.stack} (.next t) := by
    have at0' : (s.locals.set (k+1) (.i64 y))[k]? = some (.i64 _) := kept _ at0 (by omega)
    run_block [word, at0', at1, laneOf, guard, ↓reduceIte, t, x, y]
  refine .after save ?_
  rw [← ex, ← ey]
  -- The stored result leaves both operands in place.
  let u (z : BitVec 64) : State := {t with locals := t.locals.set (k+2) (.i64 z)}
  have hu (z) : Frame slots Γ ρ (u z) := ht.write z slot2 fresh2 s.stack
  have ux (z) : (u z).locals[k]? = some (.i64 x) := kept _ hx (by omega)
  have uy (z) : (u z).locals[k+1]? = some (.i64 y) := kept _ hy (by omega)
  have uz (z) : (u z).locals[k+2]? = some (.i64 z) := written _ hz
  have fetch (z) : Runs m [.get (k+2)] {u z with stack := []}
      (.next {u z with stack := [.i64 z]}) := by
    run_block [uz]
  have sound (safe : faults .div x y = false) :
      ¬(y = 0#64 ∨ (x = BitVec.intMin 64 ∧ y = -1#64)) :=
    mt (divTest x y).mpr (by change ¬faults .div x y = true; rw [safe]; exact Bool.false_ne_true)
  cases op with
  | add =>
    refine .after (storeRun hx hy hz fun _ => rfl) (.after (signRun (ux _) (uz _) (uy _) (uz _)) ?_)
    exact hostIfBlock (hu (x + y)) (ux _) (uy _) fun _ => fetch _
  | sub =>
    refine .after (storeRun hx hy hz fun _ => rfl) (.after (signRun (ux _) (uy _) (ux _) (uz _)) ?_)
    exact hostIfBlock (hu (x - y)) (ux _) (uy _) fun _ => fetch _
  | mul =>
    refine .after (storeRun hx hy hz fun _ => rfl) (.after (smallRun (ux _) (uy _)) ?_)
    refine selectHere (s := u (x * y)) (ty := .int) _ ?_
    cases c : small x y with
    | true =>
      have none : faults .mul x y = false := by simp only [faults, c, ↓reduceIte]
      have result : arith .mul x.toInt y.toInt = .ok (.i (x * y).toInt) := by
        unfold arith
        rw [checked, none]
        rfl
      rw [result]
      exact .done (fetch _) ⟨inRange _, by rw [wordOf], rfl, hu _⟩
    | false =>
      refine .after (backRun (ux _) (uy _) (uz _) c) ?_
      exact hostIfBlock (s := {u (x * y) with stack := []}) (hu (x * y)) (ux _) (uy _)
        fun _ => fetch _
  | div =>
    exact .after (divideRun hx hy) (hostIfBlock ht hx hy fun safe =>
      divideAt (quotient := true) (fun _ => rfl) hx hy (sound safe))
  | mod =>
    exact .after (divideRun hx hy) (hostIfBlock ht hx hy fun safe =>
      divideAt (quotient := false) (fun _ => rfl) hx hy (sound safe))

#print axioms negateBlock
#print axioms binaryBlock
end Bridge
