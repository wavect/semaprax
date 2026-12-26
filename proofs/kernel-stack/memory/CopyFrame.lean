import Frame

/-!
  Standalone model for #3067. Assume exclusive access to a caller-designated
  frame, immutable page count, a memory32 base already computed, and no
  interleaving writes. Assume the closed layouts below and already evaluated
  i64 bit patterns. The record uses declaration order. The sum uses the
  prelude's case order, a little-endian i32 tag, four padding bytes and at
  most one i64 payload. Alignment is a layout assumption, not a trap guard.

  Initial bytes are arbitrary, including the image after a private carrier
  fill. This models field stores and final tag publication, not that fill.
  Readiness is ghost evidence for this particular live frame, never inferred
  from stale bytes. A missed bound is a proof refusal. No decoder, emitted
  code, allocation, trap, status, cleanup, source evaluation or receipt claim.
-/
namespace FrameMemory.CopyFrame

abbrev Word := BitVec 64
abbrev Base := BitVec 32

def first (p : Base) : Slot := ⟨⟨p.toNat, p.toNat + 8⟩, p, 0⟩
def second (p : Base) : Slot := ⟨⟨p.toNat + 8, p.toNat + 16⟩, p, 8⟩

abbrev Admitted (pages : Nat) (f : Frame) (p : Base) : Prop :=
  pages ≤ 65536 ∧ f.first ≤ p.toNat ∧ p.toNat + 16 ≤ f.stop ∧ f.stop ≤ pages * 65536

variable {pages : Nat} {f : Frame} {p : Base}

-- Rewrite the entire guard. Simplifying with h alone splits its conjunction.
private theorem admitted_true (h : Admitted pages f p) : Admitted pages f p = True :=
  propext ⟨fun _ => trivial, fun _ => h⟩

theorem layout (h : Admitted pages f p) :
    Fits pages (first p) ∧ Fits pages (second p) ∧ Apart (first p) (second p) := by
  obtain ⟨_, _, _, _⟩ := h
  simp only [Fits, Apart, first, second, Slot.addr,
    show (0 : BitVec 32).toNat = 0 by decide, show (8 : BitVec 32).toNat = 8 by decide]
  omega

theorem bounds (h : Admitted pages f p) {i : Nat} (hi : i < 16) :
    f.first ≤ p.toNat + i ∧ p.toNat + i < f.stop ∧
    p.toNat + i < pages * 65536 ∧ p.toNat + i < 4294967296 := by
  obtain ⟨_, _, _, _⟩ := h
  omega

/-- Neither a partially initialized record nor a sum awaiting its tag may be read. -/
structure Image where
  bytes : Bytes
  published : Bool
  payloadLive : Bool

def pending (m : Bytes) : Image := ⟨m, false, false⟩

/-- A missing field denotes a failed initializer. A completed first store
    remains private if the second initializer fails. -/
def record (pages : Nat) (f : Frame) (p : Base) (m : Bytes)
    (x y : Option Word) : Image :=
  if Admitted pages f p then
    match x with
    | none => pending m
    | some a =>
      let m₁ := (store pages (first p) a m).2
      match y with
      | none => pending m₁
      | some b => ⟨(store pages (second p) b m₁).2, true, true⟩
  else pending m

def project (pages : Nat) (f : Frame) (p : Base) (s : Image) : Option (Word × Word) :=
  if Admitted pages f p ∧ s.published = true ∧ s.payloadLive = true then do
    let x ← load pages (first p) s.bytes
    let y ← load pages (second p) s.bytes
    return (x, y)
  else none

theorem record_round_trip (h : Admitted pages f p) (x y : Word) (m : Bytes) :
    project pages f p (record pages f p m (some x) (some y)) = some (x, y) := by
  obtain ⟨ha, hb, apart⟩ := layout h
  obtain ⟨hx, hy⟩ := two_fields ha hb apart x y m
  simp [record, project, admitted_true h, hx, hy]

theorem record_failure (h : Admitted pages f p) (x : Word) (y : Option Word) (m : Bytes) :
    record pages f p m none y = pending m ∧
    project pages f p (record pages f p m none y) = none ∧
    record pages f p m (some x) none = pending (store pages (first p) x m).2 ∧
    project pages f p (record pages f p m (some x) none) = none := by
  simp [record, project, pending, admitted_true h]

theorem record_away (h : Admitted pages f p) (x y : Option Word) (m : Bytes) (i : Nat)
    (away : i < p.toNat ∨ p.toNat + 16 ≤ i) :
    (record pages f p m x y).bytes i = m i := by
  obtain ⟨ha, hb, _⟩ := layout h
  have a : i < (first p).frame.first ∨ (first p).frame.stop ≤ i := by
    simp only [first]; omega
  have b : i < (second p).frame.first ∨ (second p).frame.stop ≤ i := by
    simp only [second]; omega
  cases x <;> cases y <;>
    simp [record, pending, admitted_true h, byte_isolation ha _ _ i a, byte_isolation hb _ _ i b]

/-- Unroll exactly the existing load's byte expression to reason about an
    unrelated four-byte store. Definitional equality is checked in load_view. -/
private def little : Nat → Bytes → Nat → Nat
  | 0, _, _ => 0
  | n + 1, m, q => (m q).val + 256 * little n m (q + 1)

private theorem load_view {s : Slot} (ok : Fits pages s) (m : Bytes) :
    load pages s m = some (BitVec.ofNat 64 (little 8 m s.addr)) := by
  change (if Fits pages s then some (BitVec.ofNat 64 (little 8 m s.addr)) else none) = _
  exact ite_eq_left ok

/-- Store the i32 representation of exactly 0 or 1. No padding write. -/
def putTag (p : Base) (tag : Bool) (m : Bytes) : Bytes := fun i =>
  if i = p.toNat then (if tag then 1 else 0)
  else if p.toNat < i ∧ i < p.toNat + 4 then 0 else m i

def tagAt (p : Base) (m : Bytes) := little 4 m p.toNat

theorem tag_round_trip (p : Base) (tag : Bool) (m : Bytes) :
    tagAt p (putTag p tag m) = (if tag then 1 else 0) := by
  have low : (putTag p tag m p.toNat).val = (if tag then 1 else 0) := by
    cases tag <;> simp [putTag]
  have high (i : Nat) (lo : p.toNat < i) (hi : i < p.toNat + 4) :
      putTag p tag m i = 0 := by
    rw [putTag, ite_eq_right (by omega), ite_eq_left ⟨lo, hi⟩]
  simp only [tagAt, little, low,
    high (p.toNat + 1) (by omega) (by omega),
    high (p.toNat + 1 + 1) (by omega) (by omega),
    high (p.toNat + 1 + 1 + 1) (by omega) (by omega)]
  simp

private theorem little_after (n : Nat) (tag : Bool) (m : Bytes) (q : Nat)
    (after : p.toNat + 4 ≤ q) :
    little n (putTag p tag m) q = little n m q := by
  induction n generalizing q with
  | zero => rfl
  | succ n ih =>
    rw [little, little, ih (q + 1) (by omega)]
    rw [putTag, ite_eq_right (by omega), ite_eq_right (by omega)]

private theorem payload_after (ok : Fits pages (second p)) (tag : Bool) (m : Bytes) :
    load pages (second p) (putTag p tag m) = load pages (second p) m := by
  rw [load_view ok, load_view ok, little_after]
  change p.toNat + 4 ≤ p.toNat + 8
  omega

inductive Family where
  | option | result

inductive Value where
  | absent
  | present (x : Word)
  | ok (x : Word)
  | err (x : Word)

def Value.family : Value → Family
  | .absent | .present _ => .option
  | .ok _ | .err _ => .result

def Value.tag : Value → Bool
  | .absent | .ok _ => false
  | .present _ | .err _ => true

def Value.payload : Value → Option Word
  | .absent => none
  | .present x | .ok x | .err x => some x

/-- The state just before publication. A failing initializer has no value
    and cannot reach the tag write. -/
def stage (pages : Nat) (f : Frame) (p : Base) (m : Bytes) (v : Option Value) : Image :=
  if Admitted pages f p then
    match v.bind Value.payload with
    | none => pending m
    | some x => ⟨(store pages (second p) x m).2, false, true⟩
  else pending m

def construct (pages : Nat) (f : Frame) (p : Base) (m : Bytes) (v : Option Value) : Image :=
  if Admitted pages f p then
    match v with
    | none => pending m
    | some val =>
      let s := stage pages f p m (some val)
      ⟨putTag p val.tag s.bytes, true, s.payloadLive⟩
  else pending m

/-- The caller supplies the static family. Only a selected, initialized
    payload allows a load. An outer none denotes no authorized observation. -/
def observe (pages : Nat) (f : Frame) (p : Base) (k : Family) (s : Image) : Option Value :=
  if Admitted pages f p ∧ s.published = true then
    let payload := fun (ctor : Word → Value) =>
      if s.payloadLive then (load pages (second p) s.bytes).map ctor else none
    match k, tagAt p s.bytes with
    | .option, 0 => some .absent
    | .option, 1 => payload Value.present
    | .result, 0 => payload Value.ok
    | .result, 1 => payload Value.err
    | _, _ => none
  else none

theorem sum_round_trip (h : Admitted pages f p) (v : Value) (m : Bytes) :
    observe pages f p v.family (construct pages f p m (some v)) = some v := by
  have hb := (layout h).2.1
  cases v <;> simp [construct, stage, pending, observe, admitted_true h, Value.payload, Value.family,
    Value.tag, tag_round_trip, payload_after hb, (load_store hb _ _).2]

theorem unpublished (k : Family) (v : Option Value) (m : Bytes) :
    observe pages f p k (stage pages f p m v) = none ∧
    construct pages f p m none = pending m ∧
    observe pages f p k (construct pages f p m none) = none := by
  by_cases h : Admitted pages f p
  · cases e : v.bind Value.payload <;> simp [stage, construct, pending, observe, admitted_true h, e]
  · simp [stage, construct, pending, observe, h]

theorem invalid_tag (k : Family) (s : Image) (bad : 2 ≤ tagAt p s.bytes) :
    observe pages f p k s = none := by
  obtain ⟨n, hn⟩ := Nat.exists_eq_add_of_le bad
  have high : tagAt p s.bytes = Nat.succ (Nat.succ n) := by omega
  cases k <;> simp [observe, high]

theorem missing_payload (m : Bytes) :
    observe pages f p .option ⟨putTag p true m, true, false⟩ = none ∧
    observe pages f p .result ⟨putTag p true m, true, false⟩ = none ∧
    observe pages f p .result ⟨putTag p false m, true, false⟩ = none := by
  simp [observe, tag_round_trip]

theorem inactive (h : Admitted pages f p) (m : Bytes) (i : Nat) (after : p.toNat + 4 ≤ i) :
    observe pages f p .option (construct pages f p m (some .absent)) = some .absent ∧
    (construct pages f p m (some .absent)).bytes i = m i := by
  refine ⟨sum_round_trip h .absent m, ?_⟩
  simp [construct, stage, pending, Value.payload, admitted_true h, putTag, show i ≠ p.toNat by omega,
    show ¬ i < p.toNat + 4 by omega]

/-- The gap from +4 to +8 is preserved even for an active payload. -/
theorem sum_away (h : Admitted pages f p) (v : Option Value) (m : Bytes) (i : Nat)
    (away : i < p.toNat ∨ (p.toNat + 4 ≤ i ∧ i < p.toNat + 8) ∨ p.toNat + 16 ≤ i) :
    (construct pages f p m v).bytes i = m i := by
  have hb := (layout h).2.1
  have b : i < (second p).frame.first ∨ (second p).frame.stop ≤ i := by
    simp only [second]; omega
  have ht : ∀ t m, putTag p t m i = m i := by
    intro t bytes
    rw [putTag, ite_eq_right (by omega), ite_eq_right (by omega)]
  cases v with
  | none => simp [construct, pending]
  | some val =>
    cases val <;> simp [construct, stage, admitted_true h, Value.payload, pending, ht, byte_isolation hb _ _ i b]

theorem out_of_bounds (bad : ¬Admitted pages f p) (x y : Option Word) (v : Option Value)
    (m : Bytes) (k : Family) (s : Image) :
    record pages f p m x y = pending m ∧ stage pages f p m v = pending m ∧
    construct pages f p m v = pending m ∧ project pages f p s = none ∧
    observe pages f p k s = none := by
  simp [record, stage, construct, project, observe, bad]

#print axioms layout
#print axioms bounds
#print axioms record_round_trip
#print axioms record_failure
#print axioms record_away
#print axioms tag_round_trip
#print axioms sum_round_trip
#print axioms unpublished
#print axioms invalid_tag
#print axioms missing_payload
#print axioms inactive
#print axioms sum_away
#print axioms out_of_bounds

end FrameMemory.CopyFrame
