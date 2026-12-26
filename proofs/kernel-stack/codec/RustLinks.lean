/- Append after the signature reader lemmas in Headers.lean. Model the
   ten-function scalar import path of src/wasm.rs, with no print, owned
   adapters or extension groups. Assume the reviewed intern_type order,
   successful byte writes and the ASCII spellings below. The type table
   may grow at the end. No claim about host behavior or a whole module. -/
namespace CoreBytes.Codec.RustLinks

set_option maxRecDepth 8192
set_option maxHeartbeats 4000000

-- The first three entries serve binary, unary and contract failure.
-- Clone reuses the unary signature. Function and type indices differ.
def base : List Sig :=
  [([126, 126], some 126), ([126], some 126), ([127], none),
   ([127, 127], some 126), ([126, 126], some 127)]

private def fields : List (String × Nat) :=
  [("spx_add", 0), ("spx_sub", 0), ("spx_mul", 0), ("spx_div", 0), ("spx_rem", 0),
   ("spx_neg", 1), ("spx_contract_fail", 2), ("spx_string_new", 3),
   ("spx_string_eq", 4), ("spx_string_clone", 1)]

private def ascii (s : String) : Bytes := s.toList.map Char.toNat

private def functionImport (entry : String × Nat) : Bytes :=
  KernelStack.vec (ascii "env") ++ KernelStack.vec (ascii entry.1) ++
    [0] ++ KernelStack.count entry.2

private def encode (entries : List (String × Nat)) : Bytes :=
  KernelStack.count entries.length ++ entries.flatMap functionImport

def importPayload : Bytes := encode fields

/-- Both payloads must be exhausted. The independent import reader
    checks the module name env and the function kind on every row. -/
def resolve (types imports : Bytes) (i : Nat) : Option (Bytes × Sig) := do
  let table ← complete (items signature) types
  let functions ← complete (items importSpec) imports
  let (field, index) ← functions[i]?
  let sig ← table[index]?
  return (field, sig)

theorem import_payload :
    complete (items importSpec) importPayload =
      some (fields.map fun row => (ascii row.1, row.2)) := by decide +kernel

theorem type_payload {extra : List Sig} {types : Bytes}
    (encoded : typeBytes (base ++ extra) = some types) :
    complete (items signature) types = some (base ++ extra) :=
  typeRead encoded

theorem linked {extra : List Sig} {types : Bytes}
    (encoded : typeBytes (base ++ extra) = some types) :
    resolve types importPayload 7 =
        some ("spx_string_new".toList.map Char.toNat, ([127, 127], some 126)) ∧
    resolve types importPayload 8 =
        some ("spx_string_eq".toList.map Char.toNat, ([126, 126], some 127)) ∧
    resolve types importPayload 9 =
        some ("spx_string_clone".toList.map Char.toNat, ([126], some 126)) := by
  simp only [resolve, type_payload encoded, import_payload]
  exact ⟨rfl, rfl, rfl⟩

-- A bad module name or kind on an earlier import invalidates the whole
-- payload, even when the requested string import itself is untouched.
example : complete (items importSpec) (importPayload.set 2 120) = none := by decide
example : complete (items importSpec) (importPayload.set 13 1) = none := by decide
example : complete (items importSpec) (importPayload ++ [0]) = none := by decide +kernel

-- A valid function entry may still reference an absent or incorrect
-- type. Resolve the actual index instead of inferring it from the name.
private def changed (index : Nat) : Option (Bytes × Sig) := do
  let types ← typeBytes base
  resolve types (encode (fields.set 7 ("spx_string_new", index))) 7

example : changed 5 = none := by decide +kernel
example : changed 1 = some (ascii "spx_string_new", ([126], some 126)) := by decide +kernel

#print axioms import_payload
#print axioms type_payload
#print axioms linked
end CoreBytes.Codec.RustLinks
