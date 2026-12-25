/- Append after Source. Programs whose bodies may print literals and `i64`
   values between their bindings. `say` is the meaning: a result and the bytes
   written before it, in order. Replacing each print by an expression that only
   evaluates its numbers gives a program without output, and `silent_eval`
   shows that it has the same result. -/
namespace KernelStack
open Kernel0

/-- The argument of a print statement as written. -/
inductive Message where
  | text (bytes : List Nat)
  | number (e : Expr)
  | join (a b : Message)
  -- `string_format`: a field for each number.
  | format (parts : List (Sum (List Nat) Expr))
  deriving Repr

def Message.parts : Message → List (Sum (List Nat) Expr)
  | .text bytes => [.inl bytes]
  | .number e => [.inr e]
  | .join a b => a.parts ++ b.parts
  | .format parts => parts

/-- `line` is `println` and adds a newline. As in the module, a print statement
    binds index zero to a value, 0, which stands for the unread byte count. -/
inductive Talk where
  | done (e : Expr)
  | bind (e : Expr) (rest : Talk)
  | print (stderr line : Bool) (message : Message) (rest : Talk)
  deriving Repr

structure TalkFun where
  params : List Ty
  ret : Ty
  body : Talk
  requires : List Expr
  ensures : List Expr
  deriving Repr

/-- Chunks in the order of writing. `true` is standard error. -/
abbrev Written := List (Bool × List Nat)
abbrev Said (α : Type) := Option (Except Fault α × Written)

def tell (r : Except Fault α) (w : Written := []) : Said α := some (r, w)

/-- Continue with the value. A fault ends the evaluation. -/
def andThen (x : Said α) (f : α → Said β) : Said β :=
  match x with
  | none => none
  | some (.error c, w) => some (.error c, w)
  | some (.ok a, w) => (f a).map fun p => (p.1, w ++ p.2)

/-- The decimal digits of a signed number in ASCII. -/
def digits (n : Int) : List Nat := (toString n).toList.map Char.toNat

local instance (n : Int) : Decidable (fits n) :=
  inferInstanceAs (Decidable (i64Min ≤ n ∧ n ≤ i64Max))

private def sayArith (op : ArithOp) : Val → Val → Said Val
  | .i x, .i y => if fits x ∧ fits y then tell (arith op x y) else none
  | _, _ => none

private def sayCmp (op : CmpOp) : Val → Val → Said Val
  | .i x, .i y => tell (.ok (.b (evalCmp op x y)))
  | .b x, .b y => if op = .eq ∨ op = .ne then tell (.ok (.b (evalBoolCmp op x y))) else none
  | _, _ => none

private def sayNeg : Val → Said Val
  | .i x => if fits x then tell (negate x) else none
  | _ => none

private def onBool (yes no : Said α) : Val → Said α
  | .b true => yes
  | .b false => no
  | _ => none

mutual
def say (P : List TalkFun) (fuel : Nat) (ρ : Env) (e : Expr) : Said Val :=
  match fuel with
  | 0 => none
  | n + 1 =>
    match e with
    | .intLit x => if fits x then tell (.ok (.i x)) else none
    | .boolLit b => tell (.ok (.b b))
    | .var j =>
      match ρ[j]? with
      | none => none
      | some v => tell (.ok v)
    | .arith op a b => andThen (say P n ρ a) fun x => andThen (say P n ρ b) (sayArith op x)
    | .cmp op a b => andThen (say P n ρ a) fun x => andThen (say P n ρ b) (sayCmp op x)
    | .neg a => andThen (say P n ρ a) sayNeg
    | .not a => andThen (say P n ρ a) (onBool (tell (.ok (.b false))) (tell (.ok (.b true))))
    | .and a b => andThen (say P n ρ a) (onBool (say P n ρ b) (tell (.ok (.b false))))
    | .or a b => andThen (say P n ρ a) (onBool (tell (.ok (.b true))) (say P n ρ b))
    | .ite a b d => andThen (say P n ρ a) (onBool (say P n ρ b) (say P n ρ d))
    | .letIn a b => andThen (say P n ρ a) fun v => say P n (v :: ρ) b
    | .call f args => andThen (sayArgs P n ρ args) fun vs =>
      match P[f]? with
      | none => none
      | some fd =>
        if vs.length = fd.params.length then
          andThen (sayAll P n 1 vs fd.requires) fun _ =>
          andThen (sayBody P n vs fd.body) fun v =>
          andThen (sayAll P n 2 (v :: vs) fd.ensures) fun _ => tell (.ok v)
        else none
termination_by structural fuel

def sayArgs (P : List TalkFun) (fuel : Nat) (ρ : Env) (es : List Expr) : Said (List Val) :=
  match fuel with
  | 0 => none
  | n + 1 =>
    match es with
    | [] => tell (.ok [])
    | a :: tail =>
      andThen (say P n ρ a) fun v => andThen (sayArgs P n ρ tail) fun vs => tell (.ok (v :: vs))
termination_by structural fuel

/-- The clauses in source order, up to the first that does not hold. -/
def sayAll (P : List TalkFun) (fuel k : Nat) (ρ : Env) (qs : List Expr) : Said Unit :=
  match fuel with
  | 0 => none
  | n + 1 =>
    match qs with
    | [] => tell (.ok ())
    | q :: tail =>
      andThen (say P n ρ q) (onBool (sayAll P n k ρ tail) (tell (.error (.contract k))))
termination_by structural fuel

/-- All numbers of a message are evaluated before the message is written. -/
def sayParts (P : List TalkFun) (fuel : Nat) (ρ : Env) (parts : List (Sum (List Nat) Expr)) :
    Said (List Nat) :=
  match fuel with
  | 0 => none
  | n + 1 =>
    match parts with
    | [] => tell (.ok [])
    | .inl bytes :: tail => andThen (sayParts P n ρ tail) fun rest => tell (.ok (bytes ++ rest))
    | .inr e :: tail => andThen (say P n ρ e) fun v =>
      match v with
      | .i x => if fits x then
          andThen (sayParts P n ρ tail) fun rest => tell (.ok (digits x ++ rest))
        else none
      | .b _ => none
termination_by structural fuel

def sayBody (P : List TalkFun) (fuel : Nat) (ρ : Env) (t : Talk) : Said Val :=
  match fuel with
  | 0 => none
  | n + 1 =>
    match t with
    | .done e => say P n ρ e
    | .bind e rest => andThen (say P n ρ e) fun v => sayBody P n (v :: ρ) rest
    | .print err line message rest =>
      andThen (sayParts P n ρ message.parts) fun bytes =>
      andThen (tell (.ok ()) [(err, bytes ++ if line then [10] else [])]) fun _ =>
      sayBody P n (.i 0 :: ρ) rest
termination_by structural fuel
end

/-- Evaluates the numbers from left to right. The value is 0. -/
def silentParts (acc : Expr) : List (Sum (List Nat) Expr) → Expr
  | [] => acc
  | .inl _ :: tail => silentParts acc tail
  | .inr e :: tail => silentParts (.arith .add acc (.arith .mul e (.intLit 0))) tail

def Talk.silent : Talk → Expr
  | .done e => e
  | .bind e rest => .letIn e rest.silent
  | .print _ _ message rest => .letIn (silentParts (.intLit 0) message.parts) rest.silent

def TalkFun.silent (fd : TalkFun) : Fun :=
  ⟨fd.params, fd.ret, fd.body.silent, fd.requires, fd.ensures⟩

def silent (P : List TalkFun) : Prog := P.map TalkFun.silent

private theorem split {x : Said α} {f : α → Said β} {r w} (h : andThen x f = some (r, w)) :
    (∃ c u, x = some (.error c, u) ∧ r = .error c) ∨
      ∃ a u u', x = some (.ok a, u) ∧ f a = some (r, u') := by
  unfold andThen at h
  split at h
  · contradiction
  · cases h; exact .inl ⟨_, _, rfl, rfl⟩
  · obtain ⟨p, found, eq⟩ := Option.map_eq_some_iff.mp h
    cases eq
    exact .inr ⟨_, _, _, rfl, found⟩

private theorem told {a r : Except Fault α} {w u : Written} (h : tell a w = some (r, u)) :
    r = a := by
  cases h; rfl

private theorem chose {yes no : Said α} {v r w} (h : onBool yes no v = some (r, w)) :
    (v = .b true ∧ yes = some (r, w)) ∨ (v = .b false ∧ no = some (r, w)) := by
  unfold onBool at h
  split at h
  · exact .inl ⟨rfl, h⟩
  · exact .inr ⟨rfl, h⟩
  · contradiction

private theorem zero : fits 0 := by unfold fits; decide

private theorem timesZero (x : Int) : arith .mul x 0 = .ok (.i 0) := by
  simp only [arith, CheckedArith.binary, Int.mul_zero]
  rfl

private structure Sound (P : List TalkFun) (n : Nat) : Prop where
  expr : ∀ {ρ e r w}, say P n ρ e = some (r, w) → Eval (silent P) ρ e r
  args : ∀ {ρ es r w}, sayArgs P n ρ es = some (r, w) → Args (silent P) ρ es r
  all : ∀ {k ρ qs r w}, sayAll P n k ρ qs = some (r, w) → Checks (silent P) k ρ qs r
  parts : ∀ {ρ ps r w acc}, sayParts P n ρ ps = some (r, w) →
    Eval (silent P) ρ acc (.ok (.i 0)) →
    Eval (silent P) ρ (silentParts acc ps) (r.map fun _ => .i 0)
  -- An operand that already failed decides the result.
  body : ∀ {ρ t r w}, sayBody P n ρ t = some (r, w) → Eval (silent P) ρ t.silent r

private theorem spoiled {P ρ acc c} (h : Eval P ρ acc (.error c)) :
    ∀ ps, Eval P ρ (silentParts acc ps) (.error c)
  | [] => h
  | .inl _ :: ps => spoiled h ps
  | .inr _ :: ps => spoiled (.binL _ _ h) ps

private theorem sound (P : List TalkFun) : ∀ n, Sound P n
  | 0 => by constructor <;> intros <;> contradiction
  | n + 1 => by
    have ih := sound P n
    constructor
    case expr =>
      intro ρ e r w h
      cases e with
      | intLit x =>
        simp only [say] at h
        split at h
        · rw [told h]; exact .int x (by assumption)
        · contradiction
      | boolLit b => simp only [say] at h; rw [told h]; exact .bool b
      | var j =>
        simp only [say] at h
        split at h
        · contradiction
        · rw [told h]; exact .var (by assumption)
      | arith op a b =>
        simp only [say] at h
        rcases split h with ⟨c, _, l, rfl⟩ | ⟨x, _, _, l, h⟩
        · exact .binL _ _ (ih.expr l)
        rcases split h with ⟨c, _, k, rfl⟩ | ⟨y, _, _, k, h⟩
        · exact .binR _ (ih.expr l) (ih.expr k)
        unfold sayArith at h
        split at h
        · split at h
          · rename_i good
            rw [told h]; exact .bin _ (ih.expr l) (ih.expr k) good.1 good.2
          · contradiction
        · contradiction
      | cmp op a b =>
        simp only [say] at h
        rcases split h with ⟨c, _, l, rfl⟩ | ⟨x, _, _, l, h⟩
        · exact .cmpL _ _ (ih.expr l)
        rcases split h with ⟨c, _, k, rfl⟩ | ⟨y, _, _, k, h⟩
        · exact .cmpR _ (ih.expr l) (ih.expr k)
        unfold sayCmp at h
        split at h
        · rw [told h]; exact .cmpI _ (ih.expr l) (ih.expr k)
        · split at h
          · rename_i known
            rw [told h]
            exact .cmpB _ (by rcases known with rfl | rfl <;> trivial) (ih.expr l) (ih.expr k)
          · contradiction
        · contradiction
      | neg a =>
        simp only [say] at h
        rcases split h with ⟨c, _, l, rfl⟩ | ⟨x, _, _, l, h⟩
        · exact .negErr (ih.expr l)
        unfold sayNeg at h
        split at h
        · split at h
          · rw [told h]; exact .neg (ih.expr l) (by assumption)
          · contradiction
        · contradiction
      | not a =>
        simp only [say] at h
        rcases split h with ⟨c, _, l, rfl⟩ | ⟨x, _, _, l, h⟩
        · exact .flipErr (ih.expr l)
        rcases chose h with ⟨rfl, h⟩ | ⟨rfl, h⟩ <;> rw [told h] <;> exact .flip (ih.expr l)
      | and a b =>
        simp only [say] at h
        rcases split h with ⟨c, _, l, rfl⟩ | ⟨x, _, _, l, h⟩
        · exact .andErr _ (ih.expr l)
        rcases chose h with ⟨rfl, h⟩ | ⟨rfl, h⟩
        · exact .andT (ih.expr l) (ih.expr h)
        · rw [told h]; exact .andF _ (ih.expr l)
      | or a b =>
        simp only [say] at h
        rcases split h with ⟨c, _, l, rfl⟩ | ⟨x, _, _, l, h⟩
        · exact .orErr _ (ih.expr l)
        rcases chose h with ⟨rfl, h⟩ | ⟨rfl, h⟩
        · rw [told h]; exact .orT _ (ih.expr l)
        · exact .orF (ih.expr l) (ih.expr h)
      | ite a b d =>
        simp only [say] at h
        rcases split h with ⟨c, _, l, rfl⟩ | ⟨x, _, _, l, h⟩
        · exact .condErr _ _ (ih.expr l)
        rcases chose h with ⟨rfl, h⟩ | ⟨rfl, h⟩
        · exact .yes _ (ih.expr l) (ih.expr h)
        · exact .no _ (ih.expr l) (ih.expr h)
      | letIn a b =>
        simp only [say] at h
        rcases split h with ⟨c, _, l, rfl⟩ | ⟨x, _, _, l, h⟩
        · exact .bindErr _ (ih.expr l)
        · exact .bind (ih.expr l) (ih.expr h)
      | call f args =>
        simp only [say] at h
        rcases split h with ⟨c, _, l, rfl⟩ | ⟨vs, _, _, l, h⟩
        · exact .argErr _ (ih.args l)
        split at h
        · contradiction
        rename_i fd found
        split at h
        · rename_i arity
          refine .invoke (fd := fd.silent) (by simp [silent, found]) arity (ih.args l) ?_
          rcases split h with ⟨c, _, pre, rfl⟩ | ⟨_, _, _, pre, h⟩
          · exact .refused (ih.all pre)
          rcases split h with ⟨c, _, body, rfl⟩ | ⟨v, _, _, body, h⟩
          · exact .failed (ih.all pre) (ih.body body)
          rcases split h with ⟨c, _, post, rfl⟩ | ⟨_, _, _, post, h⟩
          · exact .broke (ih.all pre) (ih.body body) (ih.all post)
          rw [told h]
          exact .value (ih.all pre) (ih.body body) (ih.all post)
        · contradiction
    case args =>
      intro ρ es r w h
      cases es with
      | nil => simp only [sayArgs] at h; rw [told h]; exact .nil
      | cons a tail =>
        simp only [sayArgs] at h
        rcases split h with ⟨c, _, l, rfl⟩ | ⟨v, _, _, l, h⟩
        · exact .headErr _ (ih.expr l)
        rcases split h with ⟨c, _, k, rfl⟩ | ⟨vs, _, _, k, h⟩
        · exact .tailErr (ih.expr l) (ih.args k)
        rw [told h]
        exact .cons (ih.expr l) (ih.args k)
    case all =>
      intro k ρ qs r w h
      cases qs with
      | nil => simp only [sayAll] at h; rw [told h]; exact .done
      | cons q tail =>
        simp only [sayAll] at h
        rcases split h with ⟨c, _, l, rfl⟩ | ⟨v, _, _, l, h⟩
        · exact .stop _ (ih.expr l)
        rcases chose h with ⟨rfl, h⟩ | ⟨rfl, h⟩
        · exact .holds (ih.expr l) (ih.all h)
        · rw [told h]; exact .broken _ (ih.expr l)
    case parts =>
      intro ρ ps r w acc h start
      cases ps with
      | nil => simp only [sayParts] at h; rw [told h]; exact start
      | cons p tail =>
        cases p with
        | inl bytes =>
          simp only [sayParts] at h
          rcases split h with ⟨c, _, k, rfl⟩ | ⟨_, _, _, k, h⟩
          · have rest := ih.parts k start; exact rest
          · rw [told h]; have rest := ih.parts k start; exact rest
        | inr e =>
          simp only [sayParts] at h
          rcases split h with ⟨c, _, l, rfl⟩ | ⟨v, _, _, l, h⟩
          · exact spoiled (.binR _ start (.binL _ _ (ih.expr l))) tail
          split at h
          · rename_i x
            split at h
            · rename_i good
              have product := Eval.bin .mul (ih.expr l) (.int 0 zero) good zero
              rw [timesZero] at product
              have next : Eval (silent P) ρ (.arith .add acc (.arith .mul e (.intLit 0)))
                  (.ok (.i 0)) := .bin .add start product zero zero
              rcases split h with ⟨c, _, k, rfl⟩ | ⟨_, _, _, k, h⟩
              · have rest := ih.parts k next; exact rest
              · rw [told h]; have rest := ih.parts k next; exact rest
            · contradiction
          · contradiction
    case body =>
      intro ρ t r w h
      cases t with
      | done e => simp only [sayBody] at h; exact ih.expr h
      | bind e rest =>
        simp only [sayBody] at h
        rcases split h with ⟨c, _, l, rfl⟩ | ⟨x, _, _, l, h⟩
        · exact .bindErr _ (ih.expr l)
        · exact .bind (ih.expr l) (ih.body h)
      | print err line message rest =>
        simp only [sayBody] at h
        rcases split h with ⟨c, _, l, rfl⟩ | ⟨x, _, _, l, h⟩
        · exact .bindErr _ (ih.parts l (.int 0 zero))
        rcases split h with ⟨c, _, l', rfl⟩ | ⟨_, _, _, _, h⟩
        · cases l'
        · exact .bind (ih.parts l (.int 0 zero)) (ih.body h)

/-- Without its output a printing program has the same result. -/
theorem silent_eval {P n ρ e r w} (h : say P n ρ e = some (r, w)) : Eval (silent P) ρ e r :=
  (sound P n).expr h

private def Keeps (x y : Said α) : Prop := ∀ v, x = some v → y = some v

private theorem same (x : Said α) : Keeps x x := fun _ h => h

private theorem keepThen {x y : Said α} {f g : α → Said β}
    (h : Keeps x y) (k : ∀ a, Keeps (f a) (g a)) : Keeps (andThen x f) (andThen y g) := by
  intro v eq
  match x, h with
  | none, _ => cases eq
  | some (.error c, w), h => rw [h _ rfl]; exact eq
  | some (.ok a, w), h =>
    rw [h _ rfl]
    obtain ⟨p, found, rest⟩ := Option.map_eq_some_iff.mp eq
    exact Option.map_eq_some_iff.mpr ⟨p, k a p found, rest⟩

private theorem keepBool {a b c d : Said α} (h : Keeps a b) (k : Keeps c d) :
    ∀ v, Keeps (onBool a c v) (onBool b d v)
  | .b true => h
  | .b false => k
  | .i _ => same _

private structure More (P : List TalkFun) (n k : Nat) : Prop where
  expr : ∀ ρ e, Keeps (say P n ρ e) (say P k ρ e)
  args : ∀ ρ es, Keeps (sayArgs P n ρ es) (sayArgs P k ρ es)
  all : ∀ c ρ qs, Keeps (sayAll P n c ρ qs) (sayAll P k c ρ qs)
  parts : ∀ ρ ps, Keeps (sayParts P n ρ ps) (sayParts P k ρ ps)
  body : ∀ ρ t, Keeps (sayBody P n ρ t) (sayBody P k ρ t)

private theorem more (P : List TalkFun) : ∀ {n k}, n ≤ k → More P n k
  | 0, _, _ => by constructor <;> intros <;> intro _ h <;> contradiction
  | n + 1, 0, le => by contradiction
  | n + 1, k + 1, le => by
    have ih := more P (Nat.le_of_succ_le_succ le)
    constructor
    case expr =>
      intro ρ e
      cases e <;> simp only [say]
      case intLit | boolLit | var => exact same _
      case arith | cmp => exact keepThen (ih.expr _ _) fun _ => keepThen (ih.expr _ _) fun _ => same _
      case neg | not => exact keepThen (ih.expr _ _) fun _ => same _
      case and => exact keepThen (ih.expr _ _) (keepBool (ih.expr _ _) (same _))
      case or => exact keepThen (ih.expr _ _) (keepBool (same _) (ih.expr _ _))
      case ite => exact keepThen (ih.expr _ _) (keepBool (ih.expr _ _) (ih.expr _ _))
      case letIn => exact keepThen (ih.expr _ _) fun _ => ih.expr _ _
      case call =>
        refine keepThen (ih.args _ _) fun vs => ?_
        split
        · exact same _
        split
        · exact keepThen (ih.all _ _ _) fun _ => keepThen (ih.body _ _) fun _ =>
            keepThen (ih.all _ _ _) fun _ => same _
        · exact same _
    case args =>
      intro ρ es
      cases es <;> simp only [sayArgs]
      · exact same _
      · exact keepThen (ih.expr _ _) fun _ => keepThen (ih.args _ _) fun _ => same _
    case all =>
      intro c ρ qs
      cases qs <;> simp only [sayAll]
      · exact same _
      · exact keepThen (ih.expr _ _) (keepBool (ih.all _ _ _) (same _))
    case parts =>
      intro ρ ps
      rcases ps with _ | ⟨_ | _, _⟩ <;> simp only [sayParts]
      · exact same _
      · exact keepThen (ih.parts _ _) fun _ => same _
      · refine keepThen (ih.expr _ _) fun v => ?_
        cases v
        · simp only
          split
          · exact keepThen (ih.parts _ _) fun _ => same _
          · exact same _
        · exact same _
    case body =>
      intro ρ t
      cases t <;> simp only [sayBody]
      · exact ih.expr _ _
      · exact keepThen (ih.expr _ _) fun _ => ih.body _ _
      · exact keepThen (ih.parts _ _) fun _ => keepThen (same _) fun _ => ih.body _ _

/-- More fuel never changes a result or its output. -/
theorem say_more {P n k ρ e v} (le : n ≤ k) (h : say P n ρ e = some v) : say P k ρ e = some v :=
  (more P le).expr ρ e v h

/-- What a caller of the package reads: both streams after a value, and nothing
    after a fault. -/
structure Output where
  stdout : List Nat
  stderr : List Nat
  deriving Repr, DecidableEq

def stream (err : Bool) (w : Written) : List Nat := (w.filter (·.1 == err)).flatMap (·.2)

def published : Result → Written → Output
  | .error _, _ => ⟨[], []⟩
  | .ok _, w => ⟨stream false w, stream true w⟩

-- The number is evaluated, and a print in its call is written, before the message.
private def nested : List TalkFun :=
  [⟨[], .int, .print false true (.join (.text [97]) (.number (.call 1 [.intLit (-4)])))
      (.done (.intLit 0)), [], []⟩,
   ⟨[.int], .int, .print true false (.number (.var 0)) (.done (.arith .div (.var 1) (.intLit 2))),
      [], []⟩]
example : say nested 12 [] (.call 0 []) =
    some (.ok (.i 0), [(true, [45, 52]), (false, [97, 45, 50, 10])]) := by rfl

#print axioms silent_eval
#print axioms say_more
end KernelStack
