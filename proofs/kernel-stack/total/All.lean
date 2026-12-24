namespace CoreBytes.StackProof
open Kernel0 KernelStack Bridge Bridge.Build CoreBytes.Codec

variable {inline : Bool}

private theorem sequence {targets : List Sig} {fs : List Func} {last : Func}
    (ordinaryOK : ∀ f ∈ fs, Ready targets false f)
    (lastOK : Ready targets true last) (fuel i : Nat) :
    writeFrom fuel targets (7 + (i+fs.length)) i (fs ++ [last]) =
      writeBodies fuel (fs ++ [last]) := by
  induction fs generalizing i with
  | nil =>
    simp [writeFrom, writeBodies, writeReady lastOK]
  | cons f fs ih =>
    have ok := ordinaryOK f List.mem_cons_self
    have later := ih (fun x mem => ordinaryOK x (List.mem_cons_of_mem _ mem)) (i+1)
    have ne : 7 + i ≠ 7 + (i + (fs.length + 1)) := by omega
    rw [List.length_cons, List.cons_append, writeFrom, writeBodies]
    simp only [beq_eq_false_iff_ne.mpr ne, writeReady ok]
    rw [show i+1+fs.length = i+(fs.length+1) by omega] at later
    rw [later]

theorem targets (P : Program) (main : Nat) :
    hostSigs ++ ((image P main inline).funcs.map sigOf).dropLast = calls P := by
  simp [image, calls, List.map_map]
  exact fun _ _ => rfl

-- The two writers can both refuse due to representation bounds. On
-- admitted input the extra static checks never introduce a new refusal.
theorem staticAcceptance {P main} (ok : admit P main = true) (fuel : Nat) :
    let m := image P main inline
    typedBodies fuel (hostSigs ++ (m.funcs.map sigOf).dropLast) m.entry m.funcs =
      writeBodies fuel m.funcs := by
  obtain ⟨typed, entry⟩ := admit_iff.mp ok
  have all : ∀ f ∈ P.map (function P · inline), Ready (calls P) false f := by
    intro f mem
    obtain ⟨fd, member, rfl⟩ := List.mem_map.mp mem
    obtain ⟨i,index⟩ := List.mem_iff_getElem?.mp member
    exact ordinary typed i fd index
  dsimp only [typedBodies]
  rw [targets]
  simpa only [Nat.zero_add, image, lastFunc] using sequence all (resetReady entry) fuel 0
end CoreBytes.StackProof
