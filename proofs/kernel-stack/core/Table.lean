namespace Bridge
open Kernel0 KernelStack CoreBytes

def Bound (P : Program) (main : Nat) (raw : CoreBytes.Bytes) : Prop :=
  ∃ m, decode raw = some m ∧ Linked P m ∧
    entryCode m = some [.c32 0, .globalSet, .call (7+main)]

private theorem index {P F fs} (aligned : Aligned (Located P) F fs)
    (tail : List Func) (i : Nat) (fd : FunDef) (h : F[i]? = some fd) :
    ∃ f, (fs ++ tail)[i]? = some f ∧ Located P fd f := by
  induction aligned generalizing i with
  | nil => simp at h
  | @cons a b xs ys head rest ih =>
    cases i with
    | zero =>
      have : a = fd := Option.some.inj h
      subst fd
      exact ⟨b, rfl, head⟩
    | succ i => exact ih i h

theorem table {P : Program} {main : Nat} {raw : CoreBytes.Bytes} {fs : List Func}
    (aligned : Aligned (Located P) P fs)
    (bytes : decode raw = some ⟨fs ++ [⟨[],126,[],[.c32 0,.globalSet,.call (7+main)]⟩],
        7+fs.length⟩) : Bound P main raw := by
  refine ⟨_, bytes, fun i fd h => index aligned _ i fd h, ?_⟩
  have pos : 7 + fs.length ≥ 7 := by omega
  have off : 7 + fs.length - 7 = fs.length := by omega
  simp [entryCode, pos, off]
  rfl

end Bridge
