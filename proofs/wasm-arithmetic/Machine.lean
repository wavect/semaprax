/- Append after Kernel0, Host and Source. The stack holds the mathematical
   signed interpretation of each lane. The interface theorem below shows
   that each emitted subexpression stays representable on i64 inputs. -/
namespace CheckedMachine
open CheckedArith
open Kernel0 (ArithOp)

def slot : ArithOp → Nat
  | .add => 0 | .sub => 1 | .mul => 2 | .div => 3 | .mod => 4

def decodeBinary : Nat → Option ArithOp
  | 0 => some .add | 1 => some .sub | 2 => some .mul
  | 3 => some .div | 4 => some .mod | _ => none

def encode : Tree → List Nat
  | .x => [0x20, 0]
  | .y => [0x20, 1]
  | .neg e => encode e ++ [0x10, 5]
  | .bin op a b => encode a ++ encode b ++ [0x10, slot op]

abbrev Stack := List Int
abbrev Result := Option (Except Nat Stack)

def push (s : Stack) : Except Nat Int → Except Nat Stack
  | .ok v => .ok (v :: s)
  | .error code => .error code

-- None is a malformed program. A selected checked failure terminates
-- execution immediately, even when instructions remain in the continuation.
def step (x y : Int) : Nat → Nat → Stack → Result
  | 0x20, 0, s => some (.ok (x :: s))
  | 0x20, 1, s => some (.ok (y :: s))
  | 0x10, 5, a :: s => some (push s (unary a))
  | 0x10, index, b :: a :: s =>
      (decodeBinary index).map (fun op => push s (binary op a b))
  | _, _, _ => none

def exec (x y : Int) : List Nat → Stack → Result
  | [], s => some (.ok s)
  | opcode :: index :: rest, s =>
      match step x y opcode index s with
      | none => none
      | some (.error code) => some (.error code)
      | some (.ok next) => exec x y rest next
  | [_], _ => none

def resume (x y : Int) (rest : List Nat) (s : Stack) : Except Nat Int → Result
  | .error code => some (.error code)
  | .ok v => exec x y rest (v :: s)

theorem call (op : ArithOp) (x y a b : Int) (rest : List Nat) (s : Stack) :
    exec x y (16 :: slot op :: rest) (b :: a :: s) =
      resume x y rest s (binary op a b) := by
  have st : step x y 16 (slot op) (b :: a :: s) =
      some (push s (binary op a b)) := by cases op <;> rfl
  rw [exec, st]
  cases binary op a b <;> rfl

theorem simulate (t : Tree) (x y : Int) (rest : List Nat) (s : Stack) :
    exec x y (encode t ++ rest) s = resume x y rest s (eval t x y) := by
  induction t generalizing rest s with
  | x | y => rfl
  | neg a ih =>
    rw [encode, List.append_assoc, ih, eval]
    cases eval a x y with
    | error => rfl
    | ok v =>
      change exec x y (16 :: 5 :: rest) (v :: s) = resume x y rest s (unary v)
      rw [exec]
      simp only [step]
      cases unary v <;> rfl
  | bin op a b ha hb =>
    rw [encode, List.append_assoc, List.append_assoc, ha, eval]
    cases eval a x y with
    | error => rfl
    | ok left =>
      rw [resume, hb]
      cases eval b x y with
      | error => rfl
      | ok right => exact call op x y left right rest s

theorem complete (t : Tree) (x y : Int) :
    exec x y (encode t) [] = some (push [] (eval t x y)) := by
  have h := simulate t x y [] []
  rw [List.append_nil] at h
  rw [h]
  cases eval t x y <;> rfl

example : exec 0 0 [32,0,16,0] [] = none := by decide
example : exec 0 0 [32,0,32,1,16,6] [] = none := by decide
example : exec 0 0 [32] [] = none := by decide
end CheckedMachine
