/- Append after Eval. Each successful check carries its own finite derivation.
   An arithmetic fault is a result. Missing premises and exhausted fuel return
   none. Fuel bounds derivation height, including argument-list premises. -/
namespace KernelStack
open Kernel0

local instance (n : Int) : Decidable (fits n) :=
  inferInstanceAs (Decidable (i64Min ≤ n ∧ n ≤ i64Max))

local instance (op : CmpOp) : Decidable (BoolEquality op) := by
  cases op <;> unfold BoolEquality <;> infer_instance

mutual
def check (P : Prog) (fuel : Nat) (ρ : Env) (e : Expr) :
    Option {r : Result // Eval P ρ e r} :=
  match fuel with
  | 0 => none
  | n + 1 =>
    match e with
    | .intLit x =>
      if hx : fits x then some ⟨.ok (.i x), .int x hx⟩ else none
    | .boolLit b => some ⟨.ok (.b b), .bool b⟩
    | .var j =>
      match read : ρ[j]? with
      | none => none
      | some v => some ⟨.ok v, .var read⟩
    | .arith op a b => do
      match ← check P n ρ a with
      | ⟨.error c, l⟩ => return ⟨.error c, .binL op b l⟩
      | ⟨.ok v, l⟩ =>
        match v, l, ← check P n ρ b with
        | _, left, ⟨.error c, r⟩ => return ⟨.error c, .binR op left r⟩
        | .i x, left, ⟨.ok (.i y), r⟩ =>
          if hx : fits x then
            if hy : fits y then return ⟨arith op x y, .bin op left r hx hy⟩
            else none
          else none
        | _, _, _ => none
    | .cmp op a b => do
      match ← check P n ρ a with
      | ⟨.error c, l⟩ => return ⟨.error c, .cmpL op b l⟩
      | ⟨.ok v, l⟩ =>
        match v, l, ← check P n ρ b with
        | _, left, ⟨.error c, r⟩ => return ⟨.error c, .cmpR op left r⟩
        | .i x, left, ⟨.ok (.i y), r⟩ =>
          return ⟨.ok (.b (evalCmp op x y)), .cmpI op left r⟩
        | .b x, left, ⟨.ok (.b y), r⟩ =>
          if hop : BoolEquality op then
            return ⟨.ok (.b (evalBoolCmp op x y)), .cmpB op hop left r⟩
          else none
        | _, _, _ => none
    | .neg a => do
      match ← check P n ρ a with
      | ⟨.error c, h⟩ => return ⟨.error c, .negErr h⟩
      | ⟨.ok (.i x), h⟩ =>
        if hx : fits x then return ⟨negate x, .neg h hx⟩ else none
      | _ => none
    | .not a => do
      match ← check P n ρ a with
      | ⟨.error c, h⟩ => return ⟨.error c, .flipErr h⟩
      | ⟨.ok (.b x), h⟩ => return ⟨.ok (.b (!x)), .flip h⟩
      | _ => none
    | .and a b => do
      match ← check P n ρ a with
      | ⟨.error c, l⟩ => return ⟨.error c, .andErr b l⟩
      | ⟨.ok (.b false), l⟩ => return ⟨.ok (.b false), .andF b l⟩
      | ⟨.ok (.b true), l⟩ =>
        let ⟨r, rhs⟩ ← check P n ρ b
        return ⟨r, .andT l rhs⟩
      | _ => none
    | .or a b => do
      match ← check P n ρ a with
      | ⟨.error c, l⟩ => return ⟨.error c, .orErr b l⟩
      | ⟨.ok (.b true), l⟩ => return ⟨.ok (.b true), .orT b l⟩
      | ⟨.ok (.b false), l⟩ =>
        let ⟨r, rhs⟩ ← check P n ρ b
        return ⟨r, .orF l rhs⟩
      | _ => none
    | .ite a b d => do
      match ← check P n ρ a with
      | ⟨.error c, l⟩ => return ⟨.error c, .condErr b d l⟩
      | ⟨.ok (.b true), l⟩ =>
        let ⟨r, rhs⟩ ← check P n ρ b
        return ⟨r, .yes d l rhs⟩
      | ⟨.ok (.b false), l⟩ =>
        let ⟨r, rhs⟩ ← check P n ρ d
        return ⟨r, .no b l rhs⟩
      | _ => none
    | .letIn a b => do
      match ← check P n ρ a with
      | ⟨.error c, l⟩ => return ⟨.error c, .bindErr b l⟩
      | ⟨.ok v, l⟩ =>
        let ⟨r, body⟩ ← check P n (v :: ρ) b
        return ⟨r, .bind l body⟩
    | .call f args => do
      match ← checkArgs P n ρ args with
      | ⟨.error c, argv⟩ => return ⟨.error c, .argErr f argv⟩
      | ⟨.ok vs, argv⟩ =>
        match lookup : P[f]? with
        | none => none
        | some fd =>
          if arity : vs.length = fd.params.length then
            match ← checkAll P n 1 vs fd.requires with
            | ⟨.error c, pre⟩ => return ⟨.error c, .invoke lookup arity argv (.refused pre)⟩
            | ⟨.ok (), pre⟩ =>
              match ← check P n vs fd.body with
              | ⟨.error c, body⟩ => return ⟨.error c, .invoke lookup arity argv (.failed pre body)⟩
              | ⟨.ok v, body⟩ =>
                match ← checkAll P n 2 (v :: vs) fd.ensures with
                | ⟨.error c, post⟩ =>
                  return ⟨.error c, .invoke lookup arity argv (.broke pre body post)⟩
                | ⟨.ok (), post⟩ => return ⟨.ok v, .invoke lookup arity argv (.value pre body post)⟩
          else none
termination_by structural fuel

def checkArgs (P : Prog) (fuel : Nat) (ρ : Env) (es : List Expr) :
    Option {r : Results // Args P ρ es r} :=
  match fuel with
  | 0 => none
  | n + 1 =>
    match es with
    | [] => some ⟨.ok [], .nil⟩
    | a :: tail => do
      match ← check P n ρ a with
      | ⟨.error c, h⟩ => return ⟨.error c, .headErr tail h⟩
      | ⟨.ok v, h⟩ =>
        match ← checkArgs P n ρ tail with
        | ⟨.error c, t⟩ => return ⟨.error c, .tailErr h t⟩
        | ⟨.ok vs, t⟩ => return ⟨.ok (v :: vs), .cons h t⟩
termination_by structural fuel

def checkAll (P : Prog) (fuel k : Nat) (ρ : Env) (qs : List Expr) :
    Option {r : Except Fault Unit // Checks P k ρ qs r} :=
  match fuel with
  | 0 => none
  | n + 1 =>
    match qs with
    | [] => some ⟨.ok (), .done⟩
    | q :: tail => do
      match ← check P n ρ q with
      | ⟨.error c, h⟩ => return ⟨.error c, .stop tail h⟩
      | ⟨.ok (.b false), h⟩ => return ⟨.error (.contract k), .broken tail h⟩
      | ⟨.ok (.b true), h⟩ =>
        let ⟨r, t⟩ ← checkAll P n k ρ tail
        return ⟨r, .holds h t⟩
      | _ => none
termination_by structural fuel
end

-- Kernel reduction checks argument order and the exact fuel boundary.
private def subtract : Prog := [⟨[.int, .int], .int, .arith .sub (.var 0) (.var 1), [], []⟩]
private def difference : Expr := .call 0 [.intLit 7, .intLit 3]

example : (check subtract 4 [] difference).map (fun v => v.val.toOption) =
    some (some (.i 4)) := by decide
example : (check subtract 3 [] difference).isNone = true := by decide
example : (check [] 2 [] (.cmp .lt (.boolLit true) (.boolLit false))).isNone = true := by decide

-- The first argument selects division by zero before the second can
-- select remainder by zero. The same faulting operation can be skipped.
private def divZero : Expr := .arith .div (.intLit 1) (.intLit 0)
private def remZero : Expr := .arith .mod (.intLit 1) (.intLit 0)
example : (check subtract 5 [] (.call 0 [divZero, remZero])).map
    (fun v => match v.val with | .error c => c | .ok _ => .contract 0) =
    some (.arithmetic 4) := by decide
example : (check [] 2 [] (.and (.boolLit false) (.cmp .eq divZero remZero))).map
    (fun v => v.val.toOption) = some (some (.b false)) := by decide

-- The first false clause stops the call. A fault inside a clause keeps its
-- own code, and `ensures` runs only after the body has a value.
private def clauses : Prog := [⟨[.int], .int, .arith .div (.intLit 6) (.var 0),
  [.cmp .ge (.var 0) (.intLit 0), .cmp .lt (.arith .div (.intLit 9) (.var 0)) (.intLit 9)],
  [.cmp .ne (.var 0) (.var 1)]⟩]
private def outcome (n : Int) : Option (Sum Fault Val) :=
  (check clauses 8 [] (.call 0 [.intLit n])).map fun d =>
    match d.val with | .error c => .inl c | .ok v => .inr v
example : outcome 2 = some (.inr (.i 3)) := by decide
example : outcome (-1) = some (.inl (.contract 1)) := by decide
example : outcome 0 = some (.inl (.arithmetic 4)) := by decide
example : outcome 1 = some (.inl (.contract 1)) := by decide

end KernelStack
