/- Append after Heard and the scalar simulation parts up to Call. The module of a
   program as a function of the program. `image` refuses a program that is not typed,
   or whose calls can nest too deeply, and unless `wide` is set one with assignments,
   loops or early exits. It is written after the compiler's code and is not that code:
   whether both give the same instructions is checked for each module, by comparing
   `image` with the decoded file. -/
namespace Bridge.Speak
open Kernel0 KernelStack CoreBytes

mutual
def up : Op → Ins
  | .branch result yes no => .arms result (ups yes) (ups no)
  | .c32 n => .op (.c32 n)
  | .c64 n => .op (.c64 n)
  | .get i => .op (.get i)
  | .setLocal i => .op (.setLocal i)
  | .tee i => .op (.tee i)
  | .call i => .op (.call i)
  | .globalGet => .op .globalGet
  | .globalSet => .op .globalSet
  | .simple n => .op (.simple n)
def ups : List Op → List Ins
  | [] => []
  | op :: rest => up op :: ups rest
end

/-- What all functions share. The first defined function has index `base`. With
    ranks a call must go to a function of lower rank. `wide` admits assignments,
    loops and early exits. The functions in `tails` start again where they end in a call
    of themselves. -/
structure World where
  P : List TalkFun
  base : Nat
  ranks : Option (List Nat)
  wide : Bool
  tails : List Nat := []

def World.rank (W : World) (f : Nat) : Nat := ((W.ranks.getD [])[f]?).getD 0

/-- What the code of one function may use: its locals, if they are known already,
    the scratch locals of the arithmetic, and the rank below which calls go. Only for
    statements: the local of the result, those of the parameters, which nothing may assign,
    and the function itself if it can start again. -/
structure Site where
  slots : Option Slots
  way : Way
  room : Nat
  home : Nat × Ty := (0, .int)
  held : List Nat := []
  self : Nat := 0

/-- The labels that a branch can go to: the top of the nearest loop, with its end one
    further out, the end of the body, and the start of the function. -/
structure Labels where
  back : Option Nat := none
  out : Option Nat := none
  over : Option Nat := none

def Labels.deeper (L : Labels) (k : Nat) : Labels :=
  ⟨L.back.map (· + k), L.out.map (· + k), L.over.map (· + k)⟩

/-- Those in the body of a loop, which is a loop in a block. -/
def Labels.inside (L : Labels) : Labels := { L.deeper 2 with back := some 0 }

def Site.holds (S : Site) (i : Nat) (ty : Ty) : Bool :=
  match S.slots with
  | none => true
  | some slots => slots[i]? == some (tag ty)

/-- A local of this type that no live binding uses. -/
def Site.free (S : Site) (Γ : Context) (i : Nat) (ty : Ty) : Bool :=
  S.holds i ty && !(Γ.map Prod.fst).contains i

def Site.scratch (S : Site) (Γ : Context) : Bool :=
  match S.way with
  | none => true
  | some k => S.free Γ k .int && S.free Γ (k + 1) .int && S.free Γ (k + 2) .int

/-- `extra` are the types of the locals that the code adds, from the cursor on. -/
structure Piece (α : Type) where
  ty : α
  extra : List Ty
  ops : List Ins

def fitting (n : Int) : Bool := decide (i64Min ≤ n ∧ n ≤ i64Max)

private def positiveLiteral : Expr → Bool
  | .intLit n => decide (0 < n)
  | _ => false

private def zeroLiteral : Expr → Bool
  | .intLit n => decide (n = 0)
  | _ => false

/-- Adding or subtracting literal zero preserves any signed left value.
    A positive literal divisor excludes both faults for any signed dividend.
    The import-based draft still sees every arithmetic operation. -/
def arithmeticCode (way : Way) (op : ArithOp) (rhs : Expr) : List Op :=
  if way.isSome && zeroLiteral rhs then
    match op with
    | .add => [.simple 0x7c]
    | .sub => [.simple 0x7d]
    | _ => arithCode way op
  else if way.isSome && positiveLiteral rhs then
    match op with
    | .div => [.simple 0x7f]
    | .mod => [.simple 0x81]
    | _ => arithCode way op
  else arithCode way op

example : arithmeticCode (some 0) .add (.intLit 1) = arithCode (some 0) .add ∧
    arithmeticCode (some 0) .sub (.var 0) = arithCode (some 0) .sub ∧
    arithmeticCode none .add (.intLit 0) = arithCode none .add ∧
    arithmeticCode none .sub (.intLit 0) = arithCode none .sub := by
  exact ⟨rfl, rfl, rfl, rfl⟩

-- The plain build still needs the checks for zero, signed overflow
-- and unknown divisors. A certified build always calls the import.
example : arithmeticCode (some 0) .div (.intLit 0) = arithCode (some 0) .div ∧
    arithmeticCode (some 0) .mod (.intLit (-1)) = arithCode (some 0) .mod ∧
    arithmeticCode (some 0) .div (.var 0) = arithCode (some 0) .div ∧
    arithmeticCode none .div (.intLit 2) = arithCode none .div ∧
    arithmeticCode none .mod (.intLit 3) = arithCode none .mod := by
  exact ⟨rfl, rfl, rfl, rfl, rfl⟩

/- `Γ` has the bindings in scope and `Δ` the numbers of an unfinished print. -/
mutual
def expr (W : World) (S : Site) (Δ Γ : Context) (n : Nat) : Expr → Option (Piece Ty)
  | .intLit x => if fitting x then some ⟨.int, [], [.op (.c64 x)]⟩ else none
  | .boolLit b => some ⟨.bool, [], [.op (.c32 (if b then 1 else 0))]⟩
  | .var j => (Γ[j]?).map fun p => ⟨p.2, [], [.op (.get p.1)]⟩
  | .arith op a b =>
    (expr W S Δ Γ n a).bind fun x => (expr W S Δ Γ (n + x.extra.length) b).bind fun y =>
      if x.ty = .int ∧ y.ty = .int ∧ S.scratch (Γ ++ Δ) = true then
        some ⟨.int, x.extra ++ y.extra, x.ops ++ (y.ops ++ ups (arithmeticCode S.way op b))⟩
      else none
  | .cmp op a b =>
    (expr W S Δ Γ n a).bind fun x => (expr W S Δ Γ (n + x.extra.length) b).bind fun y =>
      if x.ty = y.ty ∧ (x.ty = .int ∨ op = .eq ∨ op = .ne) then
        some ⟨.bool, x.extra ++ y.extra, x.ops ++ (y.ops ++ [.op (.simple (cmpByte x.ty op))])⟩
      else none
  | .neg a =>
    (expr W S Δ Γ n a).bind fun x =>
      if x.ty = .int ∧ S.scratch (Γ ++ Δ) = true then
        some ⟨.int, x.extra, x.ops ++ ups (negCode S.way)⟩
      else none
  | .not a =>
    (expr W S Δ Γ n a).bind fun x =>
      if x.ty = .bool then some ⟨.bool, x.extra, x.ops ++ [.op (.simple 69)]⟩ else none
  | .and a b =>
    (expr W S Δ Γ n a).bind fun x => (expr W S Δ Γ (n + x.extra.length) b).bind fun y =>
      if x.ty = .bool ∧ y.ty = .bool then
        some ⟨.bool, x.extra ++ y.extra, x.ops ++ [.arms (some 127) y.ops [.op (.c32 0)]]⟩
      else none
  | .or a b =>
    (expr W S Δ Γ n a).bind fun x => (expr W S Δ Γ (n + x.extra.length) b).bind fun y =>
      if x.ty = .bool ∧ y.ty = .bool then
        some ⟨.bool, x.extra ++ y.extra, x.ops ++ [.arms (some 127) [.op (.c32 1)] y.ops]⟩
      else none
  | .ite c a b =>
    (expr W S Δ Γ n c).bind fun g => (expr W S Δ Γ (n + g.extra.length) a).bind fun x =>
      (expr W S Δ Γ (n + g.extra.length + x.extra.length) b).bind fun y =>
      if g.ty = .bool ∧ x.ty = y.ty then
        some ⟨x.ty, g.extra ++ (x.extra ++ y.extra),
          g.ops ++ [.arms (some (tag x.ty)) x.ops y.ops]⟩
      else none
  | .letIn a b =>
    (expr W S Δ Γ n a).bind fun x =>
      (expr W S Δ ((n + x.extra.length, x.ty) :: Γ) (n + x.extra.length + 1) b).bind fun y =>
      if S.free (Γ ++ Δ) (n + x.extra.length) x.ty = true then
        some ⟨y.ty, x.extra ++ (x.ty :: y.extra),
          x.ops ++ (.op (.setLocal (n + x.extra.length)) :: y.ops)⟩
      else none
  | .call f es =>
    (args W S Δ Γ n es).bind fun xs => (W.P[f]?).bind fun fd =>
      if xs.ty = fd.params ∧ (W.ranks = none ∨ W.rank f < S.room) then
        some ⟨fd.ret, xs.extra, xs.ops ++ [.op (.call (W.base + f))]⟩
      else none
def args (W : World) (S : Site) (Δ Γ : Context) (n : Nat) : List Expr → Option (Piece (List Ty))
  | [] => some ⟨[], [], []⟩
  | a :: es =>
    (expr W S Δ Γ n a).bind fun x => (args W S Δ Γ (n + x.extra.length) es).bind fun xs =>
      some ⟨x.ty :: xs.ty, x.extra ++ xs.extra, x.ops ++ xs.ops⟩
end

def demands (W : World) (S : Site) (Γ : Context) (n clause : Nat) :
    List Expr → Option (Piece Unit)
  | [] => some ⟨(), [], []⟩
  | q :: qs =>
    (expr W S [] Γ n q).bind fun x => (demands W S Γ (n + x.extra.length) clause qs).bind fun xs =>
      if x.ty = .bool then
        some ⟨(), x.extra ++ xs.extra, x.ops ++ (ups (demandCode clause) ++ xs.ops)⟩
      else none

/-- A part of a message: bytes, or the local with a number. -/
abbrev Part := Sum (List Nat) Nat

/-- Each number of a message gets a local of its own. -/
def numbers (W : World) (S : Site) (Δ Γ : Context) (n : Nat) :
    List (Sum (List Nat) Expr) → Option (Piece (List Part))
  | [] => some ⟨[], [], []⟩
  | .inl bytes :: tail => (numbers W S Δ Γ n tail).map fun x => { x with ty := .inl bytes :: x.ty }
  | .inr e :: tail =>
    (expr W S Δ Γ n e).bind fun x =>
      (numbers W S ((n + x.extra.length, .int) :: Δ) Γ (n + x.extra.length + 1) tail).bind fun y =>
      if x.ty = .int ∧ S.free (Γ ++ Δ) (n + x.extra.length) .int = true then
        some ⟨.inr (n + x.extra.length) :: y.ty, x.extra ++ (.int :: y.extra),
          x.ops ++ (.op (.setLocal (n + x.extra.length)) :: y.ops)⟩
      else none

/-- Neighbouring literals are one part. -/
def glue : List Part → List Part
  | [] => []
  | .inr i :: rest => .inr i :: glue rest
  | .inl a :: rest =>
    match glue rest with
    | .inl b :: more => .inl (a ++ b) :: more
    | more => .inl a :: more

def packed : List Nat → Nat
  | [] => 0
  | b :: bs => b + 256 * packed bs

def stderrBit (err : Bool) : Int := if err then 1 else 0

/-- One call for each 8 bytes and for the rest. -/
def literal (err : Bool) : Nat → List Nat → List Ins
  | 0, _ | _, [] => []
  | fuel + 1, bytes =>
    let word := bytes.take 8
    .op (.c64 (BitVec.ofNat 64 (packed word)).toInt) ::
      .op (.c32 (16 * stderrBit err + word.length)) :: .op (.call 7) ::
      literal err fuel (bytes.drop 8)

def write (err : Bool) : List Part → List Ins
  | [] => []
  | .inl bytes :: rest => literal err bytes.length bytes ++ write err rest
  | .inr i :: rest => .op (.get i) :: .op (.c32 (stderrBit err)) :: .op (.call 8) :: write err rest

def clean : List Part → Bool
  | [] => true
  | .inl bytes :: rest => bytes.all (· < 256) && clean rest
  | .inr _ :: rest => clean rest

def ending (line : Bool) : List Part := if line then [.inl [10]] else []

/-- Whether all ends of a block have a value, or none of them. The arms of an `if`
    between statements have none. An early exit fits both. -/
def endsWith (value : Bool) : Talk → Bool
  | .done _ => value
  | .close => !value
  | .leave _ | .give _ => true
  | .fork _ a b => endsWith value a && endsWith value b
  | .bind _ rest | .act _ rest | .print _ _ _ rest | .when _ _ _ rest | .set _ _ rest
  | .loop _ _ rest | .count _ _ _ rest => endsWith value rest
  | .turn .. => false

/-- The type of an `if` whose arms have these, where `none` is an arm that never ends. -/
def meet : Option Ty → Option Ty → Option (Option Ty)
  | none, b => some b
  | a, none => some a
  | some a, some b => if a = b then some (some a) else none

/-- The value of a turn is dropped. -/
def again (ty : Option Ty) : List Ins := (if ty.isSome then [.drop] else []) ++ [.jump 0]

/-- The guarded increment in a plain build needs only i64.add. The
    import-based draft still counts this operation for scratch allocation. -/
def increment : Way → List Op
  | none => arithCode none .add
  | some _ => [.simple 0x7c]

/-- One turn of a `for`: test, take the number, and count. -/
def spin (way : Way) (c e i : Nat) : List Ins :=
  [.op (.get c), .op (.get e), .op (.simple (cmpByte .int .lt)), .op (.simple 69), .jumpIf 1,
    .op (.get c), .op (.setLocal i), .op (.get c), .op (.c64 1)] ++
    (ups (increment way) ++ [.op (.setLocal c)])

/-- The last arguments are on top. -/
def restart : Nat → List Ins
  | 0 => []
  | k + 1 => .op (.setLocal k) :: restart k

/-- An expression whose value is the value of the function. A call of the function itself
    there sets the parameters and goes to the start, which is the label `over`. -/
def last (W : World) (S : Site) (Γ : Context) (over n : Nat) :
    Expr → Option (Piece Ty)
  | .and a b =>
    (expr W S [] Γ n a).bind fun x => (last W S Γ (over + 1) (n + x.extra.length) b).bind fun y =>
      if x.ty = .bool ∧ y.ty = .bool then
        some ⟨.bool, x.extra ++ y.extra, x.ops ++ [.arms (some 127) y.ops [.op (.c32 0)]]⟩
      else none
  | .or a b =>
    (expr W S [] Γ n a).bind fun x => (last W S Γ (over + 1) (n + x.extra.length) b).bind fun y =>
      if x.ty = .bool ∧ y.ty = .bool then
        some ⟨.bool, x.extra ++ y.extra, x.ops ++ [.arms (some 127) [.op (.c32 1)] y.ops]⟩
      else none
  | .ite c a b =>
    (expr W S [] Γ n c).bind fun g => (last W S Γ (over + 1) (n + g.extra.length) a).bind fun x =>
      (last W S Γ (over + 1) (n + g.extra.length + x.extra.length) b).bind fun y =>
      if g.ty = .bool ∧ x.ty = y.ty then
        some ⟨x.ty, g.extra ++ (x.extra ++ y.extra),
          g.ops ++ [.arms (some (tag x.ty)) x.ops y.ops]⟩
      else none
  | .call f es =>
    if f = S.self then
      (args W S [] Γ n es).bind fun xs => (W.P[f]?).bind fun fd =>
        if xs.ty = fd.params then
          some ⟨fd.ret, xs.extra, xs.ops ++ (restart fd.params.length ++ [.jump over])⟩
        else none
    else expr W S [] Γ n (.call f es)
  | e => expr W S [] Γ n e

/-- An expression whose value is the value of the function. -/
def ended (W : World) (S : Site) (L : Labels) (Γ : Context) (n : Nat) (e : Expr) :
    Option (Piece Ty) :=
  match L.over with
  | none => expr W S [] Γ n e
  | some k => last W S Γ k n e

theorem ended_plain {W S L Γ n e} (h : Labels.over L = none) :
    ended W S L Γ n e = expr W S [] Γ n e := by simp only [ended, h]

theorem Labels.deeper_plain {L : Labels} (h : L.over = none) (k : Nat) :
    (L.deeper k).over = none := by simp [Labels.deeper, h]

/-- A block without a value leaves the number 0. The type is that of the value, or
    none when the block always leaves early. -/
def talk (W : World) (S : Site) (L : Labels) (Γ : Context) (n : Nat) :
    Talk → Option (Piece (Option Ty))
  | .done e => (ended W S L Γ n e).map fun x => ⟨some x.ty, x.extra, x.ops⟩
  | .close => some ⟨some .int, [], [.op (.c64 0)]⟩
  | .fork c a b =>
    (expr W S [] Γ n c).bind fun g => (talk W S (L.deeper 1) Γ (n + g.extra.length) a).bind fun x =>
      (talk W S (L.deeper 1) Γ (n + g.extra.length + x.extra.length) b).bind fun y =>
      (meet x.ty y.ty).bind fun ty =>
      if g.ty = .bool then
        some ⟨ty, g.extra ++ (x.extra ++ y.extra),
          g.ops ++ [.arms (ty.map tag) x.ops y.ops]⟩
      else none
  | .bind e rest | .act e rest =>
    (expr W S [] Γ n e).bind fun x =>
      (talk W S L ((n + x.extra.length, x.ty) :: Γ) (n + x.extra.length + 1) rest).bind fun y =>
      if S.free (Γ ++ []) (n + x.extra.length) x.ty = true then
        some ⟨y.ty, x.extra ++ (x.ty :: y.extra),
          x.ops ++ (.op (.setLocal (n + x.extra.length)) :: y.ops)⟩
      else none
  | .print err line message rest =>
    (numbers W S [] Γ n message.parts).bind fun x =>
      (talk W S L ((n + x.extra.length, .int) :: Γ) (n + x.extra.length + 1) rest).bind fun y =>
      if W.base = 9 ∧ clean (glue (x.ty ++ ending line)) = true ∧
          S.free (Γ ++ []) (n + x.extra.length) .int = true then
        some ⟨y.ty, x.extra ++ (.int :: y.extra),
          x.ops ++ (write err (glue (x.ty ++ ending line)) ++
            ([.op (.c64 0)] ++ (.op (.setLocal (n + x.extra.length)) :: y.ops)))⟩
      else none
  | .when c a b rest =>
    (expr W S [] Γ n c).bind fun g => (talk W S (L.deeper 1) Γ (n + g.extra.length) a).bind fun x =>
      (talk W S (L.deeper 1) Γ (n + g.extra.length + x.extra.length) b).bind fun y =>
      let i := n + g.extra.length + x.extra.length + y.extra.length
      (talk W S L ((i, .int) :: Γ) (i + 1) rest).bind fun z =>
      if g.ty = .bool ∧ meet x.ty y.ty = some (some .int) ∧ S.free (Γ ++ []) i .int = true ∧
          endsWith false a = true ∧ endsWith false b = true then
        some ⟨z.ty, g.extra ++ (x.extra ++ (y.extra ++ (.int :: z.extra))),
          (g.ops ++ [.arms (some 126) x.ops y.ops]) ++ (.op (.setLocal i) :: z.ops)⟩
      else none
  | .set j e rest =>
    (expr W S [] Γ n e).bind fun x => (Γ[j]?).bind fun p =>
      (talk W S L Γ (n + x.extra.length) rest).bind fun y =>
      if W.wide = true ∧ p.2 = x.ty ∧ S.holds p.1 x.ty = true ∧ S.held.contains p.1 = false ∧
          ((Γ.eraseIdx j).map Prod.fst).contains p.1 = false then
        some ⟨y.ty, x.extra ++ y.extra, x.ops ++ (.op (.setLocal p.1) :: y.ops)⟩
      else none
  | .leave more =>
    (L.back).bind fun k =>
      if W.wide = true then some ⟨none, [], [.jump (if more then k else k + 1)]⟩ else none
  | .give e =>
    (ended W S L Γ n e).bind fun x => (L.out).bind fun k =>
      if W.wide = true ∧ x.ty = S.home.2 ∧ S.free (Γ ++ []) S.home.1 x.ty = true then
        some ⟨none, x.extra, x.ops ++ [.op (.setLocal S.home.1), .jump k]⟩
      else none
  | .loop c body rest =>
    (expr W S [] Γ n c).bind fun g =>
      (talk W S L.inside Γ (n + g.extra.length) body).bind fun x =>
      (talk W S L Γ (n + g.extra.length + x.extra.length) rest).bind fun y =>
      if W.wide = true ∧ g.ty = .bool ∧ endsWith false body = true then
        some ⟨y.ty, g.extra ++ (x.extra ++ y.extra),
          .block [.loop (g.ops ++ ([.op (.simple 69), .jumpIf 1] ++ (x.ops ++ again x.ty)))] ::
            y.ops⟩
      else none
  | .count low high body rest =>
    (expr W S [] Γ n low).bind fun x =>
      let c := n + x.extra.length
      (expr W S [] ((c, .int) :: Γ) (c + 1) high).bind fun y =>
      let e := c + 1 + y.extra.length
      let Γ' : Context := (e, .int) :: (c, .int) :: Γ
      (talk W S L.inside
        ((e + 1, .int) :: Γ') (e + 2) body).bind fun z =>
      (talk W S L Γ' (e + 2 + z.extra.length) rest).bind fun u =>
      if W.wide = true ∧ x.ty = .int ∧ y.ty = .int ∧ S.free (Γ ++ []) c .int = true ∧
          S.free (((c, .int) :: Γ) ++ []) e .int = true ∧
          S.free (Γ' ++ []) (e + 1) .int = true ∧ S.scratch (((e + 1, .int) :: Γ') ++ []) = true ∧
          S.held.contains c = false ∧ endsWith false body = true then
        some ⟨u.ty, x.extra ++ (.int :: (y.extra ++ (.int :: .int :: (z.extra ++ u.extra)))),
          x.ops ++ (.op (.setLocal c) :: (y.ops ++ (.op (.setLocal e) ::
            (.block [.loop (spin S.way c e (e + 1) ++ (z.ops ++ again z.ty))] :: u.ops))))⟩
      else none
  | .turn .. => none

/-- Whether a body has an early exit. The compiler puts such a body in a block. -/
def leaves : Talk → Bool
  | .leave _ | .give _ => true
  | .fork _ a b => leaves a || leaves b
  | .bind _ rest | .act _ rest | .print _ _ _ rest | .set _ _ rest => leaves rest
  | .when _ a b rest => leaves a || leaves b || leaves rest
  | .loop _ body rest | .count _ _ body rest => leaves body || leaves rest
  | _ => false

/-- The body with its value in the local `i`. -/
def homed (exits : Bool) (i : Nat) (x : Piece (Option Ty)) : List Ins :=
  let ops := x.ops ++ if x.ty.isSome then [.op (.setLocal i)] else []
  if exits then [.block ops] else ops

/-- The clauses and the body between the depth guard and the end. The result has
    the local after the parameters. -/
def inner (W : World) (S : Site) (fd : TalkFun) : Option (Piece Unit) :=
  let Γ := paramCtx fd.params
  let i := fd.params.length
  let exits := leaves fd.body
  (demands W S Γ (i + 1) 1 fd.requires).bind fun pre =>
    (talk W { S with home := (i, fd.ret), held := Γ.map Prod.fst }
      { out := if exits then some 0 else none } Γ (i + 1 + pre.extra.length) fd.body).bind fun x =>
    (demands W S ((i, fd.ret) :: Γ) (i + 1 + pre.extra.length + x.extra.length) 2
      fd.ensures).bind fun post =>
    if (x.ty = none ∨ x.ty = some fd.ret) ∧ S.free (Γ ++ []) i fd.ret = true ∧
        endsWith true fd.body = true then
      some ⟨(), pre.extra ++ (x.extra ++ post.extra),
        pre.ops ++ (homed exits i x ++ post.ops)⟩
    else none

/-- `inner` for a function that starts again. Each round tests the clauses. -/
def round (W : World) (S : Site) (f : Nat) (fd : TalkFun) : Option (Piece Unit) :=
  let Γ := paramCtx fd.params
  let i := fd.params.length
  let exits := leaves fd.body
  (demands W S Γ (i + 1) 1 fd.requires).bind fun pre =>
    (talk W { S with home := (i, fd.ret), held := Γ.map Prod.fst, self := f }
      { out := if exits then some 0 else none, over := some (if exits then 1 else 0) } Γ
      (i + 1 + pre.extra.length) fd.body).bind fun x =>
    if (x.ty = none ∨ x.ty = some fd.ret) ∧ S.free (Γ ++ []) i fd.ret = true ∧
        fd.ensures = [] then
      some ⟨(), pre.extra ++ x.extra, [.loop (pre.ops ++ homed exits i x)]⟩
    else none

/-- The code of function `f` between the depth guard and the end. -/
def core (W : World) (S : Site) (f : Nat) (fd : TalkFun) : Option (Piece Unit) :=
  if W.tails.contains f then round W S f fd else inner W S fd

mutual
def calls1 : Ins → List Nat
  | .op (.call i) => [i]
  | .arms _ yes no => calls yes ++ calls no
  | .block body | .loop body => calls body
  | _ => []
def calls : List Ins → List Nat
  | [] => []
  | op :: rest => calls1 op ++ calls rest
end

/-- Without knowledge of the locals: which types and calls the code has. -/
def draft (W : World) (f : Nat) (fd : TalkFun) : Option (Piece Unit) :=
  core { W with ranks := none } { slots := none, way := none, room := 0 } f fd

/-- The code of a function with these added locals. -/
def framed (W : World) (S : Site) (f : Nat) (fd : TalkFun) (extra : List Ty) : Option Routine :=
  let locals := (fd.params ++ fd.ret :: extra).map tag
  (core W { S with slots := some locals } f fd).map fun x =>
    ⟨fd.params.map tag, tag fd.ret, (fd.ret :: extra).map tag,
      ups enter ++ (x.ops ++ ups (leave ++ [.get fd.params.length]))⟩

/-- A plain build reserves three scratch locals after all others when the function
    has `i64` arithmetic. A certified build calls the imports. -/
def function (W : World) (inline : Bool) (f : Nat) (fd : TalkFun) : Option Routine :=
  (draft W f fd).bind fun x =>
    let computes := inline && (calls x.ops).any (· < 6)
    let way := if computes then some (fd.params.length + 1 + x.extra.length) else none
    framed W { slots := none, way, room := W.rank f } f fd (x.extra ++ if computes then [.int, .int, .int] else [])

def functions (W : World) (inline : Bool) : Nat → List TalkFun → Option (List Routine)
  | _, [] => some []
  | f, fd :: rest =>
    (function W inline f fd).bind fun x => (functions W inline (f + 1) rest).map (x :: ·)

/-- Ranks above those of all called functions, unless calls can form a cycle. -/
def ranks (W : World) : List Nat :=
  let callees := W.P.zipIdx.map fun (fd, f) => match draft W f fd with
    | some x => (calls x.ops).filterMap fun i => if W.base ≤ i then some (i - W.base) else none
    | none => []
  W.P.foldl (fun rs _ => callees.map fun fs =>
    fs.foldl (fun r f => max r ((rs[f]?).getD 0 + 1)) 0) (callees.map fun _ => 0)

def prints : Talk → Bool
  | .print .. => true
  | .fork _ a b => prints a || prints b
  | .bind _ rest | .act _ rest | .set _ _ rest => prints rest
  | .when _ a b rest => prints a || prints b || prints rest
  | .loop _ body rest | .count _ _ body rest => prints body || prints rest
  | _ => false

/-- The world of a program. A module that prints has two more imports. -/
-- A tail restart is a branch in the draft. Only calls that remain
-- after lowering contribute to the rank. The full image is checked below.
def world (P : List TalkFun) (ranked wide : Bool) (tails : List Nat := []) : World :=
  let W : World := ⟨P, if P.any (prints ·.body) then 9 else 7, none, wide, tails⟩
  if ranked then { W with ranks := some (ranks W) } else W

/-- The module with entry `main`. With `ranked`, calls nest at most 256 deep. -/
def image (P : List TalkFun) (main : Nat) (inline : Bool) (ranked : Bool := true)
    (wide : Bool := false) (tails : List Nat := []) : Option CoreBytes.Program :=
  let W := world P ranked wide tails
  (P[main]?).bind fun fd =>
    (functions W inline 0 P).bind fun fs =>
    if fd.params = [] ∧ fd.ret = .int ∧ W.rank main < 256 then
      some ⟨W.base, fs ++ [⟨[], 126, [],
        [.op (.c32 0), .op .globalSet, .op (.call (W.base + main))]⟩]⟩
    else none

-- A comparison that the kernel can compute. An `op` never holds a branch.
private def sameOp : Op → Op → Bool
  | .c32 a, .c32 b | .c64 a, .c64 b => a == b
  | .get a, .get b | .setLocal a, .setLocal b | .tee a, .tee b | .call a, .call b
  | .simple a, .simple b => a == b
  | .globalGet, .globalGet | .globalSet, .globalSet => true
  | _, _ => false

private theorem sameOp_eq {a b : Op} (h : sameOp a b = true) : a = b := by
  cases a <;> cases b <;> simp_all [sameOp]

mutual
private def sameIns : Ins → Ins → Bool
  | .op a, .op b => sameOp a b
  | .drop, .drop => true
  | .arms r a b, .arms s c d => r == s && sameCode a c && sameCode b d
  | .block a, .block b | .loop a, .loop b => sameCode a b
  | .jump a, .jump b | .jumpIf a, .jumpIf b => a == b
  | _, _ => false
private def sameCode : List Ins → List Ins → Bool
  | [], [] => true
  | a :: as, b :: bs => sameIns a b && sameCode as bs
  | _, _ => false
end

mutual
private theorem sameIns_eq : ∀ (a b : Ins), sameIns a b = true → a = b
  | .op a, b, h => by
    cases b <;> simp only [sameIns, reduceCtorEq] at h
    rw [sameOp_eq h]
  | .drop, b, h => by cases b <;> simp_all [sameIns]
  | .arms r x y, b, h => by
    cases b <;> simp only [sameIns, Bool.and_eq_true, beq_iff_eq, reduceCtorEq] at h
    rw [h.1.1, sameCode_eq x _ h.1.2, sameCode_eq y _ h.2]
  | .block x, b, h => by
    cases b <;> simp only [sameIns, reduceCtorEq] at h
    rw [sameCode_eq x _ h]
  | .loop x, b, h => by
    cases b <;> simp only [sameIns, reduceCtorEq] at h
    rw [sameCode_eq x _ h]
  | .jump i, b, h | .jumpIf i, b, h => by cases b <;> simp_all [sameIns]
private theorem sameCode_eq : ∀ (a b : List Ins), sameCode a b = true → a = b
  | [], b, h => by cases b <;> simp_all [sameCode]
  | x :: xs, b, h => by
    cases b <;> simp only [sameCode, Bool.and_eq_true, reduceCtorEq] at h
    rw [sameIns_eq x _ h.1, sameCode_eq xs _ h.2]
end

private def sameRoutines : List Routine → List Routine → Bool
  | [], [] => true
  | a :: as, b :: bs => a.params == b.params && a.ret == b.ret && a.locals == b.locals &&
      sameCode a.code b.code && sameRoutines as bs
  | _, _ => false

private theorem sameRoutines_eq : ∀ (a b : List Routine), sameRoutines a b = true → a = b
  | [], b, h => by cases b <;> simp_all [sameRoutines]
  | ⟨p, r, l, c⟩ :: xs, b, h => by
    rcases b with _ | ⟨⟨p', r', l', c'⟩, ys⟩
    · simp [sameRoutines] at h
    simp only [sameRoutines, Bool.and_eq_true, beq_iff_eq] at h
    obtain ⟨⟨⟨⟨rfl, rfl⟩, rfl⟩, code⟩, rest⟩ := h
    rw [sameCode_eq _ _ code, sameRoutines_eq xs ys rest]

/-- Whether a file is the module of a program. -/
def isImage (P : List TalkFun) (main : Nat) (inline ranked : Bool) (file : CoreBytes.Bytes)
    (wide : Bool := false) (tails : List Nat := []) : Bool :=
  match image P main inline ranked wide tails, decodeProgram file with
  | some a, some b => a.imports == b.imports && sameRoutines a.funcs b.funcs
  | _, _ => false

theorem isImage_iff {P main inline ranked file wide tails}
    (h : isImage P main inline ranked file wide tails = true) :
    ∃ m, image P main inline ranked wide tails = some m ∧ decodeProgram file = some m := by
  unfold isImage at h
  split at h
  · rename_i a b built read
    simp only [Bool.and_eq_true, beq_iff_eq] at h
    refine ⟨a, built, read.trans (congrArg some ?_)⟩
    cases a; cases b
    simp only at h
    rw [h.1, sameRoutines_eq _ _ h.2]
  · contradiction
end Bridge.Speak
