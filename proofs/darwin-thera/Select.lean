import Std

/- Two leaf templates. The Python extractor binds the word lists below to
   the final executable. Semantics here use subtraction flags directly. -/
namespace Select

abbrev Word := BitVec 64

def clipWords : List Nat := [0xeb01001f, 0x9a81b000, 0xd65f03c0]
def bucketWords : List Nat :=
  [0xf100501f, 0x52800048, 0x9a883508, 0xf100281f, 0x9a9fa500, 0xd65f03c0]

-- SUBS XZR,x,y. The 65th bit of x + ~y + 1 gives carry (no borrow).
def carry (x y : Word) : Bool :=
  ((x.zeroExtend 65) + ((~~~y).zeroExtend 65) + 1).msb

def overflow (x y : Word) : Bool :=
  (x.msb != y.msb) && ((x - y).msb != x.msb)

def lt (x y : Word) : Bool := (x - y).msb != overflow x y

theorem signed_cmp (x y : Word) : lt x y = x.slt y := by
  unfold lt overflow
  bv_decide

theorem unsigned_cmp (x y : Word) : carry x y = !x.ult y := by
  unfold carry
  bv_decide

-- CMP x,y followed by CSEL x,x,y,LT.
def clip (x y : Word) : Word := if lt x y then x else y

theorem clip_correct (x y : Word) :
    clip x y = if y.slt x then y else x := by
  unfold clip
  rw [signed_cmp]
  bv_decide

-- CMP x,hi; MOV W8,2; CSINC X8,X8,X8,LO; CMP x,lo; CSINC X0,X8,XZR,GE.
def bucket (x lo hi : Word) : Word :=
  let tmp : Word := if !(carry x hi) then 2 else 2 + 1
  if !(lt x lo) then tmp else 0 + 1

-- The final signed comparison screens out negative inputs. This justifies
-- the earlier unsigned comparison for every pair of nonnegative thresholds.
theorem bucket_correct (x lo hi : Word) (hl : lo.msb = false) (hh : hi.msb = false) :
    bucket x lo hi = if x.slt lo then 1 else if x.slt hi then 2 else 3 := by
  unfold bucket
  rw [unsigned_cmp, signed_cmp]
  bv_decide

theorem bucket_10_20 (x : Word) :
    bucket x 10 20 = if x.slt 10 then 1 else if x.slt 20 then 2 else 3 :=
  bucket_correct x 10 20 rfl rfl

-- Exact template recognizer. Other machine code has no interpretation here.
def template (words : List Nat) (x y : Word) : Option Word :=
  match words with
  | [0xeb01001f, 0x9a81b000, 0xd65f03c0] => some (clip x y)
  | [0xf100501f, 0x52800048, 0x9a883508, 0xf100281f, 0x9a9fa500, 0xd65f03c0] =>
      some (bucket x 10 20)
  | _ => none

theorem linked_clip (x y : Word) :
    template clipWords x y = some (if y.slt x then y else x) := by
  exact congrArg some (clip_correct x y)

theorem linked_bucket (x y : Word) :
    template bucketWords x y = some (if x.slt 10 then 1 else if x.slt 20 then 2 else 3) := by
  exact congrArg some (bucket_10_20 x)

#print axioms linked_clip
#print axioms linked_bucket
#eval IO.println (toString clipWords)
#eval IO.println (toString bucketWords)
end Select
