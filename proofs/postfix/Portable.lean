import X86Demo.Proofs.Correct

namespace Portable
open X86 X86.Demo X86.User X86.User.Linux

inductive Tree where
  | const (n : Fin 10)
  | neg (arg : Tree)
  | add (left right : Tree)
  | sub (left right : Tree)
  | mul (left right : Tree)

-- Parse the exact ASCII input independently of the Python proof generator.
def step (stack : List Tree) (token : Nat) : Option (List Tree) :=
  if h : 48 ≤ token ∧ token < 58 then
    if stack.length < 8 then some (.const ⟨token - 48, by omega⟩ :: stack) else none
  else
    match token, stack with
    | 126, x :: tail => some (.neg x :: tail)
    | 43, r :: l :: tail => some (.add l r :: tail)
    | 45, r :: l :: tail => some (.sub l r :: tail)
    | 42, r :: l :: tail => some (.mul l r :: tail)
    | _, _ => none

def parse (source : List Nat) : Option Tree := do
  let tokens := source.filter fun b => !([32, 9, 10, 13].contains b)
  guard (source.length ≤ 128 ∧ tokens.length ≤ 31)
  let stack ← tokens.foldlM step []
  match stack with
  | [t] => some t
  | _ => none

def Tree.expr : Tree → X86.Demo.Expr
  | .const n => .const (Int64.ofNat n.val)
  | .neg a => .un .neg a.expr
  | .add a b => .bin .add a.expr b.expr
  | .sub a b => .bin .sub a.expr b.expr
  | .mul a b => .bin .mul a.expr b.expr

-- The plan follows the upstream compiler's right-first register convention.
def Tree.plan : Tree → List Nat
  | .const n => [48 + n.val]
  | .neg a => a.plan ++ [126]
  | .add a b => b.plan ++ [112] ++ a.plan ++ [114,43]
  | .sub a b => b.plan ++ [112] ++ a.plan ++ [114,45]
  | .mul a b => b.plan ++ [112] ++ a.plan ++ [114,42]

-- The decoder consumes the supplied plan only. Unknown tags are rejected.
def instruction (tag : Nat) : Option X86.Instr :=
  if 48 ≤ tag ∧ tag < 58 then
    some (movImm .rax (Int64.ofNat (tag - 48)).toBitVec)
  else match tag with
    | 126 => some (UnOp.neg.instr .rax)
    | 112 => some (push .rax)
    | 114 => some (pop .rcx)
    | 43 => some (BinOp.add.instr .rax .rcx)
    | 45 => some (BinOp.sub.instr .rax .rcx)
    | 42 => some (BinOp.mul.instr .rax .rcx)
    | _ => none

def decode : List Nat → Option X86.Demo.Code
  | [] => some []
  | tag :: rest =>
    match instruction tag, decode rest with
    | some i, some tail => some (i :: tail)
    | _, _ => none

def assemblePlan (plan : List Nat) : List X86.Byte :=
  match decode plan with
  | none => []
  | some code => elf (assemble ([movImm .rsp (.ofNat 64 stackTop)] ++ code ++ print ++ exit 0))

theorem decode_append (a b : List Nat) (x y : Code)
    (ha : decode a = some x) (hb : decode b = some y) :
    decode (a ++ b) = some (x ++ y) := by
  induction a generalizing x with
  | nil => simp [decode] at ha; subst x; simpa using hb
  | cons tag rest ih =>
    cases htag : instruction tag with
    | none => simp [decode, htag] at ha
    | some i =>
      cases hrest : decode rest with
      | none => simp [decode, htag, hrest] at ha
      | some tail =>
        simp [decode, htag, hrest] at ha
        subst x
        simp [decode, htag, ih tail hrest]

theorem decoded (t : Tree) : decode t.plan = some t.expr.code := by
  induction t with
  | const n =>
    have lower : 48 ≤ 48 + n.val := by omega
    have upper : 48 + n.val < 58 := by have := n.isLt; omega
    have digit : instruction (48 + n.val) =
        some (movImm .rax (Int64.ofNat n.val).toBitVec) := by
      rw [instruction, if_pos ⟨lower, upper⟩, Nat.add_sub_cancel_left] <;> omega
    simp only [Tree.plan, Tree.expr, Expr.code, decode, digit]
  | neg a ih =>
    exact decode_append a.plan [126] a.expr.code [UnOp.neg.instr .rax] ih rfl
  | add a b ia ib =>
    exact decode_append _ [114, 43] _ [pop .rcx, BinOp.add.instr .rax .rcx]
      (decode_append _ _ _ _ (decode_append _ [112] _ [push .rax] ib rfl) ia) rfl
  | sub a b ia ib =>
    exact decode_append _ [114, 45] _ [pop .rcx, BinOp.sub.instr .rax .rcx]
      (decode_append _ _ _ _ (decode_append _ [112] _ [push .rax] ib rfl) ia) rfl
  | mul a b ia ib =>
    exact decode_append _ [114, 42] _ [pop .rcx, BinOp.mul.instr .rax .rcx]
      (decode_append _ _ _ _ (decode_append _ [112] _ [push .rax] ib rfl) ia) rfl

theorem plan_executable (t : Tree) : assemblePlan t.plan = X86.Demo.executable t.expr := by
  rw [assemblePlan, decoded]
  rfl

theorem certified (t : Tree) (plan : List Nat) (image : List X86.Byte)
    (hp : plan = t.plan) (hi : assemblePlan plan = image)
    (hf : X86.Demo.fits (File.ofList image).size) :
    X86.Demo.PrintsWhenRun (.ofList image) s!"{t.expr.eval}\n" := by
  have same : image = X86.Demo.executable t.expr := by
    rw [hp, plan_executable] at hi
    exact hi.symm
  rw [same] at hf ⊢
  exact X86.Demo.compilerCorrect t.expr hf

-- The result refers to the source even when an external tool suggests the tree.
def SourceCorrect (source : List Nat) (image : List X86.Byte) (line : String) : Prop :=
  ∃ t, parse source = some t ∧ s!"{t.expr.eval}\n" = line ∧
    PrintsWhenRun (.ofList image) line

#print axioms plan_executable
#print axioms certified
end Portable
#print axioms X86.Demo.compilerCorrect
