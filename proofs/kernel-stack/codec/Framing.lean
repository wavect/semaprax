/- Round trips at byte and element boundaries of the scalar Core Wasm module.
   Every reader must return the original suffix, even if it is malformed. -/
namespace CoreBytes.Codec

section
variable (readLen : ∀ (n : Nat) (tail : Bytes), n < 4294967296 →
  u32 (KernelStack.unsigned 5 n ++ tail) = some (n, tail))

include readLen in
theorem readVector (body tail : Bytes) (bound : body.length < 4294967296) :
    vector (KernelStack.vec body ++ tail) = some (body, tail) := by
  simp only [KernelStack.vec, KernelStack.count, List.append_assoc, vector, readLen _ _ bound,
    Option.bind_eq_bind, Option.bind_some, List.take_left, List.drop_left]
  simp [guard]

include readLen in
theorem readFramedSection (tag : Nat) (body tail : Bytes) (bound : body.length < 4294967296) :
    readSection tag (KernelStack.frameSection tag body ++ tail) = some (body, tail) := by
  simp [KernelStack.frameSection, readSection, guard, readVector readLen body tail bound]

-- The element decoder may return a projection, e.g. a function signature
-- instead of its bytes. Require its specification only for the emitted items.
theorem readCountItems {α β : Type} (read : Reader β) (emit : α → Bytes) (view : α → β)
    (xs : List α) (tail : Bytes)
    (ok : ∀ x ∈ xs, ∀ rest, read (emit x ++ rest) = some (view x, rest)) :
    countItems read xs.length (xs.flatMap emit ++ tail) = some (xs.map view, tail) := by
  induction xs with
  | nil => rfl
  | cons x xs ih =>
    have head := ok x List.mem_cons_self (xs.flatMap emit ++ tail)
    have rest := ih (fun y mem => ok y (List.mem_cons_of_mem _ mem))
    simp only [List.length_cons, List.flatMap_cons, List.append_assoc, countItems,
      head, Option.bind_eq_bind, Option.bind_some, rest, List.map_cons]
    rfl

-- The decoder's byte budget must hold before appending any unrelated suffix.
include readLen in
theorem readItems {α β : Type} (read : Reader β) (emit : α → Bytes) (view : α → β)
    (xs : List α) (tail : Bytes)
    (bound : xs.length < 4294967296) (bytes : xs.length ≤ (xs.flatMap emit).length)
    (ok : ∀ x ∈ xs, ∀ rest, read (emit x ++ rest) = some (view x, rest)) :
    items read (KernelStack.count xs.length ++ xs.flatMap emit ++ tail) =
      some (xs.map view, tail) := by
  have fits : xs.length ≤ (xs.flatMap emit ++ tail).length := by
    rw [List.length_append]
    omega
  simp only [KernelStack.count, List.append_assoc, items, readLen _ _ bound,
    Option.bind_eq_bind, Option.bind_some]
  simp only [guard, fits, ite_true]
  exact readCountItems read emit view xs tail ok

include readLen in
theorem readVectors (xs : List Bytes) (tail : Bytes)
    (bound : xs.length < 4294967296) (sizes : ∀ x ∈ xs, x.length < 4294967296) :
    items vector (KernelStack.count xs.length ++ xs.flatMap KernelStack.vec ++ tail) =
      some (xs, tail) := by
  have bytes : xs.length ≤ (xs.flatMap KernelStack.vec).length := by
    clear bound sizes
    induction xs with
    | nil => exact Nat.le_refl _
    | cons x xs ih =>
      have pos : 0 < (KernelStack.vec x).length := by
        unfold KernelStack.vec KernelStack.count
        rw [KernelStack.unsigned]
        split <;> simp
      rw [List.length_cons, List.flatMap_cons, List.length_append]
      omega
  simpa using readItems readLen vector KernelStack.vec id xs tail bound bytes
    (fun x mem rest => readVector readLen x rest (sizes x mem))
end

example : readSection 1 (KernelStack.frameSection 1 [] ++ [255]) = some ([], [255]) := by decide
example : readSection 2 (KernelStack.frameSection 1 [] ++ [255]) = none := by decide
-- At 128 bytes the count expands to a second limb. Check both lengths
-- against literal prefixes independently of the encoder.
set_option maxRecDepth 2048 in
example : vector ([127] ++ List.replicate 127 9 ++ [255]) =
    some (List.replicate 127 9, [255]) := by decide
set_option maxRecDepth 2048 in
example : vector ([128,1] ++ List.replicate 128 9 ++ [0,255]) =
    some (List.replicate 128 9, [0,255]) := by decide
set_option maxRecDepth 2048 in
example : vector (KernelStack.vec (List.replicate 128 9) ++ [0,255]) =
    some (List.replicate 128 9, [0,255]) := by decide
example : vector [127,0,1] = none := by decide
example : vector [128,1,0,1] = none := by decide
example : vector [128,0,1] = none := by decide
example : items vector [0,255] = some ([], [255]) := by decide
example : vector [3,0,1] = none := by decide
example : items vector [2,0,1,7,255] = some ([[],[7]], [255]) := by decide
example : items vector [2,0] = none := by decide
example : items vector [2,0,1] = none := by decide

end CoreBytes.Codec
