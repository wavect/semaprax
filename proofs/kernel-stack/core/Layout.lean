/- A structural witness is indexed by actual operations. It contains no
   evaluation, test vector or observed result. Both arms are required. -/
namespace Bridge
open Kernel0 KernelStack CoreBytes

mutual
inductive Layout (P : Prog) (slots : Slots) : Context → Expr → Ty → List Op → Prop where
  | num {Γ} (x : Int) (h : fits x) : Layout P slots Γ (.intLit x) .int [.c64 x]
  | flag {Γ} (b : Bool) : Layout P slots Γ (.boolLit b) .bool [.c32 (if b then 1 else 0)]
  | read {Γ : Context} {j i ty} (h : Γ[j]? = some (i, ty)) :
      Layout P slots Γ (.var j) ty [.get i]
  | bin {Γ a b l r} (op : ArithOp) (way : Way)
      (room : ∀ k, way = some k → Scratch slots Γ k)
      (x : Layout P slots Γ a .int l) (y : Layout P slots Γ b .int r) :
      Layout P slots Γ (.arith op a b) .int (l ++ (r ++ arithCode way op))
  | cmp {Γ a b ty l r} (op : CmpOp) (valid : ty = .bool → BoolEquality op)
      (x : Layout P slots Γ a ty l) (y : Layout P slots Γ b ty r) :
      Layout P slots Γ (.cmp op a b) .bool (l ++ (r ++ [.simple (cmpByte ty op)]))
  | neg {Γ a l} (way : Way) (room : ∀ k, way = some k → Scratch slots Γ k)
      (x : Layout P slots Γ a .int l) :
      Layout P slots Γ (.neg a) .int (l ++ negCode way)
  | flip {Γ a l} (x : Layout P slots Γ a .bool l) :
      Layout P slots Γ (.not a) .bool (l ++ [.simple 69])
  | conj {Γ a b l r} (x : Layout P slots Γ a .bool l) (y : Layout P slots Γ b .bool r) :
      Layout P slots Γ (.and a b) .bool (l ++ [.branch (some 127) r [.c32 0]])
  | disj {Γ a b l r} (x : Layout P slots Γ a .bool l) (y : Layout P slots Γ b .bool r) :
      Layout P slots Γ (.or a b) .bool (l ++ [.branch (some 127) [.c32 1] r])
  | cond {Γ a b c ty test l r} (x : Layout P slots Γ a .bool test)
      (y : Layout P slots Γ b ty l) (z : Layout P slots Γ c ty r) :
      Layout P slots Γ (.ite a b c) ty (test ++ [.branch (some (tag ty)) l r])
  | bind {Γ a b ty ret l r} (i : Nat)
      (existsSlot : slots[i]? = some (tag ty)) (fresh : i ∉ Γ.map Prod.fst)
      (x : Layout P slots Γ a ty l) (y : Layout P slots ((i,ty)::Γ) b ret r) :
      Layout P slots Γ (.letIn a b) ret (l ++ (.setLocal i :: r))
  | call {Γ f es fd ops} (h : P[f]? = some fd) (args : Pack P slots Γ es fd.params ops) :
      Layout P slots Γ (.call f es) fd.ret (ops ++ [.call (7+f)])
inductive Pack (P : Prog) (slots : Slots) : Context → List Expr → List Ty → List Op → Prop where
  | nil {Γ} : Pack P slots Γ [] [] []
  | cons {Γ a es ty ts l r} (x : Layout P slots Γ a ty l) (xs : Pack P slots Γ es ts r) :
      Pack P slots Γ (a::es) (ty::ts) (l ++ r)
end

inductive Demands (P : Prog) (slots : Slots) (Γ : Context) (clause : Nat) :
    List Expr → List Op → Prop where
  | nil : Demands P slots Γ clause [] []
  | cons {q qs l r} (x : Layout P slots Γ q .bool l) (xs : Demands P slots Γ clause qs r) :
      Demands P slots Γ clause (q :: qs) (l ++ (demandCode clause ++ r))

-- The result slot follows the parameters. Only `ensures` can read it.
def resultCtx (fd : Fun) : Context := (fd.params.length, fd.ret) :: paramCtx fd.params

structure Contracted (P : Prog) (slots : Slots) (fd : Fun) (pre body post : List Op) : Prop where
  requires : Demands P slots (paramCtx fd.params) 1 fd.requires pre
  body : Layout P slots (paramCtx fd.params) fd.body fd.ret body
  ensures : Demands P slots (resultCtx fd) 2 fd.ensures post

def Located (P : Prog) (fd : Fun) (f : Func) : Prop :=
  ∃ (locals : List Ty) (pre body post : List Op),
    f = ⟨fd.params.map tag, tag fd.ret, (fd.ret :: locals).map tag,
      framedCode fd.params.length (pre ++ body) post⟩ ∧
    Contracted P ((fd.params ++ fd.ret :: locals).map tag) fd pre body post

def Linked (P : Prog) (m : Image) : Prop :=
  ∀ (i : Nat) (fd : Fun), P[i]? = some fd → ∃ f, m.funcs[i]? = some f ∧ Located P fd f

def Packed (slots : Slots) (Γ : Context) (ρ : Env) (s : State) (ts : List Ty)
    (vs : Env) (t : State) : Prop :=
  Aligned Good ts vs ∧ t.stack = (vs.map word).reverse ++ s.stack ∧
  t.depth = s.depth ∧ Frame slots Γ ρ t

def Sim (P : Prog) (m : Image) (ρ : Env) (e : Expr) (r : Result) : Prop :=
  ∀ {slots Γ ty ops}, Layout P slots Γ e ty ops → ∀ s, Frame slots Γ ρ s →
    Gives m ops s (Post slots Γ ρ s ty) r

def ArgSim (P : Prog) (m : Image) (ρ : Env) (es : List Expr) (r : Results) : Prop :=
  ∀ {slots Γ ts ops}, Pack P slots Γ es ts ops → ∀ s, Frame slots Γ ρ s →
    Gives m ops s (Packed slots Γ ρ s ts) r

end Bridge
