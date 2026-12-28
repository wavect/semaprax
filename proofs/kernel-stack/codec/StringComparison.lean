/- Append after RustToken and RustCall. Two admitted token bodies, in
   traversal order, for if L == R { 1 } else { 0 } or its != counterpart.
   Assume successful interning and emission under the ten-import profile,
   an initialized immutable segment and two distinct fresh i64 handles.
   Model spx_string_new as copying the selected bytes and spx_string_eq as
   exact byte equality. No claim about parsing the enclosing program, the
   wrapper, host allocation, reentrancy, lifetime or engine execution. -/
namespace CoreBytes.Codec.StringComparison

open RustToken

abbrev Handle := BitVec 64
abbrev Store := Handle → Option Bytes

def put (store : Store) (key : Handle) (value : Bytes) : Store :=
  fun i => if i = key then some value else store i

def copyPair (a b : Handle) (left right : Bytes) : Store :=
  put (put (fun _ => none) a left) b right

def equality (store : Store) (a b : Handle) : Option Nat := do
  let left ← store a
  let right ← store b
  return if left = right then 1 else 0

/-- Only the specific i64-result if, optionally preceded by i32.eqz. -/
def branch (flag : Nat) : Bytes → Option (Nat × Bytes)
  | 0x04 :: 0x7e :: 0x42 :: 1 :: 0x05 :: 0x42 :: 0 :: 0x0b :: tail =>
    some ((if flag = 0 then 0 else 1), tail)
  | _ => none

def run (store : Store) (a b : Handle) (code : Bytes) : Option (Nat × Bytes) := do
  let flag ← equality store a b
  match code with
  | 0x45 :: rest => branch (if flag = 0 then 1 else 0) rest
  | _ => branch flag code

def selection (neq : Bool) (tail : Bytes) : Bytes :=
  let body := [0x04, 0x7e, 0x42, 1, 0x05, 0x42, 0, 0x0b] ++ tail
  if neq then 0x45 :: body else body

def comparison (neq : Bool) (tail : Bytes) : Bytes :=
  0x10 :: 8 :: selection neq tail

def matchesSource (neq : Bool) (left right : Bytes) : Prop :=
  if neq then left ≠ right else left = right

private theorem select_result (a b : Handle) (fresh : a ≠ b)
    (left right : Bytes) (neq : Bool) (tail : Bytes) :
    ∃ result, run (copyPair a b left right) a b (selection neq tail) = some (result, tail) ∧
      (result = 0 ∨ result = 1) ∧ (result = 1 ↔ matchesSource neq left right) := by
  by_cases same : left = right <;> cases neq <;>
    simp [run, equality, copyPair, put, fresh, same, selection, branch, matchesSource]

def slice (t : RustTable.Table) (off size : Nat) : Bytes :=
  (t.bytes.drop (off - 1024)).take size

def Load (t : RustTable.Table) (types value : Bytes) (off : Nat) (code tail : Bytes) : Prop :=
  t.offsets value = some off ∧
  RustCall.write [] off value.length = some code ∧
  RustCall.read types RustLinks.importPayload (code ++ tail) =
    some (off, value.length, 7, "spx_string_new".toList.map Char.toNat,
      ([127, 127], some 126), tail) ∧
  1024 ≤ off ∧ off + value.length ≤ 1024 + t.bytes.length ∧
  off + value.length ≤ RustLiterals.pages t.bytes * 65536 ∧
  slice t off value.length = value

/-- The suffix of the first constructor begins with the entire second
    constructor. Both read from the same decoded segment, even when the
    two spellings name a duplicate or an empty string. -/
theorem linked_comparison {ls rs lv rv : List Char} (left : Body ls lv) (right : Body rs rv)
    {t : RustTable.Table} (built : RustTable.History [utf8 lv, utf8 rv] t)
    {extra : List Sig} {types : Bytes}
    (encoded : typeBytes (RustLinks.base ++ extra) = some types)
    (a b : Handle) (fresh : a ≠ b) (neq : Bool)
    (lsTail rsTail : List Char) (codeTail dataTail : Bytes) :
    token ('"' :: (ls ++ '"' :: lsTail)) = some (utf8 lv, lsTail) ∧
    token ('"' :: (rs ++ '"' :: rsTail)) = some (utf8 rv, rsTail) ∧
    ∃ lo ro lc rc data result,
      Load t types (utf8 lv) lo lc (rc ++ comparison neq codeTail) ∧
      Load t types (utf8 rv) ro rc (comparison neq codeTail) ∧
      RustData.write [] t.bytes = some data ∧
      RustData.read (data ++ dataTail) = some (t.bytes, dataTail) ∧
      RustCall.readCall (comparison neq codeTail) = some (8, selection neq codeTail) ∧
      RustLinks.resolve types RustLinks.importPayload 8 =
        some ("spx_string_eq".toList.map Char.toNat, ([126, 126], some 127)) ∧
      run (copyPair a b (slice t lo (utf8 lv).length) (slice t ro (utf8 rv).length))
        a b (selection neq codeTail) = some (result, codeTail) ∧
      (result = 0 ∨ result = 1) ∧
      (result = 1 ↔ matchesSource neq (utf8 lv) (utf8 rv)) := by
  obtain ⟨ro, rc, _, rh, rwritten, rread, _, _, rlow, rhigh, rfit, rval⟩ :=
    RustCall.linked_literal (value := utf8 rv) built (by simp) encoded
      [] (comparison neq codeTail) [] dataTail
  obtain ⟨lo, lc, data, lh, lwritten, lread, written, segment, llow, lhigh, lfit, lval⟩ :=
    RustCall.linked_literal (value := utf8 lv) built (by simp) encoded
      [] (rc ++ comparison neq codeTail) [] dataTail
  simp only [List.length_nil, List.drop_zero] at rread lread segment
  obtain ⟨result, step, bit, exactResult⟩ := select_result a b fresh (utf8 lv) (utf8 rv) neq codeTail
  refine ⟨quoted left lsTail, quoted right rsTail, lo, ro, lc, rc, data, result,
    ⟨lh, lwritten, lread, llow, lhigh, lfit, lval⟩,
    ⟨rh, rwritten, rread, rlow, rhigh, rfit, rval⟩,
    written, segment, readU32 8 (selection neq codeTail) (by decide),
    (RustLinks.linked encoded).2.1, ?_, bit, exactResult⟩
  unfold slice
  rw [lval, rval]
  exact step

#print axioms linked_comparison
end CoreBytes.Codec.StringComparison
