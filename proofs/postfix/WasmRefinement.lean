import ProductionWasm

/- Refinement for every admitted scalar instruction stream. The decoder
   gets the body as a byte list. Source operations are used only as witnesses. -/
namespace ProductionWasm

def wellScoped (start : Nat) (ops : List Op) : Bool :=
  (ops.zipIdx start).all fun (op,i) => valid i op

def chunks (start : Nat) (ops : List Op) : List Nat :=
  ((ops.zipIdx start).map fun (op,i) => inst i op).flatten

def ending (n : Nat) : List Nat := [32,n,33,0] ++ leave ++ [32,0,11]

def spare : Op → Nat
  | .lit _ => 2
  | _ => 0

-- A literal costs two instructions. All other operations cost four.
-- The tail is arbitrary and the operand stack is empty at each binding.
theorem one (op : Op) (xs : List Int) (tail : List Nat) (decls fuel : Nat)
    (ok : valid xs.length op = true) (room : xs.length+1 < decls) :
    interpret (fuel+4) decls xs [] (inst xs.length op ++ tail) =
      if fits (value xs op) then
        interpret (fuel+spare op) decls (xs ++ [value xs op]) [] tail
      else none := by
  cases op with
  | lit n =>
    have digit : n ≤ 9 := by simp [valid] at ok; omega
    have safe : fits (n : Int) = true := by simp [fits]; omega
    simp [inst, interpret, digit, room, value, safe, spare]
  | neg a =>
    have ha : a+1 ≤ xs.length := by simp [valid] at ok; omega
    simp [inst, interpret, room, value, spare, ha]
  | add a b | sub a b | mul a b =>
    simp [valid] at ok
    have ha : a+1 ≤ xs.length := ok.1
    have hb : b+1 ≤ xs.length := ok.2
    simp [inst, interpret, room, value, spare, ha, hb]

theorem sequence (ops : List Op) (xs : List Int) (decls fuel : Nat)
    (ok : wellScoped xs.length ops = true) (size : decls = xs.length + ops.length + 1)
    (nonempty : 1 < decls) (enough : 4 * ops.length < fuel) :
    interpret fuel decls xs [] (chunks xs.length ops ++ ending (decls-1)) =
      run xs ops := by
  induction ops generalizing xs fuel with
  | nil =>
    simp only [List.length_nil, Nat.add_zero] at size
    subst decls
    have pos : 0 < xs.length := by omega
    cases fuel with
    | zero => omega
    | succ k => simp [chunks, ending, interpret, pos, run]
  | cons op ops ih =>
    simp only [List.length_cons] at size enough
    have head : valid xs.length op = true ∧ wellScoped (xs.length+1) ops = true := by
      simpa only [wellScoped, List.zipIdx_cons, List.all_cons, Bool.and_eq_true] using ok
    have split : chunks xs.length (op :: ops) =
        inst xs.length op ++ chunks (xs.length+1) ops := rfl
    obtain ⟨k, rfl⟩ : ∃ k, fuel = k+4 := ⟨fuel-4, by omega⟩
    rw [split, List.append_assoc, one _ _ _ _ _ head.1 (by omega), run]
    split
    · have step := ih (xs ++ [value xs op]) (k+spare op)
        (by simpa using head.2) (by simp; omega) (by omega)
      simpa using step
    · rfl

def preamble (decls : Nat) : List Nat :=
  (List.replicate decls [1,126]).flatten ++ enter

theorem encoded (ops : List Op) (short : ops.length ≤ 31)
    (pos : 0 < ops.length) (ok : wellScoped 0 ops = true) :
    machine (encode ops) = run [] ops := by
  have layout : encode ops = (ops.length+1) ::
      (preamble (ops.length+1) ++ (chunks 0 ops ++ ending ops.length)) := by
    simp only [encode, preamble, chunks, ending, List.append_assoc, List.nil_append, List.cons_append]
  rw [layout, machine]
  have low : 1 < ops.length+1 := by omega
  have high : ops.length+1 ≤ 32 := by omega
  unfold preamble
  simp only [gt_iff_lt, low, high, decide_true, Bool.true_and, ite_true,
    List.take_left, List.drop_left, beq_self_eq_true]
  exact sequence ops [] (ops.length+1) 256 ok (by simp) low (by omega)

-- Equality with none includes arithmetic overflow, provided the imports
-- implement the checked signed arithmetic in the model.
theorem translated (ops : List Op) (source bytes : List Nat)
    (input : render ops = source) (output : encode ops = bytes)
    (short : ops.length ≤ 31) (pos : 0 < ops.length) (ok : wellScoped 0 ops = true) :
    machine bytes = meaning source ops input := by
  rw [← output, encoded ops short pos ok]
  unfold wellScoped at ok
  simp [meaning, ok, short, pos]

-- A shared operand can overflow even with a short, well-scoped sequence.
-- The resulting failure must occur before the final literal is published.
def overflow : List Op :=
  [.lit 9, .mul 0 0, .mul 1 1, .mul 2 2, .mul 3 3, .mul 4 4, .lit 0]

theorem stickyFailure : machine (encode overflow) = none := by
  rw [encoded overflow (by decide) (by decide) (by decide)]
  decide +kernel

theorem badReference : wellScoped 0 [.lit 1, .neg 1] = false := by decide

#print axioms stickyFailure
#print axioms badReference
#print axioms one
#print axioms sequence
#print axioms encoded
#print axioms translated
end ProductionWasm
