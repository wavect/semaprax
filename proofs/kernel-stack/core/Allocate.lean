/- Executable selection for the typed scalar profile. Cursor n denotes
   the first free local in a function, counting parameters and result.
   Safety for the internal total functions follows from source admission. -/
namespace Bridge.Build
open Kernel0 KernelStack CoreBytes

structure Piece (α : Type) where
  ty : α
  extra : List Ty
  ops : List Op

mutual
def lower (P : Program) (Γ : Context) (n : Nat) : Expr → Piece Ty
  | .intLit x => ⟨.int, [], [.c64 x]⟩
  | .boolLit b => ⟨.bool, [], [.c32 (if b then 1 else 0)]⟩
  | .var j =>
    let p := Γ[j]?.getD (0,.int)
    ⟨p.2, [], [.get p.1]⟩
  | .arith op a b =>
    let x := lower P Γ n a
    let y := lower P Γ (n + x.extra.length) b
    ⟨.int, x.extra ++ y.extra, x.ops ++ (y.ops ++ [.call (binarySlot op)])⟩
  | .cmp op a b =>
    let x := lower P Γ n a
    let y := lower P Γ (n + x.extra.length) b
    ⟨.bool, x.extra ++ y.extra, x.ops ++ (y.ops ++ [.simple (cmpByte x.ty op)])⟩
  | .neg a =>
    let x := lower P Γ n a
    ⟨.int, x.extra, x.ops ++ [.call 5]⟩
  | .not a =>
    let x := lower P Γ n a
    ⟨.bool, x.extra, x.ops ++ [.simple 69]⟩
  | .and a b =>
    let x := lower P Γ n a
    let y := lower P Γ (n + x.extra.length) b
    ⟨.bool, x.extra ++ y.extra, x.ops ++ [.branch (some 127) y.ops [.c32 0]]⟩
  | .or a b =>
    let x := lower P Γ n a
    let y := lower P Γ (n + x.extra.length) b
    ⟨.bool, x.extra ++ y.extra, x.ops ++ [.branch (some 127) [.c32 1] y.ops]⟩
  | .ite c a b =>
    let g := lower P Γ n c
    let x := lower P Γ (n + g.extra.length) a
    let y := lower P Γ (n + g.extra.length + x.extra.length) b
    ⟨x.ty, g.extra ++ (x.extra ++ y.extra),
      g.ops ++ [.branch (some (tag x.ty)) x.ops y.ops]⟩
  | .letIn a b =>
    let x := lower P Γ n a
    let i := n + x.extra.length
    let y := lower P ((i,x.ty) :: Γ) (i+1) b
    ⟨y.ty, x.extra ++ (x.ty :: y.extra), x.ops ++ (.setLocal i :: y.ops)⟩
  | .call f es =>
    let args := lowerArgs P Γ n es
    ⟨(P[f]?.map FunDef.ret).getD .int, args.extra, args.ops ++ [.call (7+f)]⟩
def lowerArgs (P : Program) (Γ : Context) (n : Nat) : List Expr → Piece (List Ty)
  | [] => ⟨[], [], []⟩
  | a :: es =>
    let x := lower P Γ n a
    let xs := lowerArgs P Γ (n + x.extra.length) es
    ⟨x.ty :: xs.ty, x.extra ++ xs.extra, x.ops ++ xs.ops⟩
end

-- Existing bindings precede the cursor. Sibling expressions can consume
-- fresh slots but cannot change the locations of outer bindings.
def Live (Γ : Context) (types : List Ty) (n : Nat) : Prop :=
  Γ.map Prod.snd = types ∧ ∀ i ∈ Γ.map Prod.fst, i < n

theorem Live.shift {Γ types n} (h : Live Γ types n) (k : Nat) : Live Γ types (n+k) :=
  ⟨h.1, fun i hi => Nat.lt_of_lt_of_le (h.2 i hi) (Nat.le_add_right ..)⟩

theorem Live.bind {Γ types n} (h : Live Γ types n) (ty : Ty) :
    Live ((n,ty)::Γ) (ty::types) (n+1) := by
  refine ⟨congrArg (ty :: ·) h.1, ?_⟩
  intro i hi
  rcases List.mem_cons.mp hi with rfl | old
  · exact Nat.lt_succ_self _
  · exact (h.shift 1).2 i old

theorem Live.fresh {Γ types n} (h : Live Γ types n) : n ∉ Γ.map Prod.fst :=
  fun member => Nat.lt_irrefl _ (h.2 n member)

theorem Live.lookup {Γ types n} (h : Live Γ types n) {i : Nat} {ty}
    (found : types[i]? = some ty) : ∃ j, Γ[i]? = some (j,ty) := by
  rw [← h.1, List.getElem?_map] at found
  cases atSlot : Γ[i]? with
  | none => rw [atSlot] at found; contradiction
  | some p =>
    rw [atSlot] at found
    cases Option.some.inj found
    exact ⟨p.1, rfl⟩

def Span (slots : Slots) (n : Nat) : List Ty → Prop
  | [] => True
  | t::ts => slots[n]? = some (tag t) ∧ Span slots (n+1) ts

theorem Span.cut {slots n a b} (h : Span slots n (a ++ b)) :
    Span slots n a ∧ Span slots (n + a.length) b := by
  induction a generalizing n with
  | nil => exact ⟨trivial, h⟩
  | cons t ts ih =>
    rw [List.cons_append, Span] at h
    obtain ⟨l,r⟩ := ih h.2
    exact ⟨⟨h.1,l⟩, by simpa [Nat.add_assoc, Nat.add_left_comm, Nat.add_comm] using r⟩

theorem Span.here (pre ts : List Ty) :
    Span ((pre ++ ts).map tag) pre.length ts := by
  suffices h : ∀ (n : Nat) (xs : List Ty), (pre ++ ts).drop n = xs →
      Span ((pre ++ ts).map tag) n xs by
    exact h _ _ (by simp)
  intro n xs
  induction xs generalizing n with
  | nil => exact fun _ => trivial
  | cons t rest ih =>
    intro eq
    refine ⟨?_,ih _ ?_⟩
    · have first := congrArg (fun ys => ys[0]?) eq
      rw [List.getElem?_map]
      simpa using congrArg (Option.map tag) first
    · simpa [List.drop_drop] using congrArg (List.drop 1) eq

theorem initial (ts : List Ty) : Live (paramCtx ts) ts (ts.length+1) := by
  suffices h : ∀ (xs : List Ty) j,
      Live ((xs.zipIdx j).map fun p => (p.2,p.1)) xs (j + xs.length + 1) by
    simpa [paramCtx] using h ts 0
  intro xs
  induction xs with
  | nil => simp [Live]
  | cons t xs ih =>
    intro j
    have tail := ih (j+1)
    rw [List.zipIdx_cons,List.map_cons]
    refine ⟨congrArg (t :: ·) tail.1, ?_⟩
    intro i hi
    rcases List.mem_cons.mp hi with eq | old
    · change i = j at eq; omega
    · have bound := tail.2 i old
      simp only [List.length_cons]
      omega

end Bridge.Build
