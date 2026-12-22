namespace Bridge
open Kernel0 KernelStack CoreBytes

-- A separate safety invariant. An exhausted interpreter does not witness
-- a result. Existence comes from program_sound, at the common fuel bound.
def StableEnd (d : BitVec 32) : Option Flow → Prop
  | none => True
  | some (.next t) => t.depth = d
  | some (.stop o) => o.status ≠ .depthLimit

def Stable (m : Image) (ops : List Op) (room : Nat) : Prop :=
  ∃ k, ∀ n ≥ k, ∀ s : State, s.depth.toNat + room ≤ 256 →
    StableEnd s.depth (CoreBytes.execute m n ops s)

theorem Stable.tighten {m ops a b} (h : Stable m ops a) (le : a ≤ b) : Stable m ops b := by
  obtain ⟨k, hk⟩ := h
  exact ⟨k, fun n hn s hs => hk n hn s (by omega)⟩
end Bridge
