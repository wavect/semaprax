/- Append after Wire, Kernel0 and Host. Core Wasm operand stacks are top
   first. Imported function arguments arrive in declaration order. -/
namespace CoreBytes

inductive Word where
  | i32 (v : BitVec 32)
  | i64 (v : BitVec 64)
  deriving Repr, DecidableEq

/-- Scalar instructions admitted by the wire profile. Comparisons produce
    i32 zero or one. Depth arithmetic wraps in the 32-bit lane and uses
    unsigned ordering. The i64 ordering instructions compare signed values,
    except `i64.le_u`. A shift counts modulo 64. The two divisions can trap and
    are part of `step`. -/
def numeric (op : Nat) (s : List Word) : Option (List Word) :=
  match op, s with
  | 0x45, .i32 a :: t => some (.i32 (if a = 0 then 1 else 0) :: t)
  | 0x46, .i32 b :: .i32 a :: t => some (.i32 (if a = b then 1 else 0) :: t)
  | 0x47, .i32 b :: .i32 a :: t => some (.i32 (if a ≠ b then 1 else 0) :: t)
  | 0x4b, .i32 b :: .i32 a :: t => some (.i32 (if a.toNat > b.toNat then 1 else 0) :: t)
  | 0x6a, .i32 b :: .i32 a :: t => some (.i32 (a + b) :: t)
  | 0x6b, .i32 b :: .i32 a :: t => some (.i32 (a - b) :: t)
  | 0x51, .i64 b :: .i64 a :: t => some (.i32 (if a = b then 1 else 0) :: t)
  | 0x52, .i64 b :: .i64 a :: t => some (.i32 (if a ≠ b then 1 else 0) :: t)
  | 0x53, .i64 b :: .i64 a :: t => some (.i32 (if a.toInt < b.toInt then 1 else 0) :: t)
  | 0x55, .i64 b :: .i64 a :: t => some (.i32 (if a.toInt > b.toInt then 1 else 0) :: t)
  | 0x57, .i64 b :: .i64 a :: t => some (.i32 (if a.toInt ≤ b.toInt then 1 else 0) :: t)
  | 0x59, .i64 b :: .i64 a :: t => some (.i32 (if a.toInt ≥ b.toInt then 1 else 0) :: t)
  | 0x50, .i64 a :: t => some (.i32 (if a = 0 then 1 else 0) :: t)
  | 0x58, .i64 b :: .i64 a :: t => some (.i32 (if a.toNat ≤ b.toNat then 1 else 0) :: t)
  | 0x71, .i32 b :: .i32 a :: t => some (.i32 (a &&& b) :: t)
  | 0x72, .i32 b :: .i32 a :: t => some (.i32 (a ||| b) :: t)
  | 0x7c, .i64 b :: .i64 a :: t => some (.i64 (a + b) :: t)
  | 0x7d, .i64 b :: .i64 a :: t => some (.i64 (a - b) :: t)
  | 0x7e, .i64 b :: .i64 a :: t => some (.i64 (a * b) :: t)
  | 0x83, .i64 b :: .i64 a :: t => some (.i64 (a &&& b) :: t)
  | 0x84, .i64 b :: .i64 a :: t => some (.i64 (a ||| b) :: t)
  | 0x85, .i64 b :: .i64 a :: t => some (.i64 (a ^^^ b) :: t)
  | 0x88, .i64 b :: .i64 a :: t => some (.i64 (a >>> (b.toNat % 64)) :: t)
  | _, _ => none

@[simp] theorem numeric_add (a b : BitVec 32) (s : List Word) :
    numeric 0x6a (.i32 b :: .i32 a :: s) = some (.i32 (a + b) :: s) := rfl

@[simp] theorem numeric_sub (a b : BitVec 32) (s : List Word) :
    numeric 0x6b (.i32 b :: .i32 a :: s) = some (.i32 (a - b) :: s) := rfl

@[simp] theorem numeric_gt_u (a b : BitVec 32) (s : List Word) :
    numeric 0x4b (.i32 b :: .i32 a :: s) =
      some (.i32 (if a.toNat > b.toNat then 1 else 0) :: s) := rfl

def binarySlot : Kernel0.ArithOp → Nat
  | .add => 0
  | .sub => 1
  | .mul => 2
  | .div => 3
  | .mod => 4

private def applyBinary (op : Kernel0.ArithOp) (a b : BitVec 64) : Except Nat (BitVec 64) :=
  (CheckedArith.binary op a.toInt b.toInt).map (BitVec.ofInt 64)

/-- The six checked arithmetic imports. An unknown slot or invalid argument
    list yields none. A semantic failure retains its arithmetic code. -/
def imported (slot : Nat) (args : List (BitVec 64)) : Option (Except Nat (BitVec 64)) :=
  match slot, args with
  | 0, [a, b] => some (applyBinary .add a b)
  | 1, [a, b] => some (applyBinary .sub a b)
  | 2, [a, b] => some (applyBinary .mul a b)
  | 3, [a, b] => some (applyBinary .div a b)
  | 4, [a, b] => some (applyBinary .mod a b)
  | 5, [a] => some ((CheckedArith.unary a.toInt).map (BitVec.ofInt 64))
  | _, _ => none

private theorem signed_range (a : BitVec 64) :
    Kernel0.i64Min ≤ a.toInt ∧ a.toInt ≤ Kernel0.i64Max :=
  ⟨BitVec.le_toInt a, BitVec.toInt_le⟩

private theorem unpack (r : Except Nat Int)
    (bound : ∀ {v}, r = .ok v → Kernel0.i64Min ≤ v ∧ v ≤ Kernel0.i64Max) :
    (r.map (BitVec.ofInt 64)).map BitVec.toInt = r := by
  cases r with
  | error _ => rfl
  | ok v =>
    have h := bound rfl
    exact congrArg Except.ok
      (BitVec.toInt_ofInt_eq_self (by decide : 0 < 64) h.1 (Int.lt_of_le_sub_one h.2))

theorem imported_binary (op : Kernel0.ArithOp) (a b : BitVec 64) :
    (imported (binarySlot op) [a, b]).map (fun r => r.map BitVec.toInt) =
      some (CheckedArith.binary op a.toInt b.toInt) := by
  have dispatch : imported (binarySlot op) [a, b] = some (applyBinary op a b) := by
    cases op <;> rfl
  rw [dispatch]
  exact congrArg some (unpack _ (CheckedArith.binary_range op a.toInt b.toInt
    (signed_range a) (signed_range b)))

theorem imported_unary (a : BitVec 64) :
    (imported 5 [a]).map (fun r => r.map BitVec.toInt) =
      some (CheckedArith.unary a.toInt) :=
  congrArg some (unpack _ (CheckedArith.unary_range a.toInt (signed_range a)))

-- Check operand order and signedness independently of the guard lemmas.
example : numeric 0x53 [.i64 0, .i64 (-1)] = some [.i32 1] := by decide
example : numeric 0x4b [.i32 256, .i32 (-1)] = some [.i32 1] := by decide
example : numeric 0x6a [.i32 1, .i32 (-1)] = some [.i32 0] := by decide
example : numeric 0x55 [.i64 0, .i32 1] = none := by decide
example : numeric 0x58 [.i64 1, .i64 (-1)] = some [.i32 0] := by decide
example : numeric 0x7c [.i64 1, .i64 (-1)] = some [.i64 0] := by decide
example : numeric 0x7d [.i64 1, .i64 0] = some [.i64 (-1)] := by decide
example : numeric 0x88 [.i64 65, .i64 6] = some [.i64 3] := by decide
example : numeric 0x88 [.i64 63, .i64 (-1)] = some [.i64 1] := by decide
example : numeric 0x7f [.i64 1, .i64 1] = none := by decide
example : imported 3 [1, 0] = some (.error 4) := rfl
example : imported 5 [0, 1] = none := rfl
example : imported 6 [0] = none := rfl

#print axioms imported_binary
#print axioms imported_unary
end CoreBytes
