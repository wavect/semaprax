import Portable

namespace Independent
open X86 X86.Demo X86.User X86.User.Linux Portable

def prologue : List Byte := [0x48, 0xbc, 0x00, 0x40, 0x55, 0x55, 0x55, 0x55, 0x00, 0x00]
def epilogue : List Byte := [0x48, 0xc7, 0xc2, 0x0a, 0x00, 0x00, 0x00, 0x52, 0x48, 0x89, 0xc3, 0x48, 0x85, 0xdb, 0x79, 0x03, 0x48, 0xf7, 0xd8, 0x48, 0xc7, 0xc2, 0x00, 0x00, 0x00, 0x00, 0x48, 0xc7, 0xc1, 0x0a, 0x00, 0x00, 0x00, 0x48, 0xf7, 0xf1, 0x48, 0xc7, 0xc1, 0x30, 0x00, 0x00, 0x00, 0x48, 0x01, 0xca, 0x52, 0x48, 0x85, 0xc0, 0x75, 0xdf, 0x48, 0x85, 0xdb, 0x79, 0x08, 0x48, 0xc7, 0xc2, 0x2d, 0x00, 0x00, 0x00, 0x52, 0x48, 0xc7, 0xc0, 0x01, 0x00, 0x00, 0x00, 0x48, 0xc7, 0xc7, 0x01, 0x00, 0x00, 0x00, 0x48, 0x89, 0xe6, 0x48, 0xc7, 0xc2, 0x01, 0x00, 0x00, 0x00, 0x0f, 0x05, 0x48, 0x29, 0xd0, 0x48, 0x85, 0xc0, 0x79, 0x10, 0x48, 0xc7, 0xc0, 0xe7, 0x00, 0x00, 0x00, 0x48, 0xc7, 0xc7, 0x01, 0x00, 0x00, 0x00, 0x0f, 0x05, 0x59, 0x48, 0xb8, 0x00, 0x40, 0x55, 0x55, 0x55, 0x55, 0x00, 0x00, 0x48, 0x29, 0xe0, 0x48, 0x85, 0xc0, 0x75, 0xbb, 0x48, 0xc7, 0xc0, 0xe7, 0x00, 0x00, 0x00, 0x48, 0xc7, 0xc7, 0x00, 0x00, 0x00, 0x00, 0x0f, 0x05]

def code : Tree → List Byte
  | .const n => [0x48, 0xc7, 0xc0, BitVec.ofNat 8 n.val, 0, 0, 0]
  | .neg a => code a ++ [0x48, 0xf7, 0xd8]
  | .add a b => code b ++ [0x50] ++ code a ++ [0x59, 0x48, 0x01, 0xc8]
  | .sub a b => code b ++ [0x50] ++ code a ++ [0x59, 0x48, 0x29, 0xc8]
  | .mul a b => code b ++ [0x50] ++ code a ++ [0x59, 0x48, 0x0f, 0xaf, 0xc1]

def nodes : Tree → Nat
  | .const _ => 1
  | .neg a => nodes a + 1
  | .add a b | .sub a b | .mul a b => nodes a + nodes b + 1

-- The packaging specification is upstream ELF. The machine instructions and
-- fixed runtime above are independent literal byte recipes.
def image (t : Tree) : List Byte := elf (prologue ++ code t ++ epilogue)

theorem prologue_eq : prologue = assemble [movImm .rsp (.ofNat 64 stackTop)] := by
  kernel_rfl

theorem epilogue_eq : epilogue = assemble (print ++ exit 0) := by
  kernel_rfl

theorem const_eq (n : Fin 10) :
    [0x48, 0xc7, 0xc0, BitVec.ofNat 8 n.val, 0, 0, 0] =
      assemble [movImm .rax (Int64.ofNat n.val).toBitVec] := by
  have cases : n.val = 0 ∨ n.val = 1 ∨ n.val = 2 ∨ n.val = 3 ∨ n.val = 4 ∨
      n.val = 5 ∨ n.val = 6 ∨ n.val = 7 ∨ n.val = 8 ∨ n.val = 9 := by
    have := n.isLt
    omega
  rcases n with ⟨n, bound⟩
  simp only at cases
  rcases cases with h | h | h | h | h | h | h | h | h | h <;> subst n <;> kernel_rfl

theorem push_eq : [0x50] = assemble [push .rax] := by kernel_rfl
theorem neg_eq : [0x48,0xf7,0xd8] = assemble [UnOp.neg.instr .rax] := by kernel_rfl
theorem add_eq : [0x59,0x48,0x01,0xc8] = assemble [pop .rcx, BinOp.add.instr .rax .rcx] := by kernel_rfl
theorem sub_eq : [0x59,0x48,0x29,0xc8] = assemble [pop .rcx, BinOp.sub.instr .rax .rcx] := by kernel_rfl
theorem mul_eq : [0x59,0x48,0x0f,0xaf,0xc1] = assemble [pop .rcx, BinOp.mul.instr .rax .rcx] := by kernel_rfl

theorem code_eq (t : Tree) : code t = assemble t.expr.code := by
  induction t with
  | const n => exact const_eq n
  | neg a ih => simp [code, Tree.expr, Expr.code, assemble_append, ih, neg_eq]
  | add a b ia ib => simp [code, Tree.expr, Expr.code, assemble_append, ia, ib, push_eq, add_eq, List.append_assoc]
  | sub a b ia ib => simp [code, Tree.expr, Expr.code, assemble_append, ia, ib, push_eq, sub_eq, List.append_assoc]
  | mul a b ia ib => simp [code, Tree.expr, Expr.code, assemble_append, ia, ib, push_eq, mul_eq, List.append_assoc]

theorem image_eq (t : Tree) : image t = executable t.expr := by
  simp [image, executable, program, assemble_append, prologue_eq, code_eq, epilogue_eq, List.append_assoc]

theorem code_bound (t : Tree) : (code t).length ≤ 7 * nodes t := by
  induction t <;> simp_all [code, nodes, List.length_append] <;> omega

theorem fits_bound (t : Tree) (bound : nodes t ≤ 31) :
    fits (File.ofList (image t)).size := by
  have hc := code_bound t
  have size : (File.ofList (image t)).size = 176 + (10 + (code t).length + 150) := by
    unfold image elf File.ofList
    dsimp only
    rw [List.length_append, List.length_append, List.length_append]
    rfl
  rw [size]
  unfold fits stackSize
  have top : stackTop = 0x555555554000 := rfl
  have page : pageBytes = 4096 := rfl
  rw [top, page]
  unfold base
  omega

theorem certified (t : Tree) (bytes : List X86.Byte) (bound : nodes t ≤ 31)
    (h : image t = bytes) : PrintsWhenRun (.ofList bytes) s!"{t.expr.eval}\n" := by
  rw [← h, image_eq]
  have hf := fits_bound t bound
  rw [image_eq] at hf
  exact compilerCorrect t.expr hf

#print axioms code_eq
#print axioms image_eq
#print axioms fits_bound
#print axioms certified
end Independent
