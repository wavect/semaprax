/- Scalar instructions preserve the caller below their operands. Checked
   import faults stop at the precise arithmetic code and leave a final
   non-returning event. -/
namespace Bridge
open Kernel0 KernelStack CoreBytes

private theorem signed {x : Int} (h : fits x) : (BitVec.ofInt 64 x).toInt = x :=
  BitVec.toInt_ofInt_eq_self (by decide : 0 < 64) h.1 (Int.lt_of_le_sub_one h.2)

private theorem pushStep {m : Image} {s start : State} {op : Op} {ty : Ty} {v : Val}
    (valid : Good ty v)
    (action : ∀ run, step m run start op =
      some (.next {s with stack := word v :: s.stack})) :
    Gives m [op] start (Pushed s ty) (.ok v) := by
  refine .done (t := {s with stack := word v :: s.stack}) ?_ ⟨valid, rfl, rfl, rfl⟩
  refine ⟨1, ?_⟩
  rintro (_|n) h
  · omega
  exact action (execute m n)

theorem pushI (m : Image) (s : State) (x : Int) (hx : fits x) :
    Gives m [.c64 x] s (Pushed s .int) (.ok (.i x)) :=
  pushStep hx (fun _ => rfl)

theorem pushB (m : Image) (s : State) (x : Bool) :
    Gives m [.c32 (if x then 1 else 0)] s (Pushed s .bool) (.ok (.b x)) := by
  refine pushStep ?_ ?_
  · exact trivial
  intro run
  cases x <;> rfl

theorem invert (m : Image) (s : State) (x : Bool) :
    Gives m [.simple 69] {s with stack := word (.b x) :: s.stack}
      (Pushed s .bool) (.ok (.b (!x))) := by
  refine pushStep ?_ ?_
  · exact trivial
  intro run
  cases x <;> rfl

theorem compareB (m : Image) (s : State) (op : CmpOp) (x y : Bool) (hop : BoolEquality op) :
    Gives m [.simple (cmpByte .bool op)] {s with stack := word (.b y) :: word (.b x) :: s.stack}
      (Pushed s .bool) (.ok (.b (evalBoolCmp op x y))) := by
  refine pushStep ?_ ?_
  · exact trivial
  intro run
  cases op <;> try contradiction
  all_goals cases x <;> cases y <;> rfl

theorem compareI (m : Image) (s : State) (op : CmpOp) (x y : Int) (hx : fits x) (hy : fits y) :
    Gives m [.simple (cmpByte .int op)] {s with stack := word (.i y) :: word (.i x) :: s.stack}
      (Pushed s .bool) (.ok (.b (evalCmp op x y))) := by
  refine pushStep ?_ ?_
  · exact trivial
  intro run
  have eq : BitVec.ofInt 64 x = BitVec.ofInt 64 y ↔ x = y := by
    constructor
    · intro h
      rw [← signed hx, ← signed hy, h]
    · intro h
      rw [h]
  cases op <;> simp [step, scalar, word, cmpByte, numeric, signed hx, signed hy, eq, evalCmp, ne_eq]

-- Factor both arities through the same event, range and exception proof.
private def effect (s : State) (slot : Nat) (args : List Int) (r : Except Nat Int) :
    Option Flow :=
  let encoded := r.map (BitVec.ofInt 64)
  let event : Event := ⟨slot, args, encoded.toOption.map BitVec.toInt⟩
  let next := {s with history := event :: s.history}
  match encoded with
  | .ok value => some (.next {next with stack := .i64 value :: s.stack})
  | .error c => some (.stop (finish next (.arithmetic c)))

private theorem checkedStep {m : Image} {s start : State} {slot : Nat} {args : List Int}
    {r : Except Nat Int}
    (valid : ∀ {v}, r = .ok v → fits v)
    (action : ∀ run, step m run start (.call slot) = effect s slot args r) :
    Gives m [.call slot] start (Pushed s .int) (r.map Val.i) := by
  cases r with
  | ok v =>
    let event : Event := ⟨slot, args, some (BitVec.ofInt 64 v).toInt⟩
    let t := {s with stack := word (.i v) :: s.stack, history := event :: s.history}
    refine .done (t := t) ?_ ⟨valid rfl, rfl, rfl, rfl⟩
    refine ⟨1, ?_⟩
    rintro (_|n) h
    · omega
    exact action (execute m n)
  | error c =>
    let o : Observation := ⟨.arithmetic c, s.depth.toNat, (⟨slot, args, none⟩ :: s.history).reverse⟩
    refine .fail (o := o) ?_ rfl
    refine ⟨1, ?_⟩
    rintro (_|n) h
    · omega
    exact action (execute m n)

theorem binary (m : Image) (s : State) (op : ArithOp) (x y : Int) (hx : fits x) (hy : fits y) :
    Gives m [.call (binarySlot op)] {s with stack := word (.i y) :: word (.i x) :: s.stack}
      (Pushed s .int) (arith op x y) := by
  refine checkedStep (args := [x, y]) (r := CheckedArith.binary op x y)
    (CheckedArith.binary_range op x y hx hy) ?_
  intro run
  let a := (BitVec.ofInt 64 x).toInt
  let b := (BitVec.ofInt 64 y).toInt
  have act : step m run {s with stack := word (.i y) :: word (.i x) :: s.stack}
      (.call (binarySlot op)) = effect s (binarySlot op) [a, b] (CheckedArith.binary op a b) := by
    cases op <;> rfl
  simpa only [a, b, signed hx, signed hy] using act

theorem unary (m : Image) (s : State) (x : Int) (hx : fits x) :
    Gives m [.call 5] {s with stack := word (.i x) :: s.stack}
      (Pushed s .int) (negate x) := by
  refine checkedStep (args := [x]) (r := CheckedArith.unary x) (CheckedArith.unary_range x hx) ?_
  intro run
  let a := (BitVec.ofInt 64 x).toInt
  have act : step m run {s with stack := word (.i x) :: s.stack} (.call 5) =
      effect s 5 [a] (CheckedArith.unary a) := by rfl
  simpa only [a, signed hx] using act

end Bridge
