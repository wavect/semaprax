/- With additional nesting fuel an execution can become defined, but
   cannot change an observation that was already produced. -/
namespace CoreBytes

private def Keeps (x y : Option α) : Prop := ∀ v, x = some v → y = some v

private theorem fixed (x : Option α) : Keeps x x := fun _ h => h

private theorem liftBind {x y : Option α} {f g : α → Option β}
    (h : Keeps x y) (k : ∀ a, Keeps (f a) (g a)) :
    Keeps (x >>= f) (y >>= g) := by
  cases x with
  | none => intro v eq; contradiction
  | some a =>
    rw [h a rfl]
    exact k a

private def ExtendsRun (x y : Runner) : Prop := ∀ ops s, Keeps (x ops s) (y ops s)

private theorem moreStep {x y : Runner} (h : ExtendsRun x y) (m : Image) (s : State)
    (op : Op) : Keeps (step m x s op) (step m y s op) := by
  cases op <;> try exact fixed _
  case simple n => cases n <;> exact fixed _
  case call i =>
    simp only [step, invoke]
    split
    · exact fixed _
    split
    · exact fixed _
    refine liftBind (fixed _) (fun f => ?_)
    refine liftBind (fixed _) (fun _ => ?_)
    refine liftBind (fixed _) (fun _ => ?_)
    exact liftBind (h _ _) (fun _ => fixed _)
  case branch t yes no =>
    simp only [step, branch]
    split
    · exact liftBind (h _ _) (fun _ => fixed _)
    · exact fixed _

private theorem moreOps {x y : Runner} (h : ExtendsRun x y) (m : Image)
    (ops : List Op) (a b : Option Flow) (hab : Keeps a b) :
    Keeps (ops.foldl (advance m x) a) (ops.foldl (advance m y) b) := by
  induction ops generalizing a b with
  | nil => exact hab
  | cons op rest ih =>
    apply ih
    cases a with
    | none => intro v eq; contradiction
    | some f =>
      rw [hab _ rfl]
      cases f with
      | stop _ => exact fixed _
      | next s => exact moreStep h m s op

private theorem moreExec (m : Image) {n k : Nat} (le : n ≤ k) :
    ExtendsRun (execute m n) (execute m k) := by
  induction n generalizing k with
  | zero => intro ops s v eq; contradiction
  | succ n ih =>
    cases k with
    | zero => contradiction
    | succ k =>
      intro ops s
      exact moreOps (ih (Nat.le_of_succ_le_succ le)) m ops _ _ (fixed _)

theorem moreFuel (raw : Bytes) (d : BitVec 32) {n k : Nat} (le : n ≤ k) (o : Observation)
    (done : runFile raw n d = some o) : runFile raw k d = some o := by
  suffices h : Keeps (runFile raw n d) (runFile raw k d) from h o done
  unfold runFile
  cases decode raw with
  | none => exact fixed _
  | some m =>
    simp only
    split
    · unfold runExport
      exact liftBind (fixed _) (fun _ => liftBind (moreExec m le _ _) (fun _ => fixed _))
    · exact fixed _

#print axioms moreFuel
end CoreBytes
