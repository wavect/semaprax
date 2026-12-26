/- Escape portion of src/lexer.rs string_token, on already decoded UTF-8.
   Assume Rust's u32::from_str_radix(_, 16) implements positional notation
   for ASCII hex within range, and char::from_u32 accepts exactly Unicode
   scalar values and agrees there with Char.ofNat. Each digit takes one
   UTF-8 byte. Failure here omits diagnostic codes and byte spans. -/
namespace CoreBytes.Codec.RustEscapes

def digit (c : Char) : Option Nat :=
  let n := c.toNat
  if 48 ≤ n ∧ n ≤ 57 then some (n - 48)
  else if 65 ≤ n ∧ n ≤ 70 then some (n - 55)
  else if 97 ≤ n ∧ n ≤ 102 then some (n - 87)
  else none

/-- Used only on the maximal ASCII hex run. -/
def value : List Char → Nat
  | [] => 0
  | c :: ds => (digit c).getD 0 * 16 ^ ds.length + value ds

private theorem value_bound (ds : List Char) : value ds < 16 ^ ds.length := by
  induction ds with
  | nil => decide
  | cons c ds ih =>
    have small : (digit c).getD 0 ≤ 15 := by
      simp only [digit]
      repeat' split
      all_goals simp [Option.getD] <;> omega
    have := Nat.mul_le_mul_right (16 ^ ds.length) small
    rw [value, List.length_cons, Nat.pow_succ]
    omega

theorem fits_u32 (ds : List Char) (size : ds.length ≤ 6) : value ds < 4294967296 := by
  have p : 16 ^ ds.length ≤ 16 ^ 6 := Nat.pow_le_pow_right (by decide) size
  exact Nat.lt_trans (value_bound ds) (Nat.lt_of_le_of_lt p (by decide))

def scalar (n : Nat) : Bool :=
  decide (n ≤ 0x10ffff ∧ (n < 0xd800 ∨ 0xdfff < n))

private def isHex (c : Char) : Bool := (digit c).isSome

/-- Number of input characters consumed after the backslash, including
    both braces and the u for a Unicode escape. -/
private def readEscape : List Char → Option (Char × Nat)
  | 'n' :: _ => some ('\n', 1)
  | 'r' :: _ => some ('\r', 1)
  | 't' :: _ => some ('\t', 1)
  | '"' :: _ => some ('"', 1)
  | '\'' :: _ => some ('\'', 1)
  | '\\' :: _ => some ('\\', 1)
  | 'u' :: '{' :: rest =>
    let ds := rest.takeWhile isHex
    if ((rest.drop ds.length).head? = some '}') ∧
        (1 ≤ ds.length ∧ ds.length ≤ 6) ∧ scalar (value ds) = true then
      some (Char.ofNat (value ds), ds.length + 3)
    else none
  | _ => none

def decode (input : List Char) : Option (Char × List Char) :=
  match readEscape input with
  | some (c, used) => some (c, input.drop used)
  | none => none

theorem decode_length {input tail : List Char} {c : Char}
    (ok : decode input = some (c, tail)) : tail.length ≤ input.length := by
  unfold decode at ok
  split at ok
  · simp only [Option.some.injEq, Prod.mk.injEq] at ok
    rw [← ok.2, List.length_drop]
    omega
  · contradiction

inductive Spelling : List Char → Char → Prop where
  | newline : Spelling ['n'] '\n'
  | carriage : Spelling ['r'] '\r'
  | tab : Spelling ['t'] '\t'
  | quote : Spelling ['"'] '"'
  | apostrophe : Spelling ['\''] '\''
  | backslash : Spelling ['\\'] '\\'
  | unicode (ds : List Char) (hex : ∀ c ∈ ds, (digit c).isSome = true)
      (size : 1 ≤ ds.length ∧ ds.length ≤ 6) (valid : scalar (value ds) = true) :
      Spelling ('u' :: '{' :: (ds ++ ['}'])) (Char.ofNat (value ds))

private theorem run_digits (ds : List Char) (hex : ∀ c ∈ ds, (digit c).isSome = true)
    (tail : List Char) : (ds ++ ('}' :: tail)).takeWhile isHex = ds := by
  induction ds with
  | nil => rfl
  | cons c ds ih =>
    have yes : isHex c = true := hex c (by simp)
    have rest := ih (fun d hd => hex d (by simp [hd]))
    simp [List.takeWhile, yes, rest]

theorem decode_append {s : List Char} {c : Char}
    (ok : Spelling s c) (tail : List Char) : decode (s ++ tail) = some (c, tail) := by
  cases ok with
  | newline | carriage | tab | quote | apostrophe | backslash => rfl
  | unicode ds hex size valid =>
    change decode ('u' :: '{' :: ((ds ++ ['}']) ++ tail)) = _
    rw [List.append_assoc]
    have read : readEscape ('u' :: '{' :: (ds ++ ('}' :: tail))) =
        some (Char.ofNat (value ds), ds.length + 3) := by
      rw [readEscape]
      simp [run_digits ds hex, List.drop_left, size.1, size.2, valid]
    change decode ('u' :: '{' :: (ds ++ ('}' :: tail))) = _
    rw [decode, read]
    change some (Char.ofNat (value ds), (ds ++ ('}' :: tail)).drop (ds.length + 1)) = _
    rw [← List.drop_drop, List.drop_left]
    rfl

theorem boundary_controls :
    decode "u{000000}x".toList = some (Char.ofNat 0, ['x']) ∧
    decode "u{d7FF}".toList = some (Char.ofNat 0xd7ff, []) ∧
    decode "u{E000}".toList = some (Char.ofNat 0xe000, []) ∧
    decode "u{10ffff}".toList = some (Char.ofNat 0x10ffff, []) := by
  decide +kernel

theorem refused :
    ["", "0", "b", "u", "u0", "u{", "u{}", "u{e9", "u{0000000}", "u{０}",
      "u{+1}", "u{d800}", "u{DFFF}", "u{110000}"].all
      (fun s => (decode s.toList).isNone) = true := by
  decide +kernel

#print axioms fits_u32
#print axioms decode_length
#print axioms decode_append
#print axioms boundary_controls
#print axioms refused

end CoreBytes.Codec.RustEscapes
