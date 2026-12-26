import RangeStatus
import RangeSigned
import RangeUnsigned

namespace RangeWords
open RangeExpression RangeStatus

abbrev signed : Span := (-(2^63), 2^63-1)
abbrev unsigned : Span := (0, 2^64-1)

def signedWord (op : Op) (x y : Int) : Int :=
  (RangeSigned.applyOp op (BitVec.ofInt 64 x) (BitVec.ofInt 64 y)).toInt

def unsignedWord (op : Op) (x y : Int) : Int :=
  (RangeUnsigned.applyOp op (BitVec.ofNat 64 x.toNat) (BitVec.ofNat 64 y.toNat)).toNat

private theorem signed_round {x : Int} (h : inside signed x) :
    (BitVec.ofInt 64 x).toInt = x := by
  apply BitVec.toInt_ofInt_eq_self (by decide) h.1
  change x < 2^63
  have hh : x ≤ 2^63-1 := h.2
  omega

private theorem unsigned_round {x : Int} (h : inside unsigned x) :
    ((BitVec.ofNat 64 x.toNat).toNat : Int) = x := by
  have lo : 0 ≤ x := h.1
  have hi : x ≤ 2^64-1 := h.2
  rw [BitVec.toNat_ofNat, Nat.mod_eq_of_lt (by omega)]
  omega

theorem signed_correct : Faithful signed signedWord := by
  intro op x y hx hy valid fit
  have word := RangeSigned.word op (BitVec.ofInt 64 x) (BitVec.ofInt 64 y)
  rw [signed_round hx, signed_round hy] at word
  exact word valid fit

theorem unsigned_correct : Faithful unsigned unsignedWord := by
  intro op x y hx hy _ fit
  have word := RangeUnsigned.word op (BitVec.ofNat 64 x.toNat) (BitVec.ofNat 64 y.toNat)
  rw [unsigned_round hx, unsigned_round hy] at word
  exact word fit

-- Lean's operations are total even for a divisor which would trap on
-- Wasm. Prove these cases unreachable at each elided division/remainder.
theorem no_trap {t a b : Span} {x y : Int} {op : Op} (ht : narrow t)
    (hx : inside a x) (hy : inside b y) (h : skip t a b op = true)
    (kind : op = .div ∨ op = .rem) :
    y ≠ 0 ∧ ¬(x = t.1 ∧ y = -1) := by
  have ok := (elision ht hx hy h).1
  rcases kind with rfl | rfl <;> simpa only [valid, decide_eq_true_eq] using ok

theorem signed_observation (e : Expr signed) :
    observe signedWord true e = observe signedWord false e :=
  same_trace_and_status (by decide) signed_correct e

theorem unsigned_observation (e : Expr unsigned) :
    observe unsignedWord true e = observe unsignedWord false e :=
  same_trace_and_status (by decide) unsigned_correct e

#print axioms signed_correct
#print axioms unsigned_correct
#print axioms no_trap
#print axioms signed_observation
#print axioms unsigned_observation
end RangeWords
