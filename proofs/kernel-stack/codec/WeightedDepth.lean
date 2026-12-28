/- Join with weighted_depth.py. Scalar global 0, the existing seven-import
   machine and the depth import's throwing behavior. Units come from the
   caller. No claim about the HIR estimate, native stack space, other global
   layouts, placement of the fragments, or whole-module admission. -/
namespace CoreBytes.Codec.WeightedDepth

def prologue (u : Nat) : List Op :=
  [.globalGet, .c32 u, .simple 0x6a, .globalSet,
   .globalGet, .c32 256, .simple 0x4b, .branch none [.c32 18, .call 6, .simple 0] []]

def epilogue (u : Nat) : List Op := [.globalGet, .c32 u, .simple 0x6b, .globalSet]

def entryBytes (u : Nat) : Bytes :=
  [35, 0, 65] ++ (KernelStack.signed 5 u ++
    [106, 36, 0, 35, 0, 65, 128, 2, 75, 4, 64, 65, 18, 16, 6, 0, 11])

def exitBytes (u : Nat) : Bytes :=
  [35, 0, 65] ++ (KernelStack.signed 5 u ++ [107, 36, 0])

def resetBytes : Bytes := [65, 0, 36, 0]

-- Both fragments get global zero and push the same signed i32 immediate.
private theorem frame {k u : Nat} {ops : List Op} {suffix : Bytes} (bound : u ≤ 256)
    (tail : stream k ops = some suffix) :
    stream (k + 2) (.globalGet :: .c32 u :: ops) =
      some ([35, 0, 65] ++ (KernelStack.signed 5 u ++ suffix)) := by
  have fit : -2147483648 ≤ (u : Int) ∧ (u : Int) < 2147483648 := by omega
  have operand : atom (.c32 u) = some (65, KernelStack.signed 5 u) := by
    rw [atom, ite_eq_left fit]
  have front : opcode (stream k) (.c32 u) = some (65 :: KernelStack.signed 5 u) := by
    simp only [opcode, operand] <;> rfl
  have mid : stream (k + 1) (.c32 u :: ops) =
      some (65 :: (KernelStack.signed 5 u ++ suffix)) := by
    rw [stream, front, tail] <;> rfl
  rw [stream, mid] <;> rfl

theorem encoded (u : Nat) (bound : u ≤ 256) :
    stream 12 (prologue u) = some (entryBytes u) ∧
    stream 6 (epilogue u) = some (exitBytes u) := by
  constructor
  · unfold prologue entryBytes
    apply frame (k := 10) bound
    rfl
  · unfold epilogue exitBytes
    apply frame (k := 4) bound
    rfl

/-- The independent instruction reader consumes exactly the fragment and
    its delimiter (else or end), preserving every byte after the delimiter.
    This is not the full function reader, which still checks unit one. -/
theorem decoded (u : Nat) (bound : u ≤ 256) :
    Decodes (prologue u) (entryBytes u) ∧ Decodes (epilogue u) (exitBytes u) ∧
    Decodes [.c32 0, .globalSet] resetBytes := by
  have reads : Reads := ⟨readU32, read32, read64⟩
  obtain ⟨enter, leave⟩ := encoded u bound
  exact ⟨decodeStream reads enter, decodeStream reads leave,
    decodeStream reads (fuel := 3) rfl⟩

private theorem raw (m : Image) (fuel u : Nat) (s : State) :
    execute m (fuel + 2) (prologue u) s =
      if (s.depth + BitVec.ofNat 32 u).toNat > 256 then
        some (.stop ⟨.depthLimit, (s.depth + BitVec.ofNat 32 u).toNat,
          s.history.reverse ++ [⟨6, [18], none⟩]⟩)
      else some (.next {s with depth := s.depth + BitVec.ofNat 32 u}) := by
  have choice : execute m (fuel + 2) (prologue u) s =
      branch (execute m (fuel + 1)) none [.c32 18, .call 6, .simple 0] []
        ⟨s.locals, .i32 (if (s.depth + BitVec.ofNat 32 u).toNat > 256 then 1 else 0)
          :: s.stack, s.depth + BitVec.ofNat 32 u, s.history⟩ := by rfl
  rw [choice]
  split
  · rw [← List.reverse_cons]
    rfl
  · rfl

/-- The live-depth invariant rules out i32 wrap. A rejected frame contributes
    the attempted depth and exactly one event to the prior trace. -/
theorem admission (m : Image) (fuel u : Nat) (s : State)
    (units : 1 ≤ u ∧ u ≤ 256) (live : s.depth.toNat ≤ 256) :
    (s.depth + BitVec.ofNat 32 u).toNat = s.depth.toNat + u ∧
    execute m (fuel + 2) (prologue u) s =
      if s.depth.toNat + u > 256 then
        some (.stop ⟨.depthLimit, s.depth.toNat + u, s.history.reverse ++ [⟨6, [18], none⟩]⟩)
      else some (.next {s with depth := s.depth + BitVec.ofNat 32 u}) := by
  have cast : (BitVec.ofNat 32 u).toNat = u := Nat.mod_eq_of_lt (by omega)
  have exactDepth : (s.depth + BitVec.ofNat 32 u).toNat = s.depth.toNat + u := by
    rw [BitVec.toNat_add, cast, Nat.mod_eq_of_lt (by omega : s.depth.toNat + u < 2 ^ 32)]
  exact ⟨exactDepth, by rw [raw, exactDepth]⟩

/-- The returning body can have changed its locals, stack and history.
    Only the incremented depth has to be present at the normal exit. -/
theorem restore (m : Image) (fuel u : Nat) (s : State) :
    execute m (fuel + 1) (epilogue u) {s with depth := s.depth + BitVec.ofNat 32 u} =
      some (.next s) := by
  have sub (t : State) : execute m (fuel + 1) (epilogue u) t =
      some (.next {t with depth := t.depth - BitVec.ofNat 32 u}) := by rfl
  rw [sub]
  simp [BitVec.add_sub_cancel]

/-- At external entry the old depth can even be an unbalanced failed call. -/
theorem fresh (m : Image) (fuel u : Nat) (s : State) (units : 1 ≤ u ∧ u ≤ 256) :
    execute m (fuel + 2) (.c32 0 :: .globalSet :: prologue u) s =
      some (.next {s with depth := BitVec.ofNat 32 u}) := by
  rw [CoreBytes.reset m (fuel + 1)]
  have zero : (0 : BitVec 32).toNat ≤ 256 := by decide
  have step := (admission m fuel u {s with depth := 0} units zero).2
  rw [step]
  simp [Nat.not_lt.mpr units.2]

-- At 256 units, even one live unit is too many. Without the live-depth
-- hypothesis, an unchecked i32 addition can silently wrap to zero.
theorem edges :
    execute ⟨[],0⟩ 2 (prologue 256) ⟨[],[],0,[]⟩ = some (.next ⟨[],[],256,[]⟩) ∧
    execute ⟨[],0⟩ 2 (prologue 256) ⟨[],[],1,[]⟩ =
      some (.stop ⟨.depthLimit,257,[⟨6,[18],none⟩]⟩) ∧
    execute ⟨[],0⟩ 2 (prologue 2) ⟨[],[],4294967294,[]⟩ = some (.next ⟨[],[],0,[]⟩) := by
  decide +kernel

#print axioms encoded
#print axioms decoded
#print axioms admission
#print axioms restore
#print axioms fresh
#print axioms edges
end CoreBytes.Codec.WeightedDepth
