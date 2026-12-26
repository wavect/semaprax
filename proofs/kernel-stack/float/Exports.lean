/-
  Append after the scalar checker through codec/Entries.lean, then
  float/Machine.lean. This file contains no example source or module.
-/
namespace F64Difference.Projected

/-- Only simple, explicitly identified functions. The denotation of the
    selected declaration uses the operation and operand order, independent of names. -/
structure Declaration where
  moduleName : String
  stable : String
  name : String
  first : String
  second : String
  reversed : Bool
  mainId : String
  mainValue : Nat
  mainFirst : Bool
  op : Op

private def operatorText : Op → String
  | .add => " + "
  | .sub => " - "
  | .mul => " * "
  | .div => " / "

private def valid (d : Declaration) : Bool :=
  KernelStack.dotted d.moduleName && KernelStack.dotted d.stable &&
  KernelStack.dotted d.mainId && d.stable != d.mainId &&
  KernelStack.identifier d.name && d.name != "main" &&
  KernelStack.identifier d.first && KernelStack.identifier d.second &&
  d.first != d.second && d.mainValue < 9223372036854775808

def render (d : Declaration) : Bytes :=
  let lhs := if d.reversed then d.second else d.first
  let rhs := if d.reversed then d.first else d.second
  let fn := "@id(\"" ++ d.stable ++ "\")\nfn " ++ d.name ++ "(" ++ d.first ++
    ": f64, " ++ d.second ++ ": f64) -> f64\n{\n    " ++ lhs ++ operatorText d.op ++ rhs ++ "\n}\n"
  let mainText := "@id(\"" ++ d.mainId ++ "\")\nfn main() -> i64\n{\n    " ++
    toString d.mainValue ++ "\n}\n"
  let declarations := if d.mainFirst then mainText ++ "\n" ++ fn else fn ++ "\n" ++ mainText
  ascii ("module " ++ d.moduleName ++ ";\n\n" ++ declarations)

private def digit (n : Nat) := if n < 10 then 48 + n else 87 + n

/-- The selected export's name is computed from its ASCII source identity. -/
def symbol (d : Declaration) : Bytes :=
  ascii "spx_scalar_" ++ (ascii d.stable).flatMap fun c => [digit (c / 16), digit (c % 16)]

structure Bodies where
  target : Nat
  entry : Bytes
  code : Bytes

/-- scan authenticates the seven imports and the single depth global.
    Index arithmetic is defined only for functions above those imports. -/
private def declared (p : CoreBytes.Codec.Parts) (index : Nat) : Option Bytes := do
  guard (7 ≤ index)
  guard (p.declared[index - 7]? == some ([124,124], some 124))
  p.bodies[index - 7]?

/-- Parse the exact local groups. Direct call targets in this first profile
    fit into one canonical unsigned LEB byte. No fixed section offsets. -/
def select (raw name : Bytes) : Option Bodies := do
  let p ← CoreBytes.Codec.scan raw
  let [(exported, wrapper)] := p.exports | none
  guard (exported == name)
  let 0 :: entry ← declared p wrapper | none
  let [0x41,0,0x24,0,0x20,0,0x20,1,0x10,target,0x0b] := entry | none
  guard (target < 128 && target != wrapper)
  let 1 :: 1 :: 124 :: code ← declared p target | none
  return ⟨target, entry, code⟩

private def prologue (target : Nat) : Bytes :=
  [0x41,0,0x24,0,0x20,0,0x20,1,0x10,target,0x0b]

private def compile (op : Op) (reversed : Bool) : Bytes :=
  let reads := if reversed then [0x20,1,0x20,0] else [0x20,0,0x20,1]
  enter ++ reads ++ [op.opcode,0x21,2] ++ leave ++ [0x20,2,0x0b]

def spelled (d : Declaration) (text : Bytes) : Bool :=
  valid d && decide (text = render d)

def accepts (d : Declaration) (text raw : Bytes) : Bool :=
  spelled d text &&
    match select raw (symbol d) with
    | none => false
    | some b => decide (b.entry = prologue b.target) && decide (b.code = compile d.op d.reversed)

private def execute (e : Engine) (b : Bodies) (x y : Bits) (prior : Depth) : Option Answer := do
  let invoke : Call := fun target a c dep log =>
    if target = b.target then
      walk e (fun _ _ _ _ _ => none) b.code ⟨[a,c,0], [], dep, log⟩
    else none
  let s ← walk e invoke b.entry ⟨[x,y], [], prior, []⟩
  let [.f z] := s.stack | none
  return ⟨z, s.depth, s.writes⟩

/-- Execution takes the file and the requested name, not a descriptor,
    expected value or layout hint from a receipt. -/
def run (e : Engine) (raw name : Bytes) (x y : Bits) (prior : Depth) : Option Answer := do
  let b ← select raw name
  execute e b x y prior

-- The machine dispatches on literal bytes, independently of the source
-- operation. Check both operand orders even for addition and multiplication.
set_option maxHeartbeats 3000000 in
private theorem worker_ordered (e : Engine) (op : Op) (rev : Bool) (x y : Bits) :
    walk e (fun _ _ _ _ _ => none) (compile op rev) ⟨[x,y,0#64], [], 0#32, [0#32]⟩ =
      let z := if rev then op.result e y x else op.result e x y
      some ⟨[x,y,z], [.f z], 0, [0,1,0]⟩ := by
  cases op <;> cases rev <;>
    simp [compile, Op.opcode, Op.result, enter, leave, walk, guard]

private theorem execution (e : Engine) (target : Nat) (op : Op) (rev : Bool)
    (x y : Bits) (prior : Depth) :
    execute e ⟨target, prologue target, compile op rev⟩ x y prior =
      some ⟨if rev then op.result e y x else op.result e x y, 0, [0,1,0]⟩ := by
  simp [execute, prologue, walk, worker_ordered]

theorem agrees {d : Declaration} {text raw : Bytes} (checked : accepts d text raw = true)
    (e : Engine) (x y : Bits) (prior : Depth) :
    valid d = true ∧ text = render d ∧
    run e raw (symbol d) x y prior =
      some ⟨if d.reversed then d.op.result e y x else d.op.result e x y, 0, [0,1,0]⟩ := by
  simp only [accepts, spelled, Bool.and_eq_true, decide_eq_true_eq] at checked
  obtain ⟨⟨names, spelled⟩, body⟩ := checked
  refine ⟨names, spelled, ?_⟩
  cases h : select raw (symbol d) with
  | none => simp [h] at body
  | some b =>
    obtain ⟨target, entry, code⟩ := b
    simp only [h, Bool.and_eq_true, decide_eq_true_eq] at body
    obtain ⟨entryEq, codeEq⟩ := body
    subst entry code
    simp only [run, h, Option.bind_eq_bind, Option.bind_some]
    exact execution e target d.op d.reversed x y prior

/-- Transfer a law for precisely the selected Core Wasm opcode. The law
    may relate inputs to a set of allowed output bits, including NaNs. -/
theorem conditional {d : Declaration} {text raw : Bytes} (checked : accepts d text raw = true)
    (e : Engine) (spec : Nat → Bits → Bits → Bits → Prop)
    (engine : ∀ a b, spec d.op.opcode a b (d.op.result e a b)) (x y : Bits) (prior : Depth) :
    ∃ z, (if d.reversed then spec d.op.opcode y x z else spec d.op.opcode x y z) ∧
      run e raw (symbol d) x y prior = some ⟨z, 0, [0,1,0]⟩ := by
  refine ⟨_, ?_, (agrees checked e x y prior).2.2⟩
  cases d.reversed <;> simp [engine]

/-- The caller supplies the literal bytes of the name it wishes to certify.
    A proof of one selected symbol cannot be reported for another. -/
def check (d : Declaration) (text raw name : Bytes) : Bool :=
  accepts d text raw && decide (name = symbol d)

def Certified (d : Declaration) (text raw name : Bytes) : Prop :=
  valid d = true ∧ text = render d ∧ name = symbol d ∧
  ∀ (e : Engine) (x y : Bits) (prior : Depth), run e raw name x y prior =
    some ⟨if d.reversed then d.op.result e y x else d.op.result e x y, 0, [0,1,0]⟩

theorem certifies {d : Declaration} {text raw name : Bytes}
    (checked : check d text raw name = true) : Certified d text raw name := by
  simp only [check, Bool.and_eq_true, decide_eq_true_eq] at checked
  obtain ⟨body, rfl⟩ := checked
  have shape := body
  simp only [accepts, Bool.and_eq_true] at shape
  replace shape := shape.1
  simp only [spelled, Bool.and_eq_true, decide_eq_true_eq] at shape
  exact ⟨shape.1, shape.2, rfl, fun e x y prior => (agrees body e x y prior).2.2⟩

#print axioms certifies
#print axioms agrees
#print axioms conditional

end F64Difference.Projected
