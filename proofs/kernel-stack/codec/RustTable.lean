/- Model of src/wasm.rs StringData::intern, given the literal stream in
   traversal order. Assume UTF-8 bytes, structural equality of byte strings,
   a host usize at least 32 bits wide and successful allocation. The offsets
   function models map lookup only. No traversal, hashing, allocation or
   host import semantics are derived here. -/
namespace CoreBytes.Codec.RustTable

structure Table where
  bytes : Bytes
  offsets : Bytes → Option Nat

def empty : Table := ⟨[], fun _ => none⟩

private def recordEntry (t : Table) (value : Bytes) : Table :=
  ⟨t.bytes ++ value, fun key =>
    if key = value then some (1024 + t.bytes.length) else t.offsets key⟩

/-- A false status models SPX-W116 and returns the pre-call state.
    The exclusive end itself must fit u32. This single bound implies that
    both preceding length checks and the second end(0) also succeed. -/
def intern (t : Table) (value : Bytes) : Bool × Table :=
  match t.offsets value with
  | some _ => (true, t)
  | none =>
    if 1024 + t.bytes.length + value.length < 4294967296 then
      (true, recordEntry t value)
    else (false, t)

/-- A location is a byte slice, not a unique identifier. An empty string
    can occupy the same offset as a later nonempty string. -/
def Valid (t : Table) : Prop :=
  1024 + t.bytes.length < 4294967296 ∧
  ∀ key off, t.offsets key = some off →
    ∃ left right : Bytes, t.bytes = left ++ (key ++ right) ∧ off = 1024 + left.length

inductive History : List Bytes → Table → Prop where
  | start : History [] empty
  | snoc {xs : List Bytes} {t u : Table} {value : Bytes} :
      History xs t → intern t value = (true, u) → History (xs ++ [value]) u

variable {xs : List Bytes} {t u : Table} {value : Bytes} {off : Nat}

theorem empty_valid : Valid empty := by
  simp [Valid, empty]

theorem duplicate (hit : t.offsets value = some off) :
    intern t value = (true, t) := by
  simp [intern, hit]

theorem overflow (miss : t.offsets value = none)
    (large : 4294967296 ≤ 1024 + t.bytes.length + value.length) :
    intern t value = (false, t) := by
  simp [intern, miss, Nat.not_lt.mpr large]

theorem fresh (miss : t.offsets value = none)
    (fits : 1024 + t.bytes.length + value.length < 4294967296) :
    ∃ next, intern t value = (true, next) ∧
      next.bytes = t.bytes ++ value ∧
      next.offsets value = some (1024 + t.bytes.length) ∧
      ∀ key, key ≠ value → next.offsets key = t.offsets key := by
  refine ⟨recordEntry t value, ?_, rfl, ?_, ?_⟩
  · simp [intern, miss, fits]
  · simp [recordEntry]
  · intro key other
    simp [recordEntry, other]

theorem empty_string (valid : Valid t) (miss : t.offsets [] = none) :
    ∃ next, intern t [] = (true, next) ∧ next.bytes = t.bytes ∧
      next.offsets [] = some (1024 + t.bytes.length) := by
  obtain ⟨next, step, data, hit, _⟩ := fresh miss (by simpa using valid.1)
  exact ⟨next, step, by simpa using data, hit⟩

/-- Every old offset is stable even if the new value is a duplicate.
    In both success cases and on refusal the old bytes form a prefix. -/
theorem stable (t : Table) (value : Bytes) :
    let out := (intern t value).2
    (∃ extra, out.bytes = t.bytes ++ extra) ∧
    ∀ key pos, t.offsets key = some pos → out.offsets key = some pos := by
  cases hit : t.offsets value with
  | some pos =>
    rw [duplicate hit]
    exact ⟨⟨[], (List.append_nil _).symm⟩, fun _ _ old => old⟩
  | none =>
    by_cases fits : 1024 + t.bytes.length + value.length < 4294967296
    · obtain ⟨next, step, data, _, other⟩ := fresh hit fits
      rw [step]
      refine ⟨⟨value, data⟩, ?_⟩
      intro key pos old
      have ne : key ≠ value := by
        intro same
        rw [same, hit] at old
        cases old
      exact (other key ne).trans old
    · rw [overflow hit (Nat.le_of_not_lt fits)]
      exact ⟨⟨[], (List.append_nil _).symm⟩, fun _ _ old => old⟩

private theorem success (step : intern t value = (true, u)) :
    ((∃ pos, t.offsets value = some pos) ∧ u = t) ∨
    (1024 + t.bytes.length + value.length < 4294967296 ∧ u = recordEntry t value) := by
  cases lookup : t.offsets value with
  | some pos =>
    rw [duplicate lookup] at step
    exact .inl ⟨⟨pos, by first | rfl | exact lookup⟩, (congrArg Prod.snd step).symm⟩
  | none =>
    by_cases fits : 1024 + t.bytes.length + value.length < 4294967296
    · have eq : intern t value = (true, recordEntry t value) := by simp [intern, lookup, fits]
      rw [eq] at step
      exact .inr ⟨fits, (congrArg Prod.snd step).symm⟩
    · rw [overflow lookup (Nat.le_of_not_lt fits)] at step
      cases step

private theorem preserve (valid : Valid t) (step : intern t value = (true, u)) :
    Valid u := by
  rcases success step with ⟨_, rfl⟩ | ⟨fits, rfl⟩
  · exact valid
  constructor
  · simpa [recordEntry, Nat.add_assoc] using fits
  intro key pos hit
  by_cases same : key = value
  · subst key
    simp [recordEntry] at hit
    exact ⟨t.bytes, [], by simp [recordEntry], hit.symm⟩
  · simp [recordEntry, same] at hit
    obtain ⟨left, right, split, atPos⟩ := valid.2 key pos hit
    exact ⟨left, right ++ value, by simp [recordEntry, split], atPos⟩

theorem history_valid (history : History xs t) : Valid t := by
  induction history with
  | start => exact empty_valid
  | snoc _ step ih => exact preserve ih step

theorem history_domain (history : History xs t) (key : Bytes) :
    key ∈ xs ↔ ∃ pos, t.offsets key = some pos := by
  induction history with
  | start => simp [empty]
  | @snoc xs t u value _ step ih =>
    rw [List.mem_append, List.mem_singleton, ih]
    rcases success step with ⟨known, rfl⟩ | ⟨_, rfl⟩
    · exact ⟨fun h => h.elim id (fun e => e.symm ▸ known), Or.inl⟩
    · by_cases same : key = value
      · simp [recordEntry, same]
      · simp [recordEntry, same]

theorem retrieve (history : History xs t) (member : value ∈ xs) :
    ∃ off, t.offsets value = some off ∧ 1024 ≤ off ∧
      off + value.length ≤ 1024 + t.bytes.length ∧ 1024 + t.bytes.length < 4294967296 ∧
      (t.bytes.drop (off - 1024)).take value.length = value := by
  have valid := history_valid history
  obtain ⟨pos, hit⟩ := (history_domain history value).mp member
  obtain ⟨left, right, split, atPos⟩ := valid.2 value pos hit
  refine ⟨pos, hit, by omega, ?_, valid.1, ?_⟩
  · rw [split, List.length_append, List.length_append]
    omega
  · have index : pos - 1024 = left.length := by omega
    rw [index, split, List.drop_left, List.take_left]

#print axioms empty_valid
#print axioms duplicate
#print axioms overflow
#print axioms fresh
#print axioms stable
#print axioms empty_string
#print axioms history_valid
#print axioms history_domain
#print axioms retrieve

end CoreBytes.Codec.RustTable
