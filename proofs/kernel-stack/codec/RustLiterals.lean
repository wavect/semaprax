/- Relate the two i32.const operands on the scalar string path to the
   active segment at 1024. The table's octets are supplied in traversal
   order. Assume exact UTF-8 bytes, successful appends and lossless lengths.
   No statement about host handles or the separate borrowed-text pool. -/
namespace CoreBytes.Codec.RustLiterals

private def operand (n : Nat) : Bytes :=
  0x41 :: KernelStack.signed 5 (BitVec.ofNat 32 n).toInt

private def pushOperand (prior : Bytes) (n : Nat) : Option Bytes :=
  RustI32.write 5 (prior ++ [0x41]) (BitVec.ofNat 32 n)

private def readOperand : Reader Nat
  | 0x41 :: bs => do
    let (n, tail) ← signedConst false bs
    return ((BitVec.ofInt 32 n).toNat, tail)
  | _ => none

private theorem push_eq (prior : Bytes) (n : Nat) :
    pushOperand prior n = some (prior ++ operand n) := by
  obtain ⟨_, step, eq, _⟩ := RustI32.write_read (BitVec.ofNat 32 n) (prior ++ [0x41]) []
  rw [pushOperand, step, eq, List.append_assoc]
  rfl

private theorem recover (n : Nat) (tail : Bytes) (bound : n < 4294967296) :
    readOperand (operand n ++ tail) = some (n, tail) := by
  let x := BitVec.ofNat 32 n
  have signed : -2147483648 ≤ x.toInt ∧ x.toInt < 2147483648 :=
    ⟨BitVec.le_toInt x, BitVec.toInt_lt⟩
  have raw : x.toNat = n := Nat.mod_eq_of_lt bound
  change readOperand ((0x41 :: KernelStack.signed 5 x.toInt) ++ tail) = _
  rw [List.cons_append, readOperand, read32 x.toInt tail signed]
  change some ((BitVec.ofInt 32 x.toInt).toNat, tail) = _
  rw [BitVec.ofInt_toInt, raw]

def operands (prior : Bytes) (off length : Nat) : Option Bytes := do
  let out ← pushOperand prior off
  pushOperand out length

def readOperands (bs : Bytes) : Option (Nat × Nat × Bytes) := do
  let (off, rest) ← readOperand bs
  let (length, tail) ← readOperand rest
  return (off, length, tail)

theorem operands_read (prior tail : Bytes) (off length : Nat)
    (addr : off < 4294967296) (size : length < 4294967296) :
    ∃ out, operands prior off length = some out ∧
      out = prior ++ (operand off ++ operand length) ∧
      readOperands (out.drop prior.length ++ tail) = some (off, length, tail) := by
  refine ⟨prior ++ (operand off ++ operand length), ?_, rfl, ?_⟩
  · simp [operands, push_eq, List.append_assoc]
  · rw [List.drop_left, List.append_assoc]
    simp [readOperands, recover off _ addr, recover length _ size]

/-- The non-export scalar string path uses the ceiling of the checked
    exclusive end in pages. The sum below is in Nat. Rust uses div_ceil
    directly rather than adding 65535 to an almost-full u32. -/
def pages (body : Bytes) : Nat := (1024 + body.length + 65535) / 65536

theorem pages_exact (body : Bytes) (fits : 1024 + body.length < 4294967296) :
    0 < pages body ∧ pages body ≤ 65536 ∧
    1024 + body.length ≤ pages body * 65536 ∧
    ∀ n, n < pages body → n * 65536 < 1024 + body.length := by
  unfold pages
  refine ⟨by omega, by omega, by omega, ?_⟩
  intro n smaller
  omega

/-- Every occurrence in a successful history, including duplicates, has
    a table entry whose independently decoded operands select exactly
    its original bytes in the independently decoded data section. -/
theorem literal_bytes {history : List Bytes} {t : RustTable.Table} {value : Bytes}
    (built : RustTable.History history t) (present : value ∈ history)
    (codeBefore codeAfter dataBefore dataAfter : Bytes) :
    ∃ off code data body,
      t.offsets value = some off ∧
      operands codeBefore off value.length = some code ∧
      readOperands (code.drop codeBefore.length ++ codeAfter) =
        some (off, value.length, codeAfter) ∧
      RustData.write dataBefore t.bytes = some data ∧
      RustData.read (data.drop dataBefore.length ++ dataAfter) = some (body, dataAfter) ∧
      body = t.bytes ∧ 1024 ≤ off ∧ off + value.length ≤ 1024 + body.length ∧
      off + value.length ≤ pages body * 65536 ∧
      (body.drop (off - 1024)).take value.length = value := by
  obtain ⟨off, found, lower, upper, fits, exactBytes⟩ := RustTable.retrieve built present
  obtain ⟨code, push, _, pair⟩ := operands_read codeBefore codeAfter off value.length
    (by omega) (by omega)
  obtain ⟨data, emit, _, decode⟩ := RustData.write_read dataBefore t.bytes dataAfter fits
  exact ⟨off, code, data, t.bytes, found, push, pair, emit, decode, rfl, lower, upper,
    Nat.le_trans upper (pages_exact t.bytes fits).2.2.1, exactBytes⟩

#print axioms pages_exact
#print axioms operands_read
#print axioms literal_bytes
end CoreBytes.Codec.RustLiterals
