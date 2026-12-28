namespace CoreBytes.StackProof
open Kernel0 KernelStack Bridge Bridge.Build CoreBytes.Codec

variable {inline : Bool}

-- Numeric sufficient conditions only. The projection is a total size
-- computation. No reader, static checker or successful write is a field.
structure Capacity (fuel : Nat) (m : Image) : Prop where
  table : 7 + m.funcs.length < 4294967296
  params : (m.funcs.map fun f => f.params.length).sum ≤ 1048576
  slots : ∀ f ∈ m.funcs, f.params.length + f.locals.length < 4294967296
  depth : ∀ f ∈ m.funcs, weight f.code < fuel
  file : (projected m).length ≤ 1048576

private theorem listSize (xs : List Bytes) (x : Bytes) (member : x ∈ xs) :
    x.length ≤ (xs.flatMap KernelStack.vec).length := by
  induction xs with
  | nil => contradiction
  | cons y ys ih =>
    rw [List.flatMap_cons, List.length_append, KernelStack.vec, List.length_append]
    rcases List.mem_cons.mp member with rfl | rest
    · omega
    · have := ih rest
      omega

theorem Capacity.body {fuel m} (fits : Capacity fuel m) (f : Func) (inTable : f ∈ m.funcs) :
    (plainBody f).length < 4294967296 := by
  have small := fits.file
  have member := listSize _ _ (List.mem_map_of_mem (f := plainBody) inTable)
  simp only [projected, envelope, KernelStack.frameSection, KernelStack.vec, plainBodies,
    List.length_cons, List.length_append, List.length_nil] at small
  omega

private theorem validTags (ts : List Ty) : (ts.map tag).all lane = true := by
  simp only [List.all_eq_true, List.mem_map]
  rintro _ ⟨t,_,rfl⟩
  cases t <;> rfl

theorem lanes {P main} (f : Func) (mem : f ∈ (image P main inline).funcs) :
    f.params.all lane = true ∧ lane f.ret = true ∧ f.locals.all lane = true := by
  change f ∈ P.map (function P · inline) ++ [lastFunc main] at mem
  rcases List.mem_append.mp mem with ordinary | last
  · obtain ⟨fd, _, rfl⟩ := List.mem_map.mp ordinary
    exact ⟨validTags _, by change lane (tag fd.ret) = true; cases fd.ret <;> rfl, validTags _⟩
  · cases List.mem_singleton.mp last
    exact ⟨rfl,rfl,rfl⟩

theorem signatures {P main fuel} (fits : Capacity fuel (image P main inline)) :
    ∀ s ∈ (image P main inline).funcs.map sigOf, validSig s = true := by
  intro s mem
  obtain ⟨f, member, rfl⟩ := List.mem_map.mp mem
  obtain ⟨params, ret, _⟩ := lanes f member
  have size := fits.slots f member
  have len : f.params.length < 4294967296 := by omega
  simp [validSig, sigOf, len, params, ret]

theorem supportedImage {P main fuel} (fits : Capacity fuel (image P main inline)) (entry : Entry P main) :
    supported ((image P main inline).funcs.map sigOf) (image P main inline).entry = true := by
  obtain ⟨fd, atIndex, _⟩ := entry
  have index := List.getElem?_eq_some_iff.mp atIndex
  have positive : 0 < P.length := Nat.lt_of_le_of_lt (Nat.zero_le main) index.choose
  have bound := fits.params
  simp only [supported, Bool.and_eq_true, decide_eq_true_eq, beq_iff_eq,
    List.length_map, List.map_map, Function.comp_def, sigOf]
  refine ⟨⟨⟨?_, ?_⟩, ?_⟩, ?_⟩
  · simp [image]; omega
  · simp [image, mainSig, sigOf]
  · exact bound
  · simp [image]

end CoreBytes.StackProof
