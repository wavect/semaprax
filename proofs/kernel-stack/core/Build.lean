namespace Bridge.Build
open Kernel0 KernelStack CoreBytes

-- Whether an expression has `i64` arithmetic. The compiler reserves scratch
-- locals for these functions only.
mutual
def computes : Expr → Bool
  | .arith .. | .neg _ => true
  | .intLit _ | .boolLit _ | .var _ => false
  | .cmp _ a b | .and a b | .or a b | .letIn a b => computes a || computes b
  | .not a => computes a
  | .ite a b c => computes a || computes b || computes c
  | .call _ es => argsCompute es
def argsCompute : List Expr → Bool
  | [] => false
  | a :: rest => computes a || argsCompute rest
end

-- A plain build is inline, a certified build is not. The scratch locals
-- follow the storage of all bindings.
def way (P : Program) (inline : Bool) (fd : FunDef) : Way :=
  if inline && computes fd.body then
    some (fd.params.length + 1 +
      (lower none P (paramCtx fd.params) (fd.params.length + 1) fd.body).extra.length)
  else none

theorem wayAbove {P inline fd k} (h : way P inline fd = some k) : fd.params.length < k := by
  unfold way at h
  split at h
  · have := Option.some.inj h
    omega
  · contradiction

def scratch : Way → List Ty
  | none => []
  | some _ => [.int, .int, .int]

def body (P : Program) (fd : FunDef) (inline : Bool := false) : Piece Ty :=
  let w := way P inline fd
  let x := lower w P (paramCtx fd.params) (fd.params.length + 1) fd.body
  { x with extra := x.extra ++ scratch w }

def function (P : Program) (fd : FunDef) (inline : Bool := false) : Func :=
  let x := body P fd inline
  ⟨fd.params.map tag, tag fd.ret, (fd.ret :: x.extra).map tag,
    framedCode fd.params.length x.ops⟩

def image (P : Program) (main : Nat) (inline : Bool := false) : Image :=
  let fs := P.map (function P · inline)
  ⟨fs ++ [⟨[],126,[],[.c32 0,.globalSet,.call (7+main)]⟩], 7+fs.length⟩

-- Only this checked route admits an image. The raw construction above is
-- also used on the right-hand side of the independent decoder equality.
def buildImage (P : Program) (main : Nat) (inline : Bool := false) : Option Image :=
  if admit P main then some (image P main inline) else none

private theorem bodyFits (P : Program) (fd : FunDef) (inline : Bool) :
    Fits (way P inline fd) ((fd.params ++ fd.ret :: (body P fd inline).extra).map tag)
      (fd.params.length + 1)
      (lower (way P inline fd) P (paramCtx fd.params) (fd.params.length + 1) fd.body).extra := by
  have span := (Span.here (fd.params ++ [fd.ret]) (body P fd inline).extra)
  rw [List.append_assoc, List.length_append] at span
  refine ⟨span.cut.1, fun k eq => ?_⟩
  have same := (lowerSame (way P inline fd) P (paramCtx fd.params) (fd.params.length + 1)
    fd.body).2
  have here : k = fd.params.length + 1 +
      (lower (way P inline fd) P (paramCtx fd.params) (fd.params.length + 1)
        fd.body).extra.length := by
    rw [same]
    unfold way at eq
    split at eq
    · exact (Option.some.inj eq).symm
    · contradiction
  refine ⟨Nat.le_of_eq here.symm, fun i low high => ?_⟩
  have last := span.cut.2
  change Span _ _ (scratch (way P inline fd)) at last
  rw [show scratch (way P inline fd) = [.int, .int, .int] by rw [eq]; rfl] at last
  obtain ⟨a, b, c, _⟩ := last
  rcases (by omega : i = k ∨ i = k + 1 ∨ i = k + 1 + 1) with rfl | rfl | rfl <;> rw [here]
  · exact a
  · exact b
  · exact c

theorem bodyLayout {P : Program} {inline : Bool} (ok : Admitted P) {i : Nat} {fd : FunDef}
    (atIndex : P[i]? = some fd) :
    Layout P ((fd.params ++ fd.ret :: (body P fd inline).extra).map tag) (paramCtx fd.params)
      fd.body fd.ret (body P fd inline).ops :=
  (selection (ok.1 i fd atIndex) (ok.2 i fd atIndex) (initial fd.params)).2
    (bodyFits P fd inline)

theorem located {P : Program} {inline : Bool} (ok : Admitted P) (i : Nat) (fd : FunDef)
    (atIndex : P[i]? = some fd) : Located P fd (function P fd inline) :=
  ⟨(body P fd inline).extra, (body P fd inline).ops, rfl, bodyLayout ok atIndex⟩

theorem aligned {P : Program} {inline : Bool} (ok : Admitted P) :
    Aligned (Located P) P (P.map (function P · inline)) := by
  suffices all : ∀ xs : Program, (∀ fd ∈ xs, fd ∈ P) →
      Aligned (Located P) xs (xs.map (function P · inline)) from all P (fun _ h => h)
  intro xs
  induction xs with
  | nil => exact fun _ => .nil
  | cons fd rest ih =>
    intro sub
    obtain ⟨i, h⟩ := List.mem_iff_getElem?.mp (sub fd List.mem_cons_self)
    exact .cons (located ok i fd h) (ih (fun f mem => sub f (List.mem_cons_of_mem _ mem)))

theorem linked {P main inline} (ok : Admitted P) : Linked P (image P main inline) :=
  fun i fd h => index (aligned ok) _ i fd h

theorem wrapper (P : Program) (main : Nat) (inline : Bool := false) :
    entryCode (image P main inline) = some [.c32 0,.globalSet,.call (7+main)] := by
  have pos : 7 + P.length ≥ 7 := by omega
  have off : 7 + P.length - 7 = P.length := by omega
  simp [image, entryCode, pos, off]
  rfl

theorem accepted {P main m} (built : buildImage P main = some m) :
    Admitted P ∧ Entry P main ∧ Linked P m ∧
      entryCode m = some [.c32 0,.globalSet,.call (7+main)] := by
  unfold buildImage at built
  split at built
  · rename_i h
    cases Option.some.inj built
    obtain ⟨ok, entry⟩ := admit_iff.mp h
    exact ⟨ok, entry, linked ok, wrapper P main⟩
  · contradiction

example : (buildImage [
    ⟨[], .int, .call 1 [.letIn (.intLit 5) (.var 0), .boolLit true]⟩,
    ⟨[.int,.bool], .int, .ite (.var 1) (.letIn (.var 0) (.var 0))
      (.letIn (.boolLit false) (.var 1))⟩] 0).isSome = true := by decide
example : (buildImage [⟨[], .int, .ite (.boolLit true) (.intLit 1)
    (.intLit 9223372036854775808)⟩] 0).isNone = true := by decide

end Bridge.Build
