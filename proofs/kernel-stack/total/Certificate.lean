namespace CoreBytes.StackProof
open CoreBytes.Codec

-- A structurally recursive decision procedure for the two nested-recursive
-- projections. Fuel exhaustion is detectable from the weight of the path.
def estimate : Nat → List Op → Nat × Bytes
  | 0, _ | _+1, [] => (0, [])
  | k+1, .branch tag yes no :: ops =>
    let a := estimate k yes
    let b := estimate k no
    let c := estimate k ops
    (1 + a.1 + b.1 + c.1, match tag with
      | none => [4,64] ++ a.2 ++ [11] ++ c.2
      | some t => [4,t] ++ a.2 ++ [5] ++ b.2 ++ [11] ++ c.2)
  | k+1, op :: ops =>
    let c := estimate k ops
    let args := (atom op).getD (0, [])
    (1 + c.1, args.1 :: (args.2 ++ c.2))

theorem estimate_sound {k ops} (h : (estimate k ops).1 < k) :
    estimate k ops = (weight ops, plainStream ops) := by
  induction k generalizing ops with
  | zero => omega
  | succ k ih =>
    cases ops with
    | nil => simp [estimate, weight, plainStream]
    | cons op ops =>
      cases op with
      | branch tag yes no =>
        simp only [estimate] at h
        have a := ih (ops := yes) (by omega)
        have b := ih (ops := no) (by omega)
        have c := ih (ops := ops) (by omega)
        cases tag <;> simp only [estimate, weight, plainStream, a, b, c]
      | _ =>
        simp only [estimate] at h
        have c := ih (ops := ops) (by omega)
        simp only [estimate, weight, plainStream, c]

def estimatedBody (k : Nat) (f : Func) : Bytes :=
  KernelStack.count f.locals.length ++
    f.locals.flatMap localBytes ++ ((estimate k f.code).2 ++ [11])

def fits (k : Nat) (m : Image) : Bool :=
  let decl := m.funcs.map sigOf
  let table := (hostSigs ++ decl).eraseDups
  7 + m.funcs.length < 4294967296 &&
    (m.funcs.map fun f => f.params.length).sum ≤ 1048576 &&
    m.funcs.all (fun f => f.params.length + f.locals.length < 4294967296) &&
    m.funcs.all (fun f => (estimate k f.code).1 < k) &&
    (envelope (plainTypes table) importBytes (plainIndices table decl) (plainExports m.entry)
      (plainBodies (m.funcs.map (estimatedBody k)))).length ≤ 1048576

theorem fits_sound {k m} (h : fits k m = true) : sufficient k m = true := by
  simp only [fits, Bool.and_eq_true, decide_eq_true_eq, List.all_eq_true] at h
  obtain ⟨⟨⟨⟨n,p⟩,s⟩,d⟩,b⟩ := h
  have eq : m.funcs.map (estimatedBody k) = m.funcs.map plainBody := by
    apply List.map_congr_left
    intro f mem
    simp only [estimatedBody, plainBody, estimate_sound (d f mem)]
  rw [eq] at b
  refine sufficient_iff.mpr ⟨n,p,s,?_,b⟩
  intro f mem
  have e := d f mem
  rw [estimate_sound e] at e
  exact e

#print axioms estimate_sound
#print axioms fits_sound
end CoreBytes.StackProof
