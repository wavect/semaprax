namespace CoreBytes.Codec

-- Only the resettable i32 depth global exists in this profile.
def globalBytes : Bytes := [1,127,1,65,0,11]

def envelope (types fields indices exports code : Bytes) : Bytes :=
  0 :: 97 :: 115 :: 109 :: 1 :: 0 :: 0 :: 0 ::
  (KernelStack.frameSection 1 types ++
    (KernelStack.frameSection 2 fields ++
      (KernelStack.frameSection 3 indices ++
        (KernelStack.frameSection 6 globalBytes ++
          (KernelStack.frameSection 7 exports ++
            (KernelStack.frameSection 10 code ++ []))))))

def inProfile (raw : Bytes) : Bool :=
  raw.length ≤ 1048576 && raw.all (fun b => b < 256)

def supported (declared : List Sig) (entry : Nat) : Bool :=
  (declared.length ≥ 2 && declared.getLast? == some mainSig) &&
    decide ((declared.map fun s => s.1.length).sum ≤ 1048576) &&
    (entry == 7 + declared.length - 1)

set_option maxHeartbeats 800000 in
theorem envelopeRead {types fields indices exports code table ids declared entry bodies funcs}
    (size : inProfile (envelope types fields indices exports code) = true)
    (allowed : supported declared entry = true)
    (tys : complete (items signature) types = some table)
    (imp : complete (items importSpec) fields = some imports)
    (fn : complete (items u32) indices = some ids)
    (dcl : ids.mapM (fun i => table[i]?) = some declared)
    (canonical : table = (hostSigs ++ declared).eraseDups)
    (exportedEntry : complete exported exports = some entry)
    (vectors : complete (items vector) code = some bodies)
    (number : bodies.length = declared.length)
    (read : ((declared.zip bodies).zipIdx.mapM fun ((sig, body), i) =>
      functionBody (hostSigs ++ declared.dropLast) (7 + i == entry) sig body) = some funcs) :
    decode (envelope types fields indices exports code) = some ⟨funcs, entry⟩ := by
  have fit : (envelope types fields indices exports code).length ≤ 1048576 := by
    have guardSize := size
    simp only [inProfile, Bool.and_eq_true, decide_eq_true_eq] at guardSize
    exact guardSize.1
  simp only [envelope, KernelStack.frameSection, KernelStack.vec, List.length_cons,
    List.length_append, List.length_nil] at fit
  have t := readFramedSection readU32 1 types
  have f := readFramedSection readU32 2 fields
  have i := readFramedSection readU32 3 indices
  have g := readFramedSection readU32 6 globalBytes
  have e := readFramedSection readU32 7 exports
  have c := readFramedSection readU32 10 code [] (by omega)
  obtain ⟨⟨a,b⟩,d⟩ := (show ((_ && _) = true ∧ _ = true) ∧ _ = true by
    simpa only [supported, Bool.and_eq_true] using allowed)
  unfold inProfile at size
  unfold decode
  rw [size]
  simp only [envelope, guard, ite_true, pure, Option.bind_eq_bind, Option.bind_some,
    fun tail => t tail (by omega), fun tail => f tail (by omega), fun tail => i tail (by omega),
    fun tail => g tail (by decide), fun tail => e tail (by omega), c,
    tys, imp, fn, dcl, exportedEntry, vectors, read, a, d, number]
  simp [canonical, globalBytes, of_decide_eq_true b]

end CoreBytes.Codec
