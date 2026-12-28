namespace CoreBytes.StackProof
open Kernel0 Bridge

-- Count nested operations as well as straight-line instructions.
def weight : List Op → Nat
  | [] => 0
  | .branch _ yes no :: ops => 1 + weight yes + weight no + weight ops
  | _ :: ops => 1 + weight ops

inductive Typed (phase : Nat) (targets : List Sig) (arity : Nat) (slots : List Nat) :
    List Op → List Nat → List Nat → Prop where
  | empty {s} : Typed phase targets arity slots [] s s
  | join {l r s t u} (a : Typed phase targets arity slots l s t) (b : Typed phase targets arity slots r t u) :
      Typed phase targets arity slots (l ++ r) s u
  | num {s} (x : Int) : Typed phase targets arity slots [.c64 x] s (126 :: s)
  | flag {s} (b : Bool) :
      Typed phase targets arity slots [.c32 (if b then 1 else 0)] s (127 :: s)
  | get {s i t} (ok : phase = 2 ∨ i ≠ arity) (atIndex : slots[i]? = some t) :
      Typed phase targets arity slots [.get i] s (t :: s)
  | put {s i t} (ok : arity < i) (atIndex : slots[i]? = some t) :
      Typed phase targets arity slots [.setLocal i] (t :: s) s
  | invoke {s f params t} (found : targets[f]? = some (params, some t)) :
      Typed phase targets arity slots [.call f] (params.reverse ++ s) (t :: s)
  | flip {s} : Typed phase targets arity slots [.simple 69] (127 :: s) (127 :: s)
  | cmp {s} (ty : Ty) (op : CmpOp) (valid : ty = .bool → BoolEquality op) :
      Typed phase targets arity slots [.simple (cmpByte ty op)] (tag ty :: tag ty :: s) (127 :: s)
  | tee {s i t} (ok : arity < i) (atIndex : slots[i]? = some t) :
      Typed phase targets arity slots [.tee i] (t :: s) (t :: s)
  | code {s i args t} (known : inlineSig i = some (args, t)) :
      Typed phase targets arity slots [.simple i] (args ++ s) (t :: s)
  | cond {s l r t} (a : Typed phase targets arity slots l [] [t]) (b : Typed phase targets arity slots r [] [t]) :
      Typed phase targets arity slots [.branch (some t) l r] (127 :: s) (t :: s)
  | refuse {s} : Typed phase targets arity slots
      [.branch none [.c32 phase, .call 6, .simple 0] []] (127 :: s) s

def Above (arity : Nat) : List Op → Prop
  | [] => True
  | .branch _ yes no :: ops => Above arity yes ∧ Above arity no ∧ Above arity ops
  | .setLocal i :: ops => arity < i ∧ Above arity ops
  | .tee i :: ops => arity < i ∧ Above arity ops
  | _ :: ops => Above arity ops

end CoreBytes.StackProof
