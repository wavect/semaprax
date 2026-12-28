namespace CoreBytes.StackProof
open Kernel0 KernelStack Bridge Bridge.Build CoreBytes.Codec

variable {inline : Bool}

private theorem bodies {fuel : Nat} {fs : List Func}
    (valid : ∀ f ∈ fs, writeBody fuel f = some (plainBody f)) :
    writeBodies fuel fs = some (fs.map plainBody) := by
  induction fs with
  | nil => rfl
  | cons f fs ih =>
    have head := valid f List.mem_cons_self
    have tail := ih (fun x mem => valid x (List.mem_cons_of_mem _ mem))
    simp [writeBodies, head, tail]

theorem completeImage {P main fuel} (ok : admit P main = true)
    (fits : Capacity fuel (image P main inline)) :
    encode fuel (image P main inline) = some (projected (image P main inline)) := by
  let m := image P main inline
  let decl := m.funcs.map sigOf
  have count := fits.table
  have number : m.funcs.length = P.length + 1 := by simp [m, image]
  change 7 + m.funcs.length < 4294967296 at count
  have allowed := allAllowed ok (by omega) fits.slots
  have good : ∀ f ∈ m.funcs,
      writeBody fuel f = some (plainBody f) ∧ Octets (plainBody f) := by
    intro f member
    have small := fits.slots f member
    exact bodyTotal (allowed f member) (lanes f member).2.2 (by omega) (fits.body f member)
      (fits.depth f member)
  have short : (hostSigs ++ decl).length < 4294967296 := by
    rw [List.length_append, show hostSigs.length = 7 by rfl]
    simpa [decl] using count
  have below : m.entry < 4294967296 := by
    have pos : m.entry = 7 + P.length := by simp [m, image]
    omega
  obtain ⟨types, indices, exportOK, bytes⟩ :=
    headerTotal m short below (signatures fits) (fun f mem => (good f mem).2)
  have within : inProfile (projected m) = true := by
    unfold inProfile
    rw [Bool.and_eq_true]
    exact ⟨decide_eq_true fits.file, List.all_eq_true.mpr (fun x mem => decide_eq_true (bytes x mem))⟩
  have size : (m.funcs.map plainBody).length < 4294967296 := by
    rw [List.length_map]
    omega
  have written : typedBodies fuel (hostSigs ++ decl.dropLast) m.entry m.funcs =
      some (m.funcs.map plainBody) :=
    (staticAcceptance ok fuel).trans (bodies (fun f mem => (good f mem).1))
  have supportedHere : supported decl m.entry = true :=
    supportedImage fits (admit_iff.mp ok).2
  change encode fuel m = some (projected m)
  unfold projected plainBodies at within ⊢
  unfold decl at written supportedHere
  simp only [Codec.encode, supportedHere, types, indices, exportOK, written, guard, ite_true,
    Option.bind_eq_bind, Option.bind_some, pure, size, within]
end CoreBytes.StackProof
