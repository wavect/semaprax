/- Scalar Core Wasm section payloads. Function declarations use type indices,
   so the index proof also reconstructs each declaration from the type table. -/
namespace CoreBytes.Codec

private theorem completeItems {α β : Type} (read : Reader β) (emit : α → Bytes) (view : α → β)
    (xs : List α) (bound : xs.length < 4294967296)
    (nonempty : ∀ x, 0 < (emit x).length)
    (ok : ∀ x ∈ xs, ∀ rest, read (emit x ++ rest) = some (view x, rest)) :
    complete (items read) (KernelStack.count xs.length ++ xs.flatMap emit) =
      some (xs.map view) := by
  have bytes : xs.length ≤ (xs.flatMap emit).length := by
    clear bound ok
    induction xs with
    | nil => exact Nat.le_refl _
    | cons x xs ih =>
      rw [List.length_cons, List.flatMap_cons, List.length_append]
      have := nonempty x
      omega
  have decoded := readItems readU32 read emit view xs [] bound bytes ok
  rw [List.append_nil] at decoded
  simp [complete, decoded]

private def sigBytes (s : Sig) : Bytes :=
  96 :: (KernelStack.vec s.1 ++ KernelStack.vec s.2.toList)

private def validSig (s : Sig) : Bool :=
  s.1.length < 4294967296 && s.1.all lane && s.2.toList.all lane

def typeBytes (table : List Sig) : Option Bytes :=
  if table.length < 4294967296 ∧ table.all validSig then
    some (KernelStack.count table.length ++ table.flatMap sigBytes)
  else none

private theorem sigRead (s : Sig) (tail : Bytes) (h : validSig s = true) :
    signature (sigBytes s ++ tail) = some (s, tail) := by
  have size : s.2.toList.length ≤ 1 := by cases s.2 <;> simp
  have result := readVector readU32 s.2.toList tail (by omega)
  simp only [validSig, Bool.and_eq_true, decide_eq_true_eq] at h
  have params := readVector readU32 s.1 (KernelStack.vec s.2.toList ++ tail) h.1.1
  simp only [sigBytes, List.cons_append, List.append_assoc, signature, params,
    Option.bind_eq_bind, Option.bind_some, result]
  simp [guard, h.1.2, h.2, size]

theorem typeRead {table raw} (h : typeBytes table = some raw) :
    complete (items signature) raw = some table := by
  unfold typeBytes at h
  split at h
  · rename_i valid
    cases Option.some.inj h
    simpa using completeItems signature sigBytes id table valid.1 (by simp [sigBytes])
      (fun s mem tail => sigRead s tail (List.all_eq_true.mp valid.2 s mem))
  · contradiction

def importBytes : Bytes := KernelStack.imports

theorem importRead : complete (items importSpec) importBytes = some imports := by decide

private def indexOfSig (table : List Sig) (s : Sig) : Bytes := KernelStack.count (table.idxOf s)

def indexBytes (table declared : List Sig) : Option Bytes :=
  if table.length < 4294967296 ∧ declared.length < 4294967296 ∧
      declared.all (fun s => s ∈ table) then
    some (KernelStack.count declared.length ++ declared.flatMap (indexOfSig table))
  else none

private theorem resolveIndices (table declared : List Sig) (present : ∀ s ∈ declared, s ∈ table) :
    (declared.map (fun s => table.idxOf s)).mapM (fun i => table[i]?) = some declared := by
  induction declared with
  | nil => rfl
  | cons s ss ih =>
    have pos := List.idxOf_lt_length_of_mem (present s List.mem_cons_self)
    have lookup : table[table.idxOf s]? = some s := by
      rw [List.getElem?_eq_getElem pos, List.getElem_idxOf]
    have rest := ih (fun t mem => present t (List.mem_cons_of_mem _ mem))
    simp [List.mapM_cons, lookup, rest]

theorem indexRead {table declared raw} (h : indexBytes table declared = some raw) :
    ∃ ids, complete (items u32) raw = some ids ∧
      ids.mapM (fun i => table[i]?) = some declared := by
  unfold indexBytes at h
  split at h
  · rename_i valid
    cases Option.some.inj h
    have present : ∀ s ∈ declared, s ∈ table := by simpa using valid.2.2
    refine ⟨_, ?_, resolveIndices table declared present⟩
    apply completeItems u32 (indexOfSig table) (fun s => table.idxOf s) declared valid.2.1
    · intro s
      unfold indexOfSig KernelStack.count
      rw [KernelStack.unsigned]
      split <;> simp
    · intro s mem tail
      exact readU32 _ tail (Nat.lt_trans (List.idxOf_lt_length_of_mem (present s mem)) valid.1)
  · contradiction

def exportBytes (entry : Nat) : Option Bytes :=
  if entry < 4294967296 then
    some (1 :: (KernelStack.ascii "semaprax_main" ++ 0 :: KernelStack.count entry))
  else none

theorem exportRead {entry raw} (h : exportBytes entry = some raw) :
    complete exported raw = some entry := by
  unfold exportBytes at h
  split at h
  · rename_i bound
    cases Option.some.inj h
    have index := readU32 entry [] bound
    rw [List.append_nil] at index
    have name (tail : Bytes) : vector (KernelStack.ascii "semaprax_main" ++ tail) =
        some ("semaprax_main".toList.map Char.toNat, tail) :=
      readVector readU32 _ tail (by decide)
    have one (tail : Bytes) : u32 (1 :: tail) = some (1, tail) := rfl
    simp [complete, exported, one, name, guard, KernelStack.count, index]
  · contradiction

example : typeBytes [([126,127], some 127), ([], none)] =
    some [2,96,2,126,127,1,127,96,0,0] := by decide
example : typeBytes [([125], none)] = none := by decide
example : typeBytes [([], some 128)] = none := by decide
example : indexBytes [mainSig] [mainSig, mainSig] = some [2,0,0] := by decide
example : indexBytes [] [mainSig] = none := by decide
example : exportBytes 4294967296 = none := by decide
example : (exportBytes 4294967295).bind (complete exported) = some 4294967295 := by decide

end CoreBytes.Codec
