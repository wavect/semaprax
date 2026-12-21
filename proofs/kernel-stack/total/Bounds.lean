namespace CoreBytes.StackProof
open CoreBytes.Codec

def Octets (bs : Bytes) : Prop := ∀ n ∈ bs, n < 256

def Allowed : List Op → Prop
  | [] => True
  | .branch none yes no :: ops => no = [] ∧ Allowed yes ∧ Allowed ops
  | .branch (some t) yes no :: ops =>
    lane t = true ∧ Allowed yes ∧ Allowed no ∧ Allowed ops
  | op :: ops => (atom op).isSome = true ∧ Allowed ops

-- This projection is for computing required storage only. The checked
-- writer is the sole authority for producing a file.
def plainStream : List Op → Bytes
  | [] => []
  | .branch none yes _ :: ops => [4,64] ++ plainStream yes ++ [11] ++ plainStream ops
  | .branch (some t) yes no :: ops =>
    [4,t] ++ plainStream yes ++ [5] ++ plainStream no ++ [11] ++ plainStream ops
  | op :: ops =>
    let args := (atom op).getD (0, [])
    args.1 :: (args.2 ++ plainStream ops)

def plainBody (f : Func) : Bytes :=
  KernelStack.count f.locals.length ++
    f.locals.flatMap localBytes ++ (plainStream f.code ++ [11])

def plainTypes (table : List Sig) : Bytes :=
  KernelStack.count table.length ++ table.flatMap sigBytes

def plainIndices (table declared : List Sig) : Bytes :=
  KernelStack.count declared.length ++ declared.flatMap (indexOfSig table)

def plainExports (entry : Nat) : Bytes :=
  1 :: (KernelStack.ascii "semaprax_main" ++ 0 :: KernelStack.count entry)

def plainBodies (bodies : List Bytes) : Bytes :=
  KernelStack.count bodies.length ++ bodies.flatMap KernelStack.vec

def projected (m : Image) : Bytes :=
  let decl := m.funcs.map sigOf
  let table := (hostSigs ++ decl).eraseDups
  envelope (plainTypes table) importBytes (plainIndices table decl) (plainExports m.entry)
    (plainBodies (m.funcs.map plainBody))

end CoreBytes.StackProof
