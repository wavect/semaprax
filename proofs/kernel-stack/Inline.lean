/- Append after Wire, Kernel0, wasm-arithmetic/Host and core/Numeric. The
   compiler computes `i64` arithmetic inline and calls the host import only when
   its test finds a fault (`src/wasm/checked_i64.rs`). This file states each
   test and each result over 64-bit words, and proves that the pair agrees with
   the import for all operands. -/
namespace CoreBytes.Inline
open Kernel0 (ArithOp)

/-- `x + 1 <= 1`, unsigned. -/
def zeroOrMinusOne (x : BitVec 64) : Bool := (x + 1#64).ule 1#64

/-- Both operands fit in 32 signed bits. -/
def small (x y : BitVec 64) : Bool :=
  ((x + 0x80000000#64) ||| (y + 0x80000000#64)) >>> 32 == 0#64

/-- The inline test. The compiler calls the import exactly when it holds. -/
def faults : ArithOp → BitVec 64 → BitVec 64 → Bool
  | .add, x, y => ((x ^^^ (x + y)) &&& (y ^^^ (x + y))).slt 0#64
  | .sub, x, y => ((x ^^^ y) &&& (x ^^^ (x - y))).slt 0#64
  | .mul, x, y =>
    if small x y then false
    else if zeroOrMinusOne x then x == -1#64 && y == BitVec.intMin 64
    else (x * y).sdiv x != y
  | .div, x, y | .mod, x, y =>
    if zeroOrMinusOne y then y == 0#64 || x == BitVec.intMin 64 else false

/-- The inline result when the test does not hold. -/
def value : ArithOp → BitVec 64 → BitVec 64 → BitVec 64
  | .add, x, y => x + y
  | .sub, x, y => x - y
  | .mul, x, y => x * y
  | .div, x, y => x.sdiv y
  | .mod, x, y => x.srem y

private theorem low (x : BitVec 64) : -9223372036854775808 ≤ x.toInt := BitVec.le_toInt x
private theorem high (x : BitVec 64) : x.toInt < 9223372036854775808 := BitVec.toInt_lt
private theorem minimum : (BitVec.intMin 64).toInt = -9223372036854775808 := by decide
private theorem minusOne : (-1#64 : BitVec 64).toInt = -1 := by decide
private theorem power : (2 : Int) ^ (64 - 1) = 9223372036854775808 := by decide

private theorem isMinimum (x : BitVec 64) :
    x = BitVec.intMin 64 ↔ x.toInt = -9223372036854775808 := by
  rw [← BitVec.toInt_inj, minimum]

private theorem isMinusOne (x : BitVec 64) : x = -1#64 ↔ x.toInt = -1 := by
  rw [← BitVec.toInt_inj, minusOne]

private theorem isZero (x : BitVec 64) : x = 0#64 ↔ x.toInt = 0 := by
  rw [← BitVec.toInt_inj, BitVec.toInt_zero]

private theorem isZeroOrMinusOne (x : BitVec 64) :
    zeroOrMinusOne x = true ↔ x = 0#64 ∨ x = -1#64 := by
  unfold zeroOrMinusOne
  rw [BitVec.ule_iff_toNat_le, ← BitVec.toNat_inj, ← BitVec.toNat_inj, BitVec.toNat_add]
  have h := x.isLt
  generalize x.toNat = n at *
  change (n + 1) % 18446744073709551616 ≤ 1 ↔ (n = 0 ∨ n = 18446744073709551615)
  change n < 18446744073709551616 at h
  omega

private theorem addTest (x y : BitVec 64) : faults .add x y = BitVec.saddOverflow x y := by
  rw [BitVec.saddOverflow_eq]
  simp only [faults, BitVec.slt_zero_eq_msb, BitVec.msb_and, BitVec.msb_xor]
  cases x.msb <;> cases y.msb <;> cases (x + y).msb <;> rfl

private theorem subTest (x y : BitVec 64) : faults .sub x y = BitVec.ssubOverflow x y := by
  rw [BitVec.ssubOverflow_eq]
  simp only [faults, BitVec.slt_zero_eq_msb, BitVec.msb_and, BitVec.msb_xor]
  cases x.msb <;> cases y.msb <;> cases (x - y).msb <;> rfl

private theorem narrow {x : BitVec 64} (h : (x + 0x80000000#64) >>> 32 = 0#64) :
    -2147483648 ≤ x.toInt ∧ x.toInt < 2147483648 := by
  have n := congrArg BitVec.toNat h
  rw [BitVec.toNat_ushiftRight, Nat.shiftRight_eq_div_pow, BitVec.toNat_add] at n
  have b := x.isLt
  rw [BitVec.toInt_eq_toNat_cond]
  generalize x.toNat = k at *
  change (k + 2147483648) % 18446744073709551616 / 4294967296 = 0 at n
  change k < 18446744073709551616 at b
  change -2147483648 ≤
      (if 2 * k < 18446744073709551616 then (k : Int) else (k : Int) - 18446744073709551616) ∧
    (if 2 * k < 18446744073709551616 then (k : Int) else (k : Int) - 18446744073709551616) <
      2147483648
  split <;> omega

private theorem bounded {a b : Int} (ha : -2147483648 ≤ a ∧ a < 2147483648)
    (hb : -2147483648 ≤ b ∧ b < 2147483648) :
    ¬(a * b ≥ 9223372036854775808 ∨ a * b < -9223372036854775808) := by
  have l : a.natAbs ≤ 2147483648 := by omega
  have r : b.natAbs ≤ 2147483648 := by omega
  have m := Nat.mul_le_mul l r
  rw [← Int.natAbs_mul] at m
  generalize a * b = p at *
  omega

private theorem wraps (x y : BitVec 64) : BitVec.smulOverflow x y = true ↔
    (x.toInt * y.toInt ≥ 9223372036854775808 ∨ x.toInt * y.toInt < -9223372036854775808) := by
  simp only [BitVec.smulOverflow, power, Bool.or_eq_true, decide_eq_true_eq]

private theorem smallProduct {x y : BitVec 64} (h : small x y = true) :
    BitVec.smulOverflow x y = false := by
  rw [small, beq_iff_eq, BitVec.ushiftRight_or_distrib, BitVec.or_eq_zero_iff] at h
  exact Bool.eq_false_iff.mpr fun o => bounded (narrow h.1) (narrow h.2) ((wraps x y).mp o)

private theorem divided {p r x y t k : Int} (back : x * y + t = r) (exact : p = x * y)
    (wrap : p - r = 18446744073709551616 * k) (rem : t.natAbs < x.natAbs)
    (lx : -9223372036854775808 ≤ x) (hx : x < 9223372036854775808)
    (lr : -9223372036854775808 ≤ r) (hr : r < 9223372036854775808)
    (over : p ≥ 9223372036854775808 ∨ p < -9223372036854775808) : False := by
  rw [← exact] at back
  clear exact
  omega

/-- Dividing the wrapped product by a factor other than 0 and -1 returns the
    other factor exactly when the product did not wrap. -/
private theorem divideBack {x y : BitVec 64} (zero : x ≠ 0#64) (one : x ≠ -1#64) :
    ((x * y).sdiv x != y) = BitVec.smulOverflow x y := by
  have nz : x.toInt ≠ 0 := fun h => zero ((isZero x).mpr h)
  have q := BitVec.toInt_sdiv_of_ne_or_ne (x * y) x (.inr one)
  cases over : BitVec.smulOverflow x y with
  | false =>
    have p := BitVec.toInt_mul_of_not_smulOverflow (x := x) (y := y)
      (by rw [over]; exact Bool.false_ne_true)
    rw [p, Int.mul_tdiv_cancel_left _ nz] at q
    rw [BitVec.eq_of_toInt_eq q]
    exact bne_self_eq_false y
  | true =>
    rw [bne_iff_ne]
    intro same
    rw [same] at q
    have back := Int.mul_tdiv_add_tmod (x * y).toInt x.toInt
    rw [← q] at back
    have wrap : ((2 ^ 64 : Nat) : Int) ∣ x.toInt * y.toInt - (x * y).toInt := by
      rw [BitVec.toInt_mul]
      exact Int.dvd_self_sub_bmod
    obtain ⟨k, hk⟩ := wrap
    have rem := Nat.mod_lt (x * y).toInt.natAbs (Int.natAbs_pos.mpr nz)
    rw [← Int.natAbs_tmod] at rem
    exact divided back rfl hk rem (low x) (high x) (low (x * y)) (high (x * y)) ((wraps x y).mp over)

private theorem special {x y : BitVec 64} (h : x = 0#64 ∨ x = -1#64) :
    (x == -1#64 && y == BitVec.intMin 64) = BitVec.smulOverflow x y := by
  rw [Bool.eq_iff_iff, wraps, Bool.and_eq_true, beq_iff_eq, beq_iff_eq, isMinusOne, isMinimum]
  have l := low y
  have u := high y
  rcases h with h | h
  · rw [(isZero x).mp h, Int.zero_mul]
    omega
  · rw [(isMinusOne x).mp h]
    omega

private theorem mulTest (x y : BitVec 64) : faults .mul x y = BitVec.smulOverflow x y := by
  change (if small x y then false
    else if zeroOrMinusOne x then x == -1#64 && y == BitVec.intMin 64
    else (x * y).sdiv x != y) = _
  cases a : small x y with
  | true => exact (smallProduct a).symm
  | false =>
    cases b : zeroOrMinusOne x with
    | true => exact special ((isZeroOrMinusOne x).mp b)
    | false =>
      have n := mt (isZeroOrMinusOne x).mpr (by rw [b]; exact Bool.false_ne_true)
      exact divideBack (fun h => n (.inl h)) (fun h => n (.inr h))

private theorem overflow {p : Bool} {v w : Int} {c : Nat}
    (test : p = (decide (v ≥ 2 ^ (64 - 1)) || decide (v < -2 ^ (64 - 1))))
    (same : p = false → w = v) :
    CheckedArith.checked v c = if p then .error c else .ok w := by
  rw [power] at test
  unfold CheckedArith.checked
  change (if v < -9223372036854775808 ∨ v > 9223372036854775807 then _ else _) = _
  cases p with
  | false =>
    have t := Bool.or_eq_false_iff.mp test.symm
    have a := of_decide_eq_false t.1
    have b := of_decide_eq_false t.2
    rw [ite_eq_right (by omega), same rfl]
    rfl
  | true =>
    have t : v ≥ 9223372036854775808 ∨ v < -9223372036854775808 := by
      have h := test.symm
      rwa [Bool.or_eq_true, decide_eq_true_eq, decide_eq_true_eq] at h
    rw [ite_eq_left (by omega)]
    rfl

/-- The arithmetic code of a fault, as the import reports it. -/
def code : ArithOp → BitVec 64 → Nat
  | .add, _ => 1
  | .sub, _ => 2
  | .mul, _ => 3
  | .div, y => if y = 0#64 then 4 else 5
  | .mod, y => if y = 0#64 then 6 else 7

/-- Only a zero divisor, and minimum by -1, fail. -/
private theorem divTest (x y : BitVec 64) :
    (if zeroOrMinusOne y then y == 0#64 || x == BitVec.intMin 64 else false) = true ↔
      y = 0#64 ∨ (x = BitVec.intMin 64 ∧ y = -1#64) := by
  cases b : zeroOrMinusOne y with
  | true =>
    have s := (isZeroOrMinusOne y).mp b
    change (y == 0#64 || x == BitVec.intMin 64) = true ↔ _
    rw [Bool.or_eq_true, beq_iff_eq, beq_iff_eq]
    constructor
    · rintro (z | m)
      · exact .inl z
      · exact s.imp_right fun o => ⟨m, o⟩
    · exact Or.imp_right And.left
  | false =>
    have n := mt (isZeroOrMinusOne y).mpr (by rw [b]; exact Bool.false_ne_true)
    exact ⟨fun h => absurd h Bool.false_ne_true,
      fun h => absurd (h.imp_right And.right) n⟩

private theorem dividing {e : BitVec 64 → BitVec 64 → Int} {x y : BitVec 64} {r : Int} {a b : Nat}
    (same : ¬(x = BitVec.intMin 64 ∧ y = -1#64) → r = e x y) :
    (if y.toInt = 0 then Except.error a
      else if x.toInt = Kernel0.i64Min ∧ y.toInt = -1 then .error b else .ok r) =
    if (if zeroOrMinusOne y then y == 0#64 || x == BitVec.intMin 64 else false) then
      .error (if y = 0#64 then a else b) else .ok (e x y) := by
  change (if y.toInt = 0 then Except.error a
    else if x.toInt = -9223372036854775808 ∧ y.toInt = -1 then .error b else .ok r) = _
  simp only [← isMinimum, ← isMinusOne, ← isZero]
  by_cases z : y = 0#64
  · rw [ite_eq_left z, ite_eq_left ((divTest x y).mpr (.inl z)), ite_eq_left z]
  rw [ite_eq_right z]
  by_cases m : x = BitVec.intMin 64 ∧ y = -1#64
  · rw [ite_eq_left m, ite_eq_left ((divTest x y).mpr (.inr m)), ite_eq_right z]
  · rw [ite_eq_right m, ite_eq_right (mt (divTest x y).mp (by exact fun h => h.elim z m)), same m]

/-- For all operands, the import fails with the listed code when the test holds
    and otherwise returns the inline result. -/
theorem checked (op : ArithOp) (x y : BitVec 64) :
    CheckedArith.binary op x.toInt y.toInt =
      if faults op x y then .error (code op y) else .ok (value op x y).toInt := by
  cases op with
  | add =>
    exact overflow (addTest x y) fun h => BitVec.toInt_add_of_not_saddOverflow
      (by rw [← addTest, h]; exact Bool.false_ne_true)
  | sub =>
    exact overflow (subTest x y) fun h => BitVec.toInt_sub_of_not_ssubOverflow
      (by rw [← subTest, h]; exact Bool.false_ne_true)
  | mul =>
    exact overflow (mulTest x y) fun h => BitVec.toInt_mul_of_not_smulOverflow
      (by rw [← mulTest, h]; exact Bool.false_ne_true)
  | div =>
    refine dividing (e := fun x y => (x.sdiv y).toInt) fun m => ?_
    rw [CheckedArith.quotient_eq]
    refine (BitVec.toInt_sdiv_of_ne_or_ne x y ?_).symm
    by_cases h : x = BitVec.intMin 64
    · exact .inr fun o => m ⟨h, o⟩
    · exact .inl h
  | mod =>
    refine dividing (e := fun x y => (x.srem y).toInt) fun _ => ?_
    rw [CheckedArith.remainder_eq]
    exact (BitVec.toInt_srem x y).symm

/-- The same statement about the import of `core/Machine.lean`. -/
theorem binary (op : ArithOp) (x y : BitVec 64) :
    imported (binarySlot op) [x, y] =
      some (if faults op x y then .error (code op y) else .ok (value op x y)) := by
  have dispatch : imported (binarySlot op) [x, y] =
      some ((CheckedArith.binary op x.toInt y.toInt).map (BitVec.ofInt 64)) := by
    cases op <;> rfl
  rw [dispatch, checked]
  split
  · rfl
  · exact congrArg (fun v => some (Except.ok v)) BitVec.ofInt_toInt

/-- Negation: the test is `x = minimum`, the result `0 - x`. -/
theorem unary (x : BitVec 64) :
    imported 5 [x] =
      some (if x == BitVec.intMin 64 then .error 8 else .ok (0#64 - x)) := by
  change some ((if -x.toInt < -9223372036854775808 ∨ -x.toInt > 9223372036854775807
    then Except.error 8 else .ok (-x.toInt)).map (BitVec.ofInt 64)) = _
  have l := low x
  by_cases h : x = BitVec.intMin 64
  · have m := (isMinimum x).mp h
    rw [ite_eq_left (by omega), ite_eq_left (beq_iff_eq.mpr h)]
    rfl
  · have m := mt (isMinimum x).mpr h
    have u := high x
    rw [ite_eq_right (by omega), ite_eq_right (mt beq_iff_eq.mp h), BitVec.zero_sub,
      ← BitVec.toInt_neg_of_ne_intMin h]
    exact congrArg (fun v => some (Except.ok v)) BitVec.ofInt_toInt

example : faults .add (BitVec.ofInt 64 9223372036854775807) 1#64 = true := by decide
example : faults .mul (BitVec.ofInt 64 (-1)) (BitVec.intMin 64) = true := by decide
example : faults .mul (BitVec.intMin 64) 1#64 = false := by decide
example : faults .mul 4294967296#64 4294967296#64 = true := by decide
example : faults .mod (BitVec.intMin 64) (BitVec.ofInt 64 (-1)) = true := by decide

#print axioms binary
#print axioms unary
end CoreBytes.Inline
