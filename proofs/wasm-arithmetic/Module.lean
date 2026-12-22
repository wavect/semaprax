/- Append after Machine and the selector module decoder. The arithmetic
   export has the same typed import table, two frames and scalar wrapper.
   Its payload is evaluated directly from bytes without a supplied tree. -/
namespace CheckedModule
open Reachable (W64 W32)
open SelectorModule (Bytes extract)
open SelectorRoundTrip (wrapper prologue epilogue)
open CheckedArith
open CheckedMachine (encode)
open Kernel0 (ArithOp)

def spelling : ArithOp → String
  | .add => "+" | .sub => "-" | .mul => "*" | .div => "/" | .mod => "%"

def priority : ArithOp → Nat
  | .add | .sub => 1
  | _ => 2

def renderExpr : Tree → Nat → String
  | .x, _ => "x"
  | .y, _ => "y"
  | .neg t, _ => "-" ++ renderExpr t 3
  | .bin op a b, outer =>
    let p := priority op
    let inner := renderExpr a p ++ " " ++ spelling op ++ " " ++ renderExpr b (p+1)
    if outer > p then "(" ++ inner ++ ")" else inner

def render (t : Tree) (a b : Nat) : Bytes :=
  ("module select;\n\n@id(\"app.select\")\nfn select(x: i64, y: i64) -> i64\n{\n    " ++
   renderExpr t 0 ++ "\n}\n\n@id(\"app.main\")\nfn main() -> i64\n{\n    select(" ++
   toString a ++ ", " ++ toString b ++ ")\n}\n").toList.map Char.toNat

def helper (t : Tree) : Bytes := prologue ++ encode t ++ epilogue

def accepts (src file : Bytes) (t : Tree) (a b : Nat) : Bool :=
  src == render t a b && extract file == some (wrapper, helper t, a, b)

-- Match the checked frame byte sequences before interpreting their
-- instructions. Neither the tree nor its reference encoder is used here.
def payload (w h : Bytes) : Option Bytes := do
  if w != wrapper || h.take 24 != prologue || h.drop (h.length - 12) != epilogue then
    none
  else some ((h.drop 24).take (h.length - 36))

theorem payload_helper (t : Tree) :
    payload wrapper (helper t) = some (encode t) := by
  have n : (helper t).length = 24 + (encode t).length + 12 := by
    rw [helper, List.length_append, List.length_append]
    rfl
  have first : (helper t).take 24 = prologue := by
    rw [helper, List.append_assoc]
    rw [show 24 = prologue.length from rfl, List.take_left]
  have last : (helper t).drop (24 + (encode t).length) = epilogue := by
    have size : (prologue ++ encode t).length = 24 + (encode t).length := List.length_append
    rw [← size, helper, List.drop_left]
  have body : (helper t).drop 24 = encode t ++ epilogue := by
    rw [helper, List.append_assoc]
    rw [show 24 = prologue.length from rfl, List.drop_left]
  simp only [payload, first, n, Nat.add_sub_cancel, last, body]
  have len : 24 + (encode t).length + 12 - 36 = (encode t).length := by omega
  simp [len]

-- Only one result is published. A throwing arithmetic import stops
-- before the normal epilogue. A later export begins with a fresh reset.
inductive Outcome where
  | returned (value : W64) (depth : W32)
  | failed (code : Nat) (depth : W32)
  deriving DecidableEq

def run (file : Bytes) (x y : W64) (depth : W32) : Option Outcome := do
  let (w,h,_,_) ← extract file
  let code ← payload w h
  let setup ← Reachable.decodeWrapper w
  let enter ← Reachable.decodeOps 32 (prologue.drop 3)
  let leave ← Reachable.decodeOps 32 (epilogue.take 11)
  let caller ← SelectorStack.outer setup ⟨[],depth,x,y,0⟩
  let [.i64 b, .i64 a] := caller.stack | none
  let start ← SelectorStack.outer enter ⟨[],caller.depth,a,b,0⟩
  let [] := start.stack | none
  let result ← CheckedMachine.exec start.x.toInt start.y.toInt code []
  match result with
  | .error status => return .failed status start.depth
  | .ok [v] =>
    let final ← SelectorStack.outer leave { start with stack := [.i64 (BitVec.ofInt 64 v)] }
    let [.i64 value] := final.stack | none
    return .returned value final.depth
  | _ => none

def expected : Except Nat Int → Outcome
  | .error code => .failed code 1
  | .ok v => .returned (BitVec.ofInt 64 v) 0

theorem simulate (src file : Bytes) (t : Tree) (a b : Nat)
    (accepted : accepts src file t a b = true) (x y : W64) (depth : W32) :
    run file x y depth = some (expected (eval t x.toInt y.toInt)) := by
  simp only [accepts, Bool.and_eq_true, beq_iff_eq] at accepted
  have reset : Reachable.decodeWrapper wrapper = some Reachable.reset := by decide
  have entry : Reachable.decodeOps 32 (prologue.drop 3) = some Reachable.entry := by decide
  have leave : Reachable.decodeOps 32 (epilogue.take 11) = some Reachable.exit := by decide
  unfold run
  rw [accepted.2]
  simp [payload_helper, reset, entry, leave, SelectorStack.outer, Reachable.step,
        Reachable.reset, Reachable.entry, Reachable.exit, CheckedMachine.complete]
  cases eval t x.toInt y.toInt <;> rfl

theorem in_range (x : W64) : Kernel0.i64Min ≤ x.toInt ∧ x.toInt ≤ Kernel0.i64Max :=
  ⟨BitVec.le_toInt x, BitVec.toInt_le⟩

def Corresponds (e : Kernel0.Expr) : Option Outcome → Prop
  | some (.returned value depth) =>
    depth = 0 ∧ ∃ n, Kernel0.Steps [] e (.intLit value.toInt) n
  | some (.failed code depth) =>
    depth = 1 ∧ ∃ out n, Kernel0.Steps [] e out n ∧ Kernel0.FaultRedex out ∧ FaultAt code out
  | none => False

theorem correct (src file : Bytes) (t : Tree) (a b : Nat)
    (accepted : accepts src file t a b = true) (x y : W64) (depth : W32) :
    src = render t a b ∧ Corresponds (source t x.toInt y.toInt) (run file x y depth) := by
  rw [simulate src file t a b accepted]
  have reaches := eval_reaches t x.toInt y.toInt (in_range x) (in_range y)
  simp only [accepts, Bool.and_eq_true, beq_iff_eq] at accepted
  refine ⟨accepted.1, ?_⟩
  cases h : eval t x.toInt y.toInt with
  | ok v =>
    rw [h, Reaches] at reaches
    have range := reaches.1
    unfold Kernel0.i64Min Kernel0.i64Max at range
    have bits : (BitVec.ofInt 64 v).toInt = v :=
      BitVec.toInt_ofInt_eq_self (by decide) range.1 (by have bound : v ≤ 2 ^ (64 - 1) - 1 := range.2; omega)
    rw [expected, Corresponds, bits]
    exact ⟨rfl, reaches.2⟩
  | error code =>
    rw [h, Reaches] at reaches
    obtain ⟨out,n,path,fault⟩ := reaches
    exact ⟨rfl, out,n,path,fault.redex,fault⟩

#print axioms CheckedMachine.simulate
#print axioms CheckedModule.correct
end CheckedModule
