/- The prologue consists of ordinary global instructions, unsigned
   comparison and a void conditional. No source function participates. -/
namespace CoreBytes

def enter : List Op :=
  [.globalGet, .c32 1, .simple 0x6a, .globalSet,
   .globalGet, .c32 256, .simple 0x4b, .branch none [.c32 18, .call 6, .simple 0] []]

def leave : List Op := [.globalGet, .c32 1, .simple 0x6b, .globalSet]

theorem decrement (m : Image) (fuel : Nat) (s : State) :
    execute m (fuel + 1) leave s = some (.next {s with depth := s.depth - 1}) := by
  rfl

theorem restore (m : Image) (fuel : Nat) (s : State) :
    execute m (fuel + 1) leave {s with depth := s.depth + 1} = some (.next s) := by
  rw [decrement]
  simp [BitVec.add_sub_cancel]

private theorem guardChoice (m : Image) (fuel : Nat) (s : State) :
    execute m (fuel + 2) enter s =
    branch (execute m (fuel+1)) none [.c32 18, .call 6, .simple 0] []
      ⟨s.locals, .i32 (if (s.depth + 1).toNat > 256 then 1 else 0) :: s.stack, s.depth + 1, s.history⟩ := by
  rfl

theorem guard_result (m : Image) (fuel : Nat) (s : State) :
    execute m (fuel + 2) enter s =
      if (s.depth + 1).toNat > 256 then
        some (.stop ⟨.depthLimit, (s.depth + 1).toNat, s.history.reverse ++ [⟨6,[18],none⟩]⟩)
      else some (.next {s with depth := s.depth + 1}) := by
  rw [guardChoice]
  split
  · rw [← List.reverse_cons]
    rfl
  · rfl

-- The two initial operations execute before the entry call, regardless of
-- the body, even if a previous exception left a nonzero depth behind.
theorem reset (m : Image) (fuel : Nat) (tail : List Op) (s : State) :
    execute m (fuel + 1) (.c32 0 :: .globalSet :: tail) s =
    execute m (fuel + 1) tail {s with depth := 0} := by
  rfl

def resets (m : Image) : Bool :=
  match entryCode m with
  | some (.c32 0 :: .globalSet :: _) => true
  | _ => false

theorem independent (m : Image) (fuel : Nat) (h : resets m = true) (d : BitVec 32) :
    runExport m fuel d = runExport m fuel 0 := by
  unfold resets at h
  split at h
  · rename_i tail code
    unfold runExport
    rw [code]
    cases fuel with
    | zero => rfl
    | succ n => rfl
  · contradiction

example : execute ⟨[],0⟩ 2 enter ⟨[],[],256,[]⟩ =
    some (.stop ⟨.depthLimit,257,[⟨6,[18],none⟩]⟩) := by decide
example : execute ⟨[],0⟩ 2 enter ⟨[],[],4294967295,[]⟩ =
    some (.next ⟨[],[],0,[]⟩) := by decide
#print axioms guard_result
#print axioms restore
#print axioms independent
end CoreBytes
