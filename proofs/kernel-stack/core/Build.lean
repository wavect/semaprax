namespace Bridge.Build
open Kernel0 KernelStack CoreBytes

def body (P : Program) (fd : FunDef) : Piece Ty :=
  lower P (paramCtx fd.params) (fd.params.length + 1) fd.body

def function (P : Program) (fd : FunDef) : Func :=
  let x := body P fd
  ⟨fd.params.map tag, tag fd.ret, (fd.ret :: x.extra).map tag,
    framedCode fd.params.length x.ops⟩

def image (P : Program) (main : Nat) : Image :=
  let fs := P.map (function P)
  ⟨fs ++ [⟨[],126,[],[.c32 0,.globalSet,.call (7+main)]⟩], 7+fs.length⟩

-- Only this checked route admits an image. The raw construction above is
-- also used on the right-hand side of the independent decoder equality.
def buildImage (P : Program) (main : Nat) : Option Image :=
  if admit P main then some (image P main) else none

theorem located {P : Program} (ok : Admitted P) (i : Nat) (fd : FunDef)
    (atIndex : P[i]? = some fd) : Located P fd (function P fd) := by
  let x := body P fd
  refine ⟨x.extra, x.ops, rfl, ?_⟩
  apply (selection (ok.1 i fd atIndex) (ok.2 i fd atIndex) (initial fd.params)).2
  simpa [List.append_assoc, x, body] using Span.here (fd.params ++ [fd.ret]) x.extra

theorem aligned {P : Program} (ok : Admitted P) :
    Aligned (Located P) P (P.map (function P)) := by
  suffices all : ∀ xs : Program, (∀ fd ∈ xs, fd ∈ P) →
      Aligned (Located P) xs (xs.map (function P)) from all P (fun _ h => h)
  intro xs
  induction xs with
  | nil => exact fun _ => .nil
  | cons fd rest ih =>
    intro sub
    obtain ⟨i, h⟩ := List.mem_iff_getElem?.mp (sub fd List.mem_cons_self)
    exact .cons (located ok i fd h) (ih (fun f mem => sub f (List.mem_cons_of_mem _ mem)))

theorem linked {P main} (ok : Admitted P) : Linked P (image P main) :=
  fun i fd h => index (aligned ok) _ i fd h

theorem wrapper (P : Program) (main : Nat) :
    entryCode (image P main) = some [.c32 0,.globalSet,.call (7+main)] := by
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
