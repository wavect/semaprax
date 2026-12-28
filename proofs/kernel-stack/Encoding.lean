/- From the same symbolic instruction table used by Run to scalar Core
   Wasm function payloads. Validate all branches, including skipped ones. -/
namespace KernelStack
open Kernel0

structure Body where
  params : List Ty
  ret : Ty
  locals : List Ty
  code : List Nat
  -- The clauses of `ensures`, after the write of the result slot.
  checks : List Nat
  deriving DecidableEq, Repr

private def unsigned : Nat → Nat → List Nat
  | 0, _ => []
  | k+1, n =>
    if n < 128 then [n] else (128 + n % 128) :: unsigned k (n / 128)

private def signed : Nat → Int → List Nat
  | 0, _ => []
  | k+1, n =>
    let low := (n % 128).toNat
    if -64 ≤ n ∧ n < 64 then [low] else (128 + low) :: signed k (n / 128)

private def indexed (op idx : Nat) : Option (List Nat) :=
  if idx < 2 ^ 32 then some (op :: unsigned 5 idx) else none

private def slot : ArithOp → Nat
  | .add => 0 | .sub => 1 | .mul => 2 | .div => 3 | .mod => 4

private def compareByte : Ty → CmpOp → Option Nat
  | .bool, .eq => some 0x46
  | .bool, .ne => some 0x47
  | .bool, _ => none
  | .int, .eq => some 0x51
  | .int, .ne => some 0x52
  | .int, .lt => some 0x53
  | .int, .gt => some 0x55
  | .int, .le => some 0x57
  | .int, .ge => some 0x59

private def lane : Ty → Nat
  | .int => 0x7e
  | .bool => 0x7f

-- Types are top first. Slots track de Bruijn bindings independently of
-- allocation order. Local zero of the non-parameter slots holds the result.
private structure Layout where
  stack : List Ty
  locals : List Ty
  code : List Nat

private abbrev Slots := List (Nat × Ty)
private abbrev Sigs := List (List Ty × Ty)

private def encode (sigs : Sigs) (arity : Nat) :
    Nat → Slots → List Ty → List Ty → List Instr → Option Layout
  | 0, _, _, _, _ => none
  | _+1, _, locals, stack, [] => some ⟨stack, locals, []⟩
  | fuel+1, env, locals, stack, instr :: rest => do
    let part : Layout ← match instr with
      | .push (.i n) => do
        guard (i64Min ≤ n ∧ n ≤ i64Max)
        pure ⟨.int :: stack, locals, 0x42 :: signed 10 n⟩
      | .push (.b b) => pure ⟨.bool :: stack, locals, [0x41, if b then 1 else 0]⟩
      | .get j => do
        let (index,ty) ← env[j]?
        pure ⟨ty :: stack, locals, ← indexed 0x20 index⟩
      | .arith op => do
        let .int :: .int :: s := stack | none
        pure ⟨.int :: s, locals, [0x10, slot op]⟩
      | .cmp op => do
        let b :: a :: s := stack | none
        guard (a = b)
        pure ⟨.bool :: s, locals, [← compareByte a op]⟩
      | .neg => do
        let .int :: _ := stack | none
        pure ⟨stack, locals, [0x10, 5]⟩
      | .flip => do
        let .bool :: _ := stack | none
        pure ⟨stack, locals, [0x45]⟩
      | .branch yes no => do
        let .bool :: s := stack | none
        let t ← encode sigs arity fuel env locals [] yes
        let f ← encode sigs arity fuel env t.locals [] no
        let [ty] := t.stack | none
        guard (f.stack = [ty])
        pure ⟨ty :: s, f.locals, [0x04, lane ty] ++ t.code ++ [5] ++ f.code ++ [11]⟩
      | .bind body => do
        let ty :: s := stack | none
        let idx := arity + locals.length
        let b ← encode sigs arity fuel ((idx, ty) :: env) (locals ++ [ty]) [] body
        let [ret] := b.stack | none
        pure ⟨ret :: s, b.locals, (← indexed 0x21 idx) ++ b.code⟩
      | .call f n => do
        let (args, ret) ← sigs[f]?
        guard (args.length = n ∧ stack.take n = args.reverse)
        pure ⟨ret :: stack.drop n, locals, ← indexed 0x10 (7 + f)⟩
      | .demand clause => do
        let .bool :: s := stack | none
        guard (clause = 1 ∨ clause = 2)
        pure ⟨s, locals, [0x45, 0x04, 0x40, 0x41, clause, 0x10, 6, 0, 11]⟩
      -- Only the end of a function has a result slot.
      | .result _ => none
    let tail ← encode sigs arity fuel env part.locals part.stack rest
    return ⟨tail.stack, tail.locals, part.code ++ tail.code⟩

private def functionBody (fuel : Nat) (sigs : Sigs) (item : (List Ty × Ty) × (Nat × List Instr)) :
    Option Body := do
  let ((params, ret), (arity, code)) := item
  guard (params.length = arity)
  let some (.result checks) := code.getLast? | none
  let slots := params.zipIdx.map fun p => (p.2, p.1)
  let r ← encode sigs arity fuel slots [ret] [] code.dropLast
  guard (r.stack = [ret])
  let c ← encode sigs arity fuel ((arity, ret) :: slots) r.locals [] checks
  guard (c.stack = [])
  return ⟨params, ret, c.locals, r.code, c.code⟩

def emit (fuel : Nat) (P : Prog) (table : Table) : Option (List Body) := do
  let sigs := P.map fun fd => (fd.params, fd.ret)
  guard (sigs.length = table.length)
  (sigs.zip table).mapM (functionBody fuel sigs)

example : signed 10 (-65) = [191,127] := by decide
example : signed 10 64 = [192,0] := by decide
example : indexed 0x10 128 = some [16,128,1] := by decide
example : indexed 0x10 (2^32) = none := by decide
example : emit 16 [⟨[], .int, .intLit 0, [], []⟩] [(0, [.push (.b true), .result []])] = none := by decide
example : emit 16 [⟨[], .int, .intLit 0, [], []⟩] [(0, [.push (.b true),
  .branch [.push (.i 4)] [.get 0], .result []])] = none := by decide
example : emit 16 [⟨[], .int, .intLit 0, [], []⟩] [(0, [.push (.i 0)])] = none := by decide
example : (emit 16 [⟨[], .int, .intLit 0, [], []⟩] [(0, [.push (.i 0),
  .result [.get 0, .push (.i 0), .cmp .eq, .demand 2]])]).isSome = true := by decide
end KernelStack
