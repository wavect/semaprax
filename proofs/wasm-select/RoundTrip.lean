/- Append after Reachable.lean, WasmExpr.lean and Stack.lean. This proof
   concerns all trees of the scalar selector model, without a fixture bound. -/
namespace SelectorRoundTrip
open WasmSelect (Expr Op encode opcode evaluate)
open SelectorStack (Code lower parse)
open Reachable (W64 W32)

-- The decoder admits a single signed LEB byte for each nonnegative i64.
def encodable : Expr → Prop
  | .arg _ => True
  | .literal n => n < 64
  | .choose _ a b yes no =>
      encodable a ∧ encodable b ∧ encodable yes ∧ encodable no

def delimiter (stop : Option Nat) : Prop :=
  stop = none ∨ stop = some 0x05 ∨ stop = some 0x0b

private theorem cmp_step (test : Op) (stop : Option Nat) (hs : delimiter stop)
    (bytes rest : List Nat) (fuel : Nat) (k : Code)
    (h : parse fuel stop bytes = some (k, rest)) :
    parse (fuel+1) stop (opcode test :: bytes) = some (.cmp test k, rest) := by
  rcases hs with rfl | rfl | rfl <;> cases test <;>
    simp [opcode, parse, SelectorStack.op, h]

private theorem branch_step (stop : Option Nat) (hs : delimiter stop)
    (bytes tail after rest : List Nat) (fuel : Nat) (yes no k : Code)
    (hy : parse fuel (some 5) bytes = some (yes, tail))
    (hn : parse fuel (some 11) tail = some (no, after))
    (hk : parse fuel stop after = some (k, rest)) :
    parse (fuel+1) stop (4 :: 126 :: bytes) = some (.branch yes no k, rest) := by
  rcases hs with rfl | rfl | rfl <;> simp [parse, hy, hn, hk]

-- The suffix can have its own byte budget and continuation. The two sides of
-- a branch each start with the full remaining fuel, as the parser specifies.
theorem parse_prefix (e : Expr) (valid : encodable e) (stop : Option Nat)
    (hs : delimiter stop) (suffix rest : List Nat) (k : Code) (budget : Nat)
    (tail : ∀ f, budget < f → parse f stop suffix = some (k, rest))
    (fuel : Nat) (enough : budget + (encode e).length < fuel) :
    parse fuel stop (encode e ++ suffix) = some (lower e k, rest) := by
  induction e generalizing stop suffix rest k budget fuel with
  | arg second =>
    cases fuel with
    | zero => omega
    | succ f =>
      have ht := tail f (by cases second <;> simp [encode] at enough <;> omega)
      rcases hs with rfl | rfl | rfl <;> cases second <;>
        simp [encode, lower, parse, ht]
  | literal n =>
    change n < 64 at valid
    cases fuel with
    | zero => omega
    | succ f =>
      have ht := tail f (by simp [encode] at enough; omega)
      rcases hs with rfl | rfl | rfl <;>
        simp [encode, lower, parse, ht, Nat.not_le.mpr valid]
  | choose test a b yes no ha hb hy hn =>
    rcases valid with ⟨va, vb, vy, vn⟩
    simp only [encode, List.length_append, List.length_cons, List.length_nil] at enough
    simp only [encode, lower, List.append_assoc, List.cons_append, List.nil_append]
    let cost := budget + (encode yes).length + (encode no).length
    apply ha va stop hs _ rest _ (cost + 2 + (encode b).length) _ fuel (by unfold cost; omega)
    intro f hf
    apply hb vb stop hs _ rest _ (cost + 2) _ f hf
    intro g hg
    cases g with
    | zero => omega
    | succ g =>
      apply cmp_step test stop hs _ rest g
      cases g with
      | zero => omega
      | succ g =>
        unfold cost at hg
        apply branch_step stop hs _ (encode no ++ 11 :: suffix) suffix rest g
        · apply hy vy (some 5) (Or.inr (Or.inl rfl)) _ _ .done 0 _ g (by omega)
          intro q hq
          cases q with
          | zero => omega
          | succ q => rfl
        · apply hn vn (some 11) (Or.inr (Or.inr rfl)) _ _ .done 0 _ g (by omega)
          intro q hq
          cases q with
          | zero => omega
          | succ q => rfl
        · exact tail g (by omega)

theorem parse_encode (e : Expr) (valid : encodable e) :
    parse ((encode e).length + 1) none (encode e) = some (lower e .done, []) := by
  have empty : ∀ f, 0 < f → parse f none [] = some (.done, []) := by
    intro f hf
    cases f with
    | zero => omega
    | succ f => rfl
  simpa using parse_prefix e valid none (Or.inl rfl) [] [] .done 0 empty
    ((encode e).length + 1) (by omega)

-- The exact wrapper, helper prologue and epilogue for the scalar export ABI.
def wrapper : List Nat := [0, 65, 0, 36, 0, 32, 0, 32, 1, 16, 7, 11]
def prologue : List Nat :=
  [1, 1, 126, 35, 0, 65, 1, 106, 36, 0, 35, 0, 65, 128, 2, 75, 4, 64, 65, 18, 16, 6, 0, 11]
def epilogue : List Nat := [33, 2, 35, 0, 65, 1, 107, 36, 0, 32, 2, 11]
def helper (e : Expr) : List Nat := prologue ++ encode e ++ epilogue

theorem decode_helper (e : Expr) (valid : encodable e) :
    SelectorStack.decode wrapper (helper e) =
      some ⟨Reachable.reset, Reachable.entry, lower e .done, Reachable.exit⟩ := by
  have pos : 0 < (encode e).length := by
    cases e with
    | arg b => cases b <;> decide
    | literal n => simp [encode]
    | choose test a b yes no => simp [encode]; omega
  have size : (helper e).length = 36 + (encode e).length := by
    simp [helper, prologue, epilogue]; omega
  have hpre : (helper e).drop 24 = encode e ++ epilogue := by
    rw [helper, List.append_assoc]
    rfl
  have hpost : (helper e).drop (24 + (encode e).length) = epilogue := by
    rw [← List.drop_drop, hpre, List.drop_left]
  have hend : (helper e).drop (35 + (encode e).length) = [11] := by
    rw [show 35 + (encode e).length = 24 + (encode e).length + 11 by omega,
        ← List.drop_drop, hpost]
    rfl
  have hx : (helper e).take 3 = [1, 1, 126] := by rw [helper, List.append_assoc]; rfl
  have hp : ((helper e).drop 3).take 21 = (prologue.drop 3) := by
    rw [helper, List.append_assoc]; rfl
  have hw : Reachable.decodeWrapper wrapper = some Reachable.reset := by decide
  have enter : Reachable.decodeOps 32 (prologue.drop 3) = some Reachable.entry := by decide
  have leave : Reachable.decodeOps 32 (epilogue.take 11) = some Reachable.exit := by decide
  have enough : ¬ (36 + (encode e).length ≤ 36) := by omega
  simp [SelectorStack.decode, hw, size, enough, hx, hp, enter, hpost, leave, hend,
    hpre, parse_encode e valid]

theorem returns (e : Expr) (valid : encodable e) (x y : W64) (depth : W32) :
    SelectorStack.run wrapper (helper e) x y depth =
      some ⟨[.i64 (evaluate e x y)], 0, x, y, 0⟩ :=
  SelectorStack.returns wrapper (helper e) e x y depth (decode_helper e valid)

-- Boundary examples distinguish an encoding limit from a failed comparison.
example : parse 3 none (encode (.literal 63)) = some (.const64 63 .done, []) := by decide
example : parse 3 none (encode (.literal 64)) = none := by decide
example : parse 4 none [0x42, 0x80, 0] = none := by decide

-- This operand is itself an if. Its value must remain on the stack while
-- evaluating the right operand, another if with its own local result stack.
private def nested : Expr :=
  .choose .lt
    (.choose .eq (.arg false) (.literal 0) (.literal 63) (.arg false))
    (.choose .ne (.arg true) (.literal 0) (.arg true) (.literal 1))
    (.literal 1) (.literal 0)

example : SelectorStack.result wrapper (helper nested) 0 0 = some 0 := by decide
example : SelectorStack.result wrapper (helper nested) 0xffffffffffffffff 0 = some 1 := by decide

-- The then arm is inevitable, but the invalid literal in the other arm
-- must still make the whole helper fail decoding.
private def badArm : Expr :=
  .choose .eq (.arg false) (.arg false) (.literal 1) (.literal 64)

example : ¬ encodable badArm := by simp [badArm, encodable]
example : SelectorStack.decode wrapper (helper badArm) = none := by decide
example : SelectorStack.decode wrapper ((helper nested).dropLast) = none := by decide

#print axioms parse_encode
#print axioms returns
end SelectorRoundTrip
