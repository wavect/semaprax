/- Executable selection for the typed scalar profile. Cursor n denotes
   the first free local in a function, counting parameters and result.
   Safety for the internal total functions follows from source admission.
   The way selects the arithmetic instructions and nothing else. -/
namespace Bridge.Build
open Kernel0 KernelStack CoreBytes

structure Piece (α : Type) where
  ty : α
  extra : List Ty
  ops : List Op

mutual
def lower (way : Way) (P : Prog) (Γ : Context) (n : Nat) : Expr → Piece Ty
  | .intLit x => ⟨.int, [], [.c64 x]⟩
  | .boolLit b => ⟨.bool, [], [.c32 (if b then 1 else 0)]⟩
  | .var j =>
    let p := Γ[j]?.getD (0,.int)
    ⟨p.2, [], [.get p.1]⟩
  | .arith op a b =>
    let x := lower way P Γ n a
    let y := lower way P Γ (n + x.extra.length) b
    ⟨.int, x.extra ++ y.extra, x.ops ++ (y.ops ++ arithCode way op)⟩
  | .cmp op a b =>
    let x := lower way P Γ n a
    let y := lower way P Γ (n + x.extra.length) b
    ⟨.bool, x.extra ++ y.extra, x.ops ++ (y.ops ++ [.simple (cmpByte x.ty op)])⟩
  | .neg a =>
    let x := lower way P Γ n a
    ⟨.int, x.extra, x.ops ++ negCode way⟩
  | .not a =>
    let x := lower way P Γ n a
    ⟨.bool, x.extra, x.ops ++ [.simple 69]⟩
  | .and a b =>
    let x := lower way P Γ n a
    let y := lower way P Γ (n + x.extra.length) b
    ⟨.bool, x.extra ++ y.extra, x.ops ++ [.branch (some 127) y.ops [.c32 0]]⟩
  | .or a b =>
    let x := lower way P Γ n a
    let y := lower way P Γ (n + x.extra.length) b
    ⟨.bool, x.extra ++ y.extra, x.ops ++ [.branch (some 127) [.c32 1] y.ops]⟩
  | .ite c a b =>
    let g := lower way P Γ n c
    let x := lower way P Γ (n + g.extra.length) a
    let y := lower way P Γ (n + g.extra.length + x.extra.length) b
    ⟨x.ty, g.extra ++ (x.extra ++ y.extra),
      g.ops ++ [.branch (some (tag x.ty)) x.ops y.ops]⟩
  | .letIn a b =>
    let x := lower way P Γ n a
    let i := n + x.extra.length
    let y := lower way P ((i,x.ty) :: Γ) (i+1) b
    ⟨y.ty, x.extra ++ (x.ty :: y.extra), x.ops ++ (.setLocal i :: y.ops)⟩
  | .call f es =>
    let args := lowerArgs way P Γ n es
    ⟨(P[f]?.map Fun.ret).getD .int, args.extra, args.ops ++ [.call (7+f)]⟩
def lowerArgs (way : Way) (P : Prog) (Γ : Context) (n : Nat) : List Expr → Piece (List Ty)
  | [] => ⟨[], [], []⟩
  | a :: es =>
    let x := lower way P Γ n a
    let xs := lowerArgs way P Γ (n + x.extra.length) es
    ⟨x.ty :: xs.ty, x.extra ++ xs.extra, x.ops ++ xs.ops⟩
end

def lowerDemands (way : Way) (P : Prog) (Γ : Context) (n clause : Nat) : List Expr → Piece Unit
  | [] => ⟨(), [], []⟩
  | q :: qs =>
    let x := lower way P Γ n q
    let xs := lowerDemands way P Γ (n + x.extra.length) clause qs
    ⟨(), x.extra ++ xs.extra, x.ops ++ (demandCode clause ++ xs.ops)⟩

-- Storage and types do not depend on the way.
mutual
theorem lowerSame (way : Way) (P : Prog) (Γ : Context) (n : Nat) (e : Expr) :
    (lower way P Γ n e).ty = (lower none P Γ n e).ty ∧
    (lower way P Γ n e).extra = (lower none P Γ n e).extra := by
  cases e with
  | intLit | boolLit | var => exact ⟨rfl, rfl⟩
  | neg a | not a =>
    have x := lowerSame way P Γ n a
    simp only [lower, x, and_self]
  | arith _ a b | cmp _ a b | and a b | or a b =>
    have x := lowerSame way P Γ n a
    have y := lowerSame way P Γ (n + (lower none P Γ n a).extra.length) b
    simp only [lower, x, y, and_self]
  | ite c a b =>
    have g := lowerSame way P Γ n c
    have x := lowerSame way P Γ (n + (lower none P Γ n c).extra.length) a
    have y := lowerSame way P Γ (n + (lower none P Γ n c).extra.length +
      (lower none P Γ (n + (lower none P Γ n c).extra.length) a).extra.length) b
    simp only [lower, g, x, y, and_self]
  | letIn a b =>
    have x := lowerSame way P Γ n a
    have y := lowerSame way P ((n + (lower none P Γ n a).extra.length,
      (lower none P Γ n a).ty) :: Γ) (n + (lower none P Γ n a).extra.length + 1) b
    simp only [lower, x, y, and_self]
  | call _ es =>
    have x := argsSame way P Γ n es
    simp only [lower, x, and_self]

theorem argsSame (way : Way) (P : Prog) (Γ : Context) (n : Nat) (es : List Expr) :
    (lowerArgs way P Γ n es).ty = (lowerArgs none P Γ n es).ty ∧
    (lowerArgs way P Γ n es).extra = (lowerArgs none P Γ n es).extra := by
  cases es with
  | nil => exact ⟨rfl, rfl⟩
  | cons a rest =>
    have x := lowerSame way P Γ n a
    have y := argsSame way P Γ (n + (lower none P Γ n a).extra.length) rest
    simp only [lowerArgs, x, y, and_self]
end

theorem demandsSame (way : Way) (P : Prog) (Γ : Context) (n clause : Nat) (qs : List Expr) :
    (lowerDemands way P Γ n clause qs).extra = (lowerDemands none P Γ n clause qs).extra := by
  induction qs generalizing n with
  | nil => rfl
  | cons q qs ih => simp only [lowerDemands, (lowerSame way P Γ n q).2, ih]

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

/-- Storage for the bindings, and three `i64` locals at the way beyond it. -/
def Fits (way : Way) (slots : Slots) (n : Nat) (ts : List Ty) : Prop :=
  Span slots n ts ∧ ∀ k, way = some k →
    n + ts.length ≤ k ∧ ∀ i, k ≤ i → i < k + 3 → slots[i]? = some 126

theorem Fits.cut {way slots n a b} (h : Fits way slots n (a ++ b)) :
    Fits way slots n a ∧ Fits way slots (n + a.length) b := by
  refine ⟨⟨h.1.cut.1, fun k eq => ?_⟩, h.1.cut.2, fun k eq => ?_⟩ <;>
  · obtain ⟨le, lanes⟩ := h.2 k eq
    rw [List.length_append] at le
    exact ⟨by omega, lanes⟩

theorem Fits.bind {way slots n t ts} (h : Fits way slots n (t :: ts)) :
    slots[n]? = some (tag t) ∧ Fits way slots (n+1) ts := by
  refine ⟨h.1.1, h.1.2, fun k eq => ?_⟩
  obtain ⟨le, lanes⟩ := h.2 k eq
  rw [List.length_cons] at le
  exact ⟨by omega, lanes⟩

theorem Fits.room {way slots Γ types n ts} (h : Fits way slots n ts) (live : Live Γ types n) :
    ∀ k, way = some k → Scratch slots Γ k := by
  intro k eq i low high
  obtain ⟨le, lanes⟩ := h.2 k eq
  refine ⟨lanes i low high, fun member => ?_⟩
  have := live.2 i member
  omega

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

theorem initialResult (fd : Fun) :
    Live (resultCtx fd) (fd.ret :: fd.params) (fd.params.length+1) := by
  obtain ⟨types, below⟩ := initial fd.params
  refine ⟨congrArg (fd.ret :: ·) types, fun i member => ?_⟩
  rcases List.mem_cons.mp member with rfl | old
  · exact Nat.lt_succ_self _
  · exact below i old

end Bridge.Build
