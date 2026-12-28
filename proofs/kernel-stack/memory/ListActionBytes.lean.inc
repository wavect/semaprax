namespace FrameMemory.ListExport

-- The recurring write consumes the low byte first. This pointwise formula
-- holds for arbitrary old bytes, including stores overlapping older ones.
private theorem written_byte (n : Nat) (m : Bytes) (p x i : Nat)
    (inside : p ≤ i ∧ i < p + n) :
    (ListUncons.write n m p x i).val = (x / 256 ^ (i - p)) % 256 := by
  induction n generalizing m p x with
  | zero => omega
  | succ n ih =>
    rw [ListUncons.write]
    by_cases first : i = p
    · subst i
      rw [ListUncons.untouched n _ (p + 1) _ p (by omega)]
      simp only [ListUncons.put, ↓reduceIte, Nat.sub_self, Nat.pow_zero, Nat.div_one]
    · have shift : i - p = (i - (p + 1)) + 1 := by omega
      rw [ih _ (p + 1) _ (by omega), Nat.div_div_eq_div_mul, shift,
        Nat.pow_succ, Nat.mul_comm 256 (256 ^ (i - (p + 1)))]

-- All widths, including i32.store and i64.store. Outside the new interval
-- the newest-first lookup must still observe the original log.
private theorem memory_store (ws : List Write) (n p x : Nat) :
    memory (⟨p, n, x⟩ :: ws) = ListUncons.write n (memory ws) p x := by
  funext i
  apply Fin.ext
  change byteAt (⟨p, n, x⟩ :: ws) i % 256 = _
  rw [byteAt]
  change (if p ≤ i ∧ i < p + n then (x / 256 ^ (i - p)) % 256
          else byteAt ws i) % 256 = _
  by_cases inside : p ≤ i ∧ i < p + n
  · rw [ite_eq_left inside, Nat.mod_mod, written_byte n _ p x i inside]
  · rw [ite_eq_right inside]
    exact congrArg Fin.val (ListUncons.untouched n (memory ws) p x i (by omega)).symm

private theorem read_memory (ws : List Write) (n p : Nat) :
    readLE ws n p = ListUncons.read n (memory ws) p := by
  induction n generalizing p with
  | zero => rfl
  | succ n ih => rw [readLE, ListUncons.read, ih]

-- The head and tail loads see the exact prefix of stores already performed.
-- This equality of memory functions does not need a non-aliasing assumption.
private theorem result_memory (ws : List Write) (b p : Nat) :
    memory (resultLog ws b p) = ListUncons.resultBytes (memory ws) b p := by
  by_cases nil : p = 0
  · simp only [resultLog, ListUncons.resultBytes, ite_eq_left nil, emptyLog,
      ListUncons.clearFrame, memory_store]
  · simp only [resultLog, ListUncons.resultBytes, ite_eq_right nil, headLog, tagLog,
      emptyLog, ListUncons.withHead, ListUncons.tagged, ListUncons.clearFrame,
      memory_store, read_memory]

end FrameMemory.ListExport
