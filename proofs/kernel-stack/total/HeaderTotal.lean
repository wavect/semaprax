/- Totality and byte range for the module header. The table keeps the first
   occurrence of each signature, including signatures shared with the host. -/
namespace CoreBytes.StackProof
open CoreBytes.Codec

private theorem dedupLength (ss : List Sig) : ss.eraseDups.length ≤ ss.length := by
  match ss with
  | [] => exact Nat.le_refl _
  | s :: ss =>
    rw [List.eraseDups_cons, List.length_cons, List.length_cons]
    exact Nat.succ_le_succ (Nat.le_trans (dedupLength _) (List.length_filter_le _ ss))
termination_by ss.length
decreasing_by exact Nat.lt_succ_of_le (List.length_filter_le _ _)

private theorem headerAppend (xs ys : Bytes) :
    Octets (xs ++ ys) ↔ Octets xs ∧ Octets ys := by
  simp [Octets, or_imp, forall_and]

private theorem headerCons (n : Nat) (xs : Bytes) :
    Octets (n :: xs) ↔ n < 256 ∧ Octets xs := by
  simp [Octets]

private theorem headerFlat {α : Type} {xs : List α} {emit : α → Bytes}
    (h : ∀ x ∈ xs, Octets (emit x)) : Octets (xs.flatMap emit) := by
  intro n mem
  obtain ⟨x, hx, emitted⟩ := List.mem_flatMap.mp mem
  exact h x hx n emitted

private theorem headerCount (n : Nat) : Octets (KernelStack.count n) :=
  (unsignedBounds 4 n).2.2

private theorem headerVec (body : Bytes) : Octets (KernelStack.vec body) ↔ Octets body := by
  simp [KernelStack.vec, headerAppend, headerCount]

private theorem laneOctets {xs : Bytes} (h : xs.all lane = true) : Octets xs := by
  intro n mem
  have t := List.all_eq_true.mp h n mem
  simp [lane] at t
  omega

private theorem typeOctets (table : List Sig) (valid : ∀ s ∈ table, validSig s = true) :
    Octets (plainTypes table) := by
  refine (headerAppend _ _).mpr ⟨headerCount _, headerFlat ?_⟩
  intro s mem
  have lanes := valid s mem
  simp only [validSig, Bool.and_eq_true] at lanes
  simp [sigBytes, headerCons, headerAppend, headerVec, laneOctets lanes.1.2, laneOctets lanes.2]

private theorem indexOctets (table decl : List Sig) : Octets (plainIndices table decl) :=
  (headerAppend _ _).mpr ⟨headerCount _, headerFlat (fun _ _ => headerCount _)⟩

private theorem constantOctets (bs : Bytes) (h : bs.all (fun n => n < 256) = true) :
    Octets bs := by
  simpa [Octets] using h

private theorem exportOctets (entry : Nat) : Octets (plainExports entry) := by
  have name : Octets (KernelStack.ascii "semaprax_main") := constantOctets _ (by decide)
  simp [plainExports, headerCons, headerAppend, headerCount, name]

private theorem bodyOctets (fs : List Func) (bodies : ∀ f ∈ fs, Octets (plainBody f)) :
    Octets (plainBodies (fs.map plainBody)) := by
  refine (headerAppend _ _).mpr ⟨headerCount _, headerFlat ?_⟩
  intro body mem
  obtain ⟨f, member, rfl⟩ := List.mem_map.mp mem
  exact (headerVec _).mpr (bodies f member)

private theorem envelopeOctets {types indices exports code : Bytes}
    (t : Octets types) (i : Octets indices) (e : Octets exports) (c : Octets code) :
    Octets (envelope types importBytes indices exports code) := by
  have fields : Octets importBytes := constantOctets _ (by decide)
  have glob : Octets globalBytes := constantOctets _ (by decide)
  simp [envelope, KernelStack.frameSection, headerCons, headerAppend, headerVec,
    t, i, e, c, fields, glob]

theorem headerTotal (m : Image) (short : (hostSigs ++ m.funcs.map sigOf).length < 4294967296)
    (entry : m.entry < 4294967296) (valid : ∀ s ∈ m.funcs.map sigOf, validSig s = true)
    (bodies : ∀ f ∈ m.funcs, Octets (plainBody f)) :
    let decl := m.funcs.map sigOf
    let table := (hostSigs ++ decl).eraseDups
    typeBytes table = some (plainTypes table) ∧
    indexBytes table decl = some (plainIndices table decl) ∧
    exportBytes m.entry = some (plainExports m.entry) ∧ Octets (projected m) := by
  intro decl table
  have fit : table.length < 4294967296 := Nat.lt_of_le_of_lt (dedupLength _) short
  have size : decl.length < 4294967296 := by
    change (hostSigs ++ decl).length < 4294967296 at short
    rw [List.length_append] at short
    omega
  have present : ∀ s ∈ decl, s ∈ table := fun _ h =>
    List.mem_eraseDups.mpr (List.mem_append.mpr (.inr h))
  have tags : ∀ s ∈ table, validSig s = true := by
    have host : hostSigs.all validSig = true := by decide
    intro s mem
    rcases List.mem_append.mp (List.mem_eraseDups.mp mem) with h | h
    · exact List.all_eq_true.mp host s h
    · exact valid s h
  refine ⟨?_, ?_, ?_, envelopeOctets (typeOctets table tags) (indexOctets table decl)
    (exportOctets _) (bodyOctets m.funcs bodies)⟩
  · exact ite_eq_left ⟨fit, List.all_eq_true.mpr tags⟩
  · exact ite_eq_left ⟨fit, size, by simpa using present⟩
  · exact ite_eq_left entry

example : typeBytes hostSigs.eraseDups = some (plainTypes hostSigs.eraseDups) := by decide
example : plainIndices [mainSig, mainSig] [mainSig, mainSig] = [2,0,0] := by decide
example : typeBytes [([], some 256)] = none := by decide
example : (plainExports 4294967295).all (fun n => n < 256) = true := by decide

end CoreBytes.StackProof
