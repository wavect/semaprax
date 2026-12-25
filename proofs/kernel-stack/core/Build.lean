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

/-- The code of a function in emission order. The bindings of all clauses and
    of the body have separate storage, in the same order. -/
structure Parts where
  extra : List Ty
  requires : List Op
  body : List Op
  ensures : List Op

def lowerFun (way : Way) (P : Prog) (fd : Fun) : Parts :=
  let Γ := paramCtx fd.params
  let n := fd.params.length + 1
  let pre := lowerDemands way P Γ n 1 fd.requires
  let x := lower way P Γ (n + pre.extra.length) fd.body
  let post := lowerDemands way P (resultCtx fd) (n + pre.extra.length + x.extra.length) 2 fd.ensures
  ⟨pre.extra ++ (x.extra ++ post.extra), pre.ops, x.ops, post.ops⟩

theorem lowerFunSame (way : Way) (P : Prog) (fd : Fun) :
    (lowerFun way P fd).extra = (lowerFun none P fd).extra := by
  simp only [lowerFun, demandsSame way, lowerSame way]

-- A plain build is inline, a certified build is not. The scratch locals
-- follow the storage of all bindings.
def way (P : Prog) (inline : Bool) (fd : Fun) : Way :=
  if inline && (argsCompute fd.requires || computes fd.body || argsCompute fd.ensures) then
    some (fd.params.length + 1 + (lowerFun none P fd).extra.length)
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

def body (P : Prog) (fd : Fun) (inline : Bool := false) : Parts :=
  let w := way P inline fd
  let x := lowerFun w P fd
  { x with extra := x.extra ++ scratch w }

def function (P : Prog) (fd : Fun) (inline : Bool := false) : Func :=
  let x := body P fd inline
  ⟨fd.params.map tag, tag fd.ret, (fd.ret :: x.extra).map tag,
    framedCode fd.params.length (x.requires ++ x.body) x.ensures⟩

def image (P : Prog) (main : Nat) (inline : Bool := false) : Image :=
  let fs := P.map (function P · inline)
  ⟨fs ++ [⟨[],126,[],[.c32 0,.globalSet,.call (7+main)]⟩], 7+fs.length⟩

-- Only this checked route admits an image. The raw construction above is
-- also used on the right-hand side of the independent decoder equality.
def buildImage (P : Prog) (main : Nat) (inline : Bool := false) : Option Image :=
  if admit P main then some (image P main inline) else none

private theorem bodyFits (P : Prog) (fd : Fun) (inline : Bool) :
    Fits (way P inline fd) ((fd.params ++ fd.ret :: (body P fd inline).extra).map tag)
      (fd.params.length + 1) (lowerFun (way P inline fd) P fd).extra := by
  have span := (Span.here (fd.params ++ [fd.ret]) (body P fd inline).extra)
  rw [List.append_assoc, List.length_append] at span
  refine ⟨span.cut.1, fun k eq => ?_⟩
  have here : k = fd.params.length + 1 +
      (lowerFun (way P inline fd) P fd).extra.length := by
    rw [lowerFunSame]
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

theorem bodyLayout {P : Prog} {inline : Bool} (ok : Admitted P) {i : Nat} {fd : Fun}
    (atIndex : P[i]? = some fd) :
    Contracted P ((fd.params ++ fd.ret :: (body P fd inline).extra).map tag) fd
      (body P fd inline).requires (body P fd inline).body (body P fd inline).ensures := by
  obtain ⟨pre, main, post⟩ := ok i fd atIndex
  obtain ⟨first, rest⟩ := (bodyFits P fd inline).cut
  obtain ⟨middle, last⟩ := rest.cut
  exact ⟨demandSelection pre (initial fd.params) first,
    (selection main.1 main.2 ((initial fd.params).shift _)).2 middle,
    demandSelection post (((initialResult fd).shift _).shift _) last⟩

theorem located {P : Prog} {inline : Bool} (ok : Admitted P) (i : Nat) (fd : Fun)
    (atIndex : P[i]? = some fd) : Located P fd (function P fd inline) :=
  ⟨(body P fd inline).extra, _, _, _, rfl, bodyLayout ok atIndex⟩

theorem aligned {P : Prog} {inline : Bool} (ok : Admitted P) :
    Aligned (Located P) P (P.map (function P · inline)) := by
  suffices all : ∀ xs : Prog, (∀ fd ∈ xs, fd ∈ P) →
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

theorem wrapper (P : Prog) (main : Nat) (inline : Bool := false) :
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
    ⟨[], .int, .call 1 [.letIn (.intLit 5) (.var 0), .boolLit true], [], []⟩,
    ⟨[.int,.bool], .int, .ite (.var 1) (.letIn (.var 0) (.var 0))
      (.letIn (.boolLit false) (.var 1)), [], []⟩] 0).isSome = true := by decide
example : (buildImage [⟨[], .int, .ite (.boolLit true) (.intLit 1)
    (.intLit 9223372036854775808), [], []⟩] 0).isNone = true := by decide

end Bridge.Build
