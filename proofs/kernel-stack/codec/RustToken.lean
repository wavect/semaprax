/- A single ordinary token starting at the opening quote. Input has already
   been decoded as UTF-8. Rejection here does not model diagnostic selection,
   spans or the caller's recovery. -/
namespace CoreBytes.Codec.RustToken

inductive Body : List Char → List Char → Prop where
  | nil : Body [] []
  | raw {c : Char} {s v : List Char} (ordinary : c ≠ '"') (literal : c ≠ '\\')
      (more : Body s v) : Body (c :: s) (c :: v)
  | escape {c : Char} {e s v : List Char} (ok : RustEscapes.Spelling e c)
      (more : Body s v) : Body ('\\' :: (e ++ s)) (c :: v)

def body : Nat → List Char → Option (List Char × List Char)
  | 0, _ | _ + 1, [] => none
  | fuel + 1, c :: cs =>
    if c = '"' then some ([], cs)
    else if c = '\\' then do
      let (v, rest) ← RustEscapes.decode cs
      let (vs, tail) ← body fuel rest
      return (v :: vs, tail)
    else do
      let (vs, tail) ← body fuel cs
      return (c :: vs, tail)

def utf8 (cs : List Char) : Bytes :=
  (String.ofList cs).toUTF8.data.toList.map UInt8.toNat

def token : List Char → Option (Bytes × List Char)
  | '"' :: cs => do
    let (vs, tail) ← body cs.length cs
    return (utf8 vs, tail)
  | _ => none

theorem body_append {s v : List Char} (ok : Body s v) (tail : List Char)
    (fuel : Nat) (enough : s.length < fuel) :
    body fuel (s ++ '"' :: tail) = some (v, tail) := by
  induction ok generalizing fuel with
  | nil => cases fuel with
    | zero => omega
    | succ n => simp [body]
  | raw ordinary literal _ ih =>
    cases fuel with
    | zero => omega
    | succ n =>
      simp only [List.length_cons] at enough
      simp [body, ordinary, literal, ih n (by omega)]
  | escape ok _ ih =>
    cases fuel with
    | zero => omega
    | succ n =>
      simp only [List.length_cons, List.length_append] at enough
      simp [body, List.append_assoc, RustEscapes.decode_append ok, ih n (by omega)]

theorem quoted {s v : List Char} (ok : Body s v) (tail : List Char) :
    token ('"' :: (s ++ '"' :: tail)) = some (utf8 v, tail) := by
  have enough : s.length < (s ++ '"' :: tail).length := by simp
  rw [token, body_append ok tail _ enough]
  rfl

/-- Connect an ordinary visited token to its two signed Wasm operands
    and its exact bytes in the decoded active segment. -/
theorem literal_bytes {s v : List Char} (ok : Body s v) (tail : List Char)
    {history : List Bytes} {t : RustTable.Table}
    (built : RustTable.History history t) (present : utf8 v ∈ history)
    (codeBefore codeAfter dataBefore dataAfter : Bytes) :
    token ('"' :: (s ++ '"' :: tail)) = some (utf8 v, tail) ∧
    ∃ off code data bodyBytes,
      t.offsets (utf8 v) = some off ∧
      RustLiterals.operands codeBefore off (utf8 v).length = some code ∧
      RustLiterals.readOperands (code.drop codeBefore.length ++ codeAfter) =
        some (off, (utf8 v).length, codeAfter) ∧
      RustData.write dataBefore t.bytes = some data ∧
      RustData.read (data.drop dataBefore.length ++ dataAfter) = some (bodyBytes, dataAfter) ∧
      bodyBytes = t.bytes ∧ 1024 ≤ off ∧ off + (utf8 v).length ≤ 1024 + bodyBytes.length ∧
      off + (utf8 v).length ≤ RustLiterals.pages bodyBytes * 65536 ∧
      (bodyBytes.drop (off - 1024)).take (utf8 v).length = utf8 v :=
  ⟨quoted ok tail, RustLiterals.literal_bytes built present codeBefore codeAfter dataBefore dataAfter⟩

example : token ['"', 'a'] = none ∧ token ['"', '\\'] = none ∧
    token ['"', '\\', 'x', '"'] = none := by decide

#print axioms quoted
#print axioms literal_bytes
end CoreBytes.Codec.RustToken
