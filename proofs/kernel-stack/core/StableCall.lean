/- A frame reserves one more unit than its body. The argument and return
   type checks can reject malformed states, but cannot create a depth fault.
   This lemma concerns safety. The simulation establishes existence. -/
namespace Bridge
open Kernel0 KernelStack CoreBytes

private theorem passOption {d : BitVec 32} {x : Option α} {next : α → Option Flow}
    (h : ∀ a, StableEnd d (next a)) : StableEnd d (x >>= next) := by
  cases x with
  | none => exact True.intro
  | some a => exact h a

private theorem passFlow {d : BitVec 32} {x : Option Flow} {next : Flow → Option Flow}
    (h : StableEnd d x)
    (ok : ∀ t : State, t.depth = d → StableEnd d (next (.next t)))
    (stop : ∀ o : Observation, next (.stop o) = some (.stop o)) :
    StableEnd d (x >>= next) := by
  cases x with
  | none => exact True.intro
  | some f =>
    cases f with
    | next t => exact ok t h
    | stop o =>
      change StableEnd _ (next (.stop o))
      rw [stop]
      exact h

private theorem localDepth (m : Image) (run : CoreBytes.Runner) (i : Nat)
    {d x} (ok : StableEnd d x) :
    StableEnd d (CoreBytes.advance m run x (.setLocal i)) := by
  cases x with
  | none => exact True.intro
  | some f =>
    cases f with
    | stop _ => exact ok
    | next t =>
      simp only [CoreBytes.advance, CoreBytes.step]
      split
      · exact passOption (fun _ => passOption (fun _ => ok))
      · exact True.intro

private theorem decrementDepth (m : Image) (n : Nat) {d x} (ok : StableEnd (d+1) x) :
    StableEnd d (leave.foldl (CoreBytes.advance m (CoreBytes.execute m n)) x) := by
  cases x with
  | none => exact True.intro
  | some f =>
    cases f with
    | stop _ => exact ok
    | next t =>
      change StableEnd d (CoreBytes.execute m (n+1) leave t)
      rw [decrement]
      change t.depth - 1 = d
      change t.depth = d + 1 at ok
      rw [ok, BitVec.add_sub_cancel]

private theorem readDepth (m : Image) (run : CoreBytes.Runner) (i : Nat)
    {d x} (ok : StableEnd d x) :
    StableEnd d (CoreBytes.advance m run x (.get i)) := by
  cases x with
  | none => exact True.intro
  | some f =>
    cases f with
    | stop _ => exact ok
    | next t =>
      simp only [CoreBytes.advance, CoreBytes.step]
      exact passOption (fun _ => ok)

private theorem stableFrame {m : Image} {body : List Op} {room : Nat} (i : Nat)
    (ih : Stable m body room) : Stable m (framedCode i body) (room+1) := by
  obtain ⟨k, hk⟩ := ih
  refine ⟨k+2, fun n hn s hs => ?_⟩
  obtain ⟨a, rfl⟩ : ∃ a, n = a+2 := ⟨n-2, by omega⟩
  have plus : (s.depth + 1).toNat = s.depth.toNat + 1 := by
    rw [BitVec.toNat_add]
    change (s.depth.toNat + 1) % 2^32 = _
    exact Nat.mod_eq_of_lt (by omega)
  have pre := guard_result m a s
  rw [ite_eq_right (by omega)] at pre
  have h := hk (a+2) (by omega) {s with depth := s.depth+1} (by
    change (s.depth+1).toNat + room ≤ 256
    omega)
  simp only [framedCode, CoreBytes.execute, List.foldl_append] at pre ⊢
  rw [pre]
  exact readDepth m _ i (decrementDepth m (a+1) (localDepth m _ i h))

theorem stableCall {m : Image} {f : Nat} {params : List Ty} {ret : Ty}
    {locals : List Ty} {body : List Op} {room : Nat}
    (code : m.funcs[f]? = some ⟨params.map tag, tag ret, (ret :: locals).map tag,
      framedCode params.length body⟩) (ih : Stable m body room) :
    Stable m [.call (7+f)] (room+1) := by
  obtain ⟨k, hk⟩ := stableFrame params.length ih
  refine ⟨k+1, ?_⟩
  rintro (_|n) h s hs
  · omega
  change StableEnd s.depth (CoreBytes.invoke m (CoreBytes.execute m n) (7+f) s)
  have ge : ¬7 + f < 6 := by omega
  have ne : 7 + f ≠ 6 := by omega
  have sub : 7 + f - 7 = f := by omega
  simp only [CoreBytes.invoke, ge, ne, beq_iff_eq, sub, code, ↓reduceIte,
    Option.bind_eq_bind, Option.bind_some]
  refine passOption (fun _ => passOption (fun _ => ?_))
  refine passFlow (hk n (by omega) _ hs) ?_ (fun _ => rfl)
  intro t eq
  simp only
  split
  · exact passOption (fun _ => eq)
  · exact True.intro

end Bridge
