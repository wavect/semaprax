import ProductionNative
import ProductionWasm

namespace NativeRefinement
open ProductionNative

-- The System V AMD64 ABI is assumed at the call boundary. These theorems
-- prove the closed byte-pattern model's result, not a Linux execution theorem
-- or the behavior of an arbitrary printf implementation.
def body (a b c d : Nat) (load : Bytes) (i j k l : Nat) : Bytes :=
  [80,72,141,61,a,b,c,d] ++ load ++ [49,192,232,i,j,k,l,49,192,89,195]

def fmtTarget (entry fmt a b c d : Nat) : Prop :=
  Int.ofNat (entry + 8) + signed a b c d = Int.ofNat fmt

def callTarget (entry plt a b c d : Nat) (load : Bytes) (i j k l : Nat) : Prop :=
  Int.ofNat (entry + (body a b c d load i j k l).length - 4) + signed i j k l = Int.ofNat plt

def bytes4 (a b c d : Nat) : Prop := a < 256 ∧ b < 256 ∧ c < 256 ∧ d < 256

theorem unsigned_i64 (a b c d : Nat) (h : bytes4 a b c d) :
    (0 : Int) ≤ Int.ofNat (unsigned a b c d) ∧
      Int.ofNat (unsigned a b c d) < 9223372036854775808 := by
  rcases h with ⟨ha,hb,hc,hd⟩
  simp [unsigned]
  omega

theorem signed_i64 (a b c d : Nat) (h : bytes4 a b c d) :
    (-9223372036854775808 : Int) ≤ signed a b c d ∧
      signed a b c d < 9223372036854775808 := by
  rcases h with ⟨ha,hb,hc,hd⟩
  unfold signed unsigned
  simp
  split <;> omega

theorem zero (entry fmt plt a b c d i j k l : Nat)
    (_disp : bytes4 a b c d) (_call : bytes4 i j k l)
    (hf : fmtTarget entry fmt a b c d)
    (hp : callTarget entry plt a b c d [49,246] i j k l) :
    folded entry fmt plt (body a b c d [49,246] i j k l) = some 0 := by
  simp [fmtTarget] at hf
  simp [callTarget, body] at hp
  simp [folded, body, guard, hf, hp]

theorem unsigned32 (entry fmt plt a b c d i j k l u v w x : Nat)
    (_disp : bytes4 a b c d) (_call : bytes4 i j k l) (imm : bytes4 u v w x)
    (hf : fmtTarget entry fmt a b c d)
    (hp : callTarget entry plt a b c d [190,u,v,w,x] i j k l) :
    folded entry fmt plt (body a b c d [190,u,v,w,x] i j k l) =
      some (Int.ofNat (unsigned u v w x)) ∧
    (0 : Int) ≤ Int.ofNat (unsigned u v w x) ∧
      Int.ofNat (unsigned u v w x) < 9223372036854775808 := by
  refine ⟨?_, unsigned_i64 u v w x imm⟩
  simp [fmtTarget] at hf
  simp [callTarget, body] at hp
  simp [folded, body, guard, hf, hp]

theorem signed32 (entry fmt plt a b c d i j k l u v w x : Nat)
    (_disp : bytes4 a b c d) (_call : bytes4 i j k l) (imm : bytes4 u v w x)
    (hf : fmtTarget entry fmt a b c d)
    (hp : callTarget entry plt a b c d [72,199,198,u,v,w,x] i j k l) :
    folded entry fmt plt (body a b c d [72,199,198,u,v,w,x] i j k l) =
      some (signed u v w x) ∧
    (-9223372036854775808 : Int) ≤ signed u v w x ∧
      signed u v w x < 9223372036854775808 := by
  refine ⟨?_, signed_i64 u v w x imm⟩
  simp [fmtTarget] at hf
  simp [callTarget, body] at hp
  simp [folded, body, guard, hf, hp]

-- Encode a source value as the shortest of the three allowed load forms.
def load (v : Int) : Bytes :=
  if v = 0 then [49,246]
  else if v < 0 then [72,199,198] ++ word (v + 4294967296).toNat
  else 190 :: word v.toNat

theorem packed (n : Nat) (small : n < 4294967296) :
    unsigned (n % 256) (n / 256 % 256) (n / 65536 % 256) (n / 16777216 % 256) = n := by
  unfold unsigned
  omega

theorem octets (n : Nat) :
    bytes4 (n % 256) (n / 256 % 256) (n / 65536 % 256) (n / 16777216 % 256) := by
  unfold bytes4
  omega

-- Relocations and extraction of the exact main body remain obligations.
-- Source evaluation selects the immediate independently of the ELF reader.
theorem translated (ops : List ProductionWasm.Op) (source text : Bytes)
    (input : ProductionWasm.render ops = source) (v : Int)
    (result : ProductionWasm.meaning source ops input = some v)
    (small : -2147483648 ≤ v ∧ v < 4294967296)
    (entry fmt plt a b c d i j k l : Nat)
    (disp : bytes4 a b c d) (call : bytes4 i j k l)
    (hf : fmtTarget entry fmt a b c d)
    (hp : callTarget entry plt a b c d (load v) i j k l)
    (output : body a b c d (load v) i j k l = text) :
    folded entry fmt plt text = ProductionWasm.meaning source ops input := by
  rw [← output, result]
  unfold load at hp ⊢
  split
  next h =>
    subst v
    exact zero _ _ _ _ _ _ _ _ _ _ _ disp call hf hp
  next hn =>
    simp [hn] at hp
    split
    next neg =>
      simp [neg] at hp
      let n := (v + 4294967296).toNat
      refine Eq.trans (signed32 _ _ _ _ _ _ _ _ _ _ _ _ _ _ _ disp call (octets n) hf hp).1 ?_
      unfold signed
      rw [packed n (by unfold n; omega)]
      have top : ¬ n / 16777216 % 256 < 128 := by unfold n; omega
      simp [top]
      unfold n
      omega
    next nonneg =>
      simp [nonneg] at hp
      refine Eq.trans (unsigned32 _ _ _ _ _ _ _ _ _ _ _ _ _ _ _ disp call (octets v.toNat) hf hp).1 ?_
      rw [packed v.toNat (by omega)]
      simp
      omega

#print axioms packed
#print axioms octets
#print axioms translated
#print axioms unsigned_i64
#print axioms signed_i64
#print axioms zero
#print axioms unsigned32
#print axioms signed32
end NativeRefinement
