/- Raw Wasm string data segment. Each key is the literal's UTF-8 bytes.
   The proofs apply to arbitrary byte lists, including embedded zeroes.
   The model starts after encoding and assumes one active segment in a
   fresh zeroed memory32. It does not model module decoding or host calls. -/
namespace RawLiterals

abbrev Bytes := List UInt8

def base : Nat := 1024
def pageSize : Nat := 65536
def limit : Nat := 2 ^ 32

-- The exclusive end must itself fit in u32, even at an empty final slice.
def pages (n : Nat) : Nat := (base + n + (pageSize - 1)) / pageSize
def layout (n : Nat) : Option Nat :=
  if n ≤ limit - 1 - base then some (pages n) else none

theorem layout_spec (n p : Nat) :
    layout n = some p ↔ base + n < limit ∧ p = pages n := by
  have guard : n ≤ limit - 1 - base ↔ base + n < limit := by
    unfold limit base
    omega
  by_cases fits : base + n < limit
  · rw [layout, ite_eq_left (guard.mpr fits), Option.some.injEq]
    exact ⟨fun h => ⟨fits, h.symm⟩, fun h => h.2.symm⟩
  · rw [layout, ite_eq_right (mt guard.mp fits)]
    exact ⟨fun h => (by cases h), fun h => False.elim (fits h.1)⟩

theorem overflow (n : Nat) : layout n = none ↔ limit ≤ base + n := by
  unfold layout
  split
  · exact ⟨fun h => (by cases h), fun h => by unfold limit base at *; omega⟩
  · exact ⟨fun _ => by unfold limit base at *; omega, fun _ => rfl⟩

theorem pages_suffice (n : Nat) : base + n ≤ pages n * pageSize := by
  unfold pages base pageSize
  omega

theorem minimum_pages {n p : Nat} (accepted : layout n = some p) :
    base + n < limit ∧ 1 ≤ p ∧ p ≤ 65536 ∧ base + n ≤ p * pageSize ∧
    ∀ q : Nat, base + n ≤ q * pageSize → p ≤ q := by
  obtain ⟨fits, rfl⟩ := (layout_spec n p).mp accepted
  refine ⟨fits, ?_, ?_, pages_suffice n, ?_⟩
  all_goals unfold pages base pageSize limit at * <;> omega

def memory (data : Bytes) : Bytes :=
  List.replicate base 0 ++ data ++
    List.replicate (pages data.length * pageSize - (base + data.length)) 0

theorem memory_size (data : Bytes) : (memory data).length = pages data.length * pageSize := by
  simp only [memory, List.length_append, List.length_replicate]
  exact Nat.add_sub_of_le (pages_suffice data.length)

structure Table where
  data : Bytes
  offset : Bytes → Option Nat

def empty : Table := ⟨[], fun _ => none⟩

-- A slice has an exact decomposition, so its address remains valid when
-- more bytes are appended. Two keys may share an address if one is empty.
def Stored (data value : Bytes) (addr : Nat) : Prop :=
  ∃ before after : Bytes, data = before ++ value ++ after ∧ addr = base + before.length

def Valid (t : Table) : Prop :=
  base + t.data.length < limit ∧
  ∀ value addr, t.offset value = some addr → Stored t.data value addr

theorem empty_valid : Valid empty := by
  refine ⟨by decide, ?_⟩
  intro _ _ impossible
  cases impossible

def append (t : Table) (value : Bytes) : Table :=
  ⟨t.data ++ value, fun key =>
    if key = value then some (base + t.data.length) else t.offset key⟩

def intern (t : Table) (value : Bytes) : Option (Table × Nat) :=
  match t.offset value with
  | some addr => some (t, addr)
  | none =>
    if base + t.data.length + value.length < limit then
      some (append t value, base + t.data.length)
    else none

theorem reuse {t : Table} {value : Bytes} {addr : Nat} (found : t.offset value = some addr) :
    intern t value = some (t, addr) := by
  rw [intern, found]

theorem fresh_overflow {t : Table} {value : Bytes} (fresh : t.offset value = none) :
    intern t value = none ↔ limit ≤ base + t.data.length + value.length := by
  rw [intern, fresh]
  simp

theorem Stored.extend {data value addr} (stored : Stored data value addr) (more : Bytes) :
    Stored (data ++ more) value addr := by
  obtain ⟨before, after, rfl, rfl⟩ := stored
  exact ⟨before, after ++ more, List.append_assoc _ _ _, rfl⟩

theorem intern_preserves {t u : Table} {value : Bytes} {addr : Nat}
    (valid : Valid t) (ok : intern t value = some (u, addr)) :
    Valid u ∧ u.offset value = some addr ∧
    ∀ key a, t.offset key = some a → u.offset key = some a := by
  unfold intern at ok
  cases found : t.offset value with
  | some pos =>
    rw [found] at ok
    cases ok
    exact ⟨valid, found, fun _ _ h => h⟩
  | none =>
    rw [found] at ok
    by_cases fits : base + t.data.length + value.length < limit
    · simp only [fits, ↓reduceIte] at ok
      cases ok
      refine ⟨⟨?_, ?_⟩, ?_, ?_⟩
      · simpa only [append, List.length_append, Nat.add_assoc] using fits
      · intro key a h
        by_cases same : key = value
        · subst key
          simp only [append, ↓reduceIte, Option.some.injEq] at h
          exact ⟨t.data, [], by simp [append], h.symm⟩
        · simp only [append, same, ↓reduceIte] at h
          exact (valid.2 key a h).extend value
      · simp [append]
      · intro key a h
        have different : key ≠ value := by
          intro same
          rw [same, found] at h
          cases h
        simp [append, different, h]
    · simp [fits] at ok

-- Read the advertised byte count at the absolute address in linear memory.
def Readable (t : Table) (value : Bytes) (addr : Nat) : Prop :=
  base ≤ addr ∧ addr + value.length < limit ∧
  addr + value.length ≤ (memory t.data).length ∧
  ((memory t.data).drop addr).take value.length = value

private theorem read_split (head before value after padding : Bytes) :
    ((head ++ (before ++ value ++ after) ++ padding).drop
      (head.length + before.length)).take value.length = value := by
  have cut := List.drop_left (l₁ := head ++ before) (l₂ := value ++ (after ++ padding))
  simp only [List.append_assoc, List.length_append] at cut ⊢
  rw [cut, List.take_left]

theorem readable {t : Table} {value : Bytes} {addr : Nat}
    (valid : Valid t) (found : t.offset value = some addr) : Readable t value addr := by
  obtain ⟨before, after, split, rfl⟩ := valid.2 value addr found
  have within : base + before.length + value.length ≤ base + t.data.length := by
    rw [split, List.length_append, List.length_append]
    omega
  refine ⟨Nat.le_add_right _ _, Nat.lt_of_le_of_lt within valid.1, ?_, ?_⟩
  · rw [memory_size]
    exact Nat.le_trans within (pages_suffice _)
  · let head : Bytes := List.replicate base 0
    let padding : Bytes :=
      List.replicate (pages t.data.length * pageSize - (base + t.data.length)) 0
    have headLen : head.length = base := List.length_replicate
    change ((head ++ t.data ++ padding).drop (base + before.length)).take value.length = value
    rw [split, ← headLen]
    exact read_split head before value after padding

theorem intern_readable {t u : Table} {value : Bytes} {addr : Nat}
    (valid : Valid t) (ok : intern t value = some (u, addr)) :
    Readable u value addr ∧ intern u value = some (u, addr) ∧
    ∀ key a, t.offset key = some a → Readable u key a := by
  obtain ⟨newValid, here, old⟩ := intern_preserves valid ok
  exact ⟨readable newValid here, reuse here, fun key a h => readable newValid (old key a h)⟩

-- Induct over the literal stream in encounter order, including duplicates.
def collect : Table → List Bytes → Option Table
  | t, [] => some t
  | t, value :: more =>
    match intern t value with
    | none => none
    | some (next, _) => collect next more

theorem collect_preserves {t u : Table} {values : List Bytes}
    (valid : Valid t) (ok : collect t values = some u) :
    Valid u ∧ (∀ key a, t.offset key = some a → u.offset key = some a) ∧
    ∀ key ∈ values, ∃ a, u.offset key = some a := by
  induction values generalizing t with
  | nil =>
    rw [collect] at ok
    cases ok
    exact ⟨valid, fun _ _ h => h, by simp⟩
  | cons value more ih =>
    rw [collect] at ok
    cases h : intern t value with
    | none => rw [h] at ok; cases ok
    | some pair =>
      obtain ⟨next, addr⟩ := pair
      rw [h] at ok
      obtain ⟨validNext, here, old⟩ := intern_preserves valid h
      obtain ⟨validLast, keep, rest⟩ := ih validNext ok
      refine ⟨validLast, fun key a h => keep key a (old key a h), ?_⟩
      intro key member
      rcases List.mem_cons.mp member with rfl | later
      · exact ⟨addr, keep _ _ here⟩
      · exact rest key later

theorem table_readable {values : List Bytes} {t : Table} (ok : collect empty values = some t) :
    ∃ p, layout t.data.length = some p ∧ (memory t.data).length = p * pageSize ∧
    ∀ value ∈ values, ∃ a, t.offset value = some a ∧ Readable t value a := by
  obtain ⟨valid, _, lookup⟩ := collect_preserves empty_valid ok
  refine ⟨pages t.data.length, (layout_spec _ _).mpr ⟨valid.1, rfl⟩, memory_size _, ?_⟩
  intro value member
  obtain ⟨a, found⟩ := lookup value member
  exact ⟨a, found, readable valid found⟩

example : layout 0 = some 1 := rfl
example : layout 64512 = some 1 := rfl
example : layout 64513 = some 2 := rfl
example : layout 65536 = some 2 := rfl
example : layout 4294966271 = some 65536 := rfl
example : layout 4294966272 = none := rfl

example : intern empty [] = some (append empty [], 1024) := rfl
example : intern (append empty [0xc3, 0xa9]) [0] =
    some (append (append empty [0xc3, 0xa9]) [0], 1026) := rfl
example : intern (append empty [0xc3, 0xa9]) [0xc3, 0xa9] =
    some (append empty [0xc3, 0xa9], 1024) := rfl

#print axioms layout_spec
#print axioms minimum_pages
#print axioms overflow
#print axioms empty_valid
#print axioms fresh_overflow
#print axioms intern_preserves
#print axioms intern_readable
#print axioms table_readable
end RawLiterals
