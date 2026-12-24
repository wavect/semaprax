/- Core Wasm scalar profile. Independent of Kernel-0, the symbolic stack
   machine and the reference encoder. Function indices include seven imports.
   Lane tags 126 and 127 denote i64 and i32. -/
namespace CoreBytes

abbrev Bytes := List Nat

inductive Op where
  | c32 (value : Int)
  | c64 (value : Int)
  | get (index : Nat)
  | setLocal (index : Nat)
  | tee (index : Nat)
  | globalGet
  | globalSet
  | call (index : Nat)
  | simple (opcode : Nat)
  | branch (result : Option Nat) (yes no : List Op)
  deriving Repr

structure Func where
  params : List Nat
  ret : Nat
  locals : List Nat
  code : List Op
  deriving Repr

structure Image where
  funcs : List Func
  entry : Nat
  deriving Repr

end CoreBytes
