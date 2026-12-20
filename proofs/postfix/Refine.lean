import Stack
import Memory

namespace PostfixRefine
open PostfixX86 PostfixMemory

-- A concrete state retains bytes and the numerical stack pointer.  A loaded
-- word is reconstructed from all eight little-endian bytes.
structure Concrete where
  ax : Word
  cx : Word
  ptr : Nat
  mem : Memory

def loaded (s : Concrete) : Word := BitVec.ofNat 64 (load s.mem s.ptr)

-- Each constructor consumes exactly the corresponding x86 instruction.
-- The memory preconditions constrain the owned stack region explicitly.
inductive Step (low high : Nat) : List Nat → Concrete → List Nat → Concrete → Prop
  | digit (s : Concrete) (n : Nat) (rest : List Nat)
      (small : n < 128) (space : low + 8 ≤ s.ptr) (below : s.ptr ≤ high) :
      Step low high (0x6a :: n :: rest) s rest
        ⟨s.ax, s.cx, s.ptr - 8, store s.mem (s.ptr - 8) (BitVec.ofNat 64 n)⟩
  | push (s : Concrete) (rest : List Nat)
      (space : low + 8 ≤ s.ptr) (below : s.ptr ≤ high) :
      Step low high (0x50 :: rest) s rest
        ⟨s.ax, s.cx, s.ptr - 8, store s.mem (s.ptr - 8) s.ax⟩
  | popAx (s : Concrete) (rest : List Nat) (live : s.ptr + 8 ≤ high) :
      Step low high (0x58 :: rest) s rest ⟨loaded s, s.cx, s.ptr + 8, s.mem⟩
  | popCx (s : Concrete) (rest : List Nat) (live : s.ptr + 8 ≤ high) :
      Step low high (0x59 :: rest) s rest ⟨s.ax, loaded s, s.ptr + 8, s.mem⟩
  | neg (s : Concrete) (rest : List Nat) :
      Step low high (0x48 :: 0xf7 :: 0xd8 :: rest) s rest ⟨-s.ax,s.cx,s.ptr,s.mem⟩
  | add (s : Concrete) (rest : List Nat) :
      Step low high (0x48 :: 0x01 :: 0xc8 :: rest) s rest ⟨s.ax+s.cx,s.cx,s.ptr,s.mem⟩
  | sub (s : Concrete) (rest : List Nat) :
      Step low high (0x48 :: 0x29 :: 0xc8 :: rest) s rest ⟨s.ax-s.cx,s.cx,s.ptr,s.mem⟩
  | mul (s : Concrete) (rest : List Nat) :
      Step low high (0x48 :: 0x0f :: 0xaf :: 0xc1 :: rest) s rest ⟨s.ax*s.cx,s.cx,s.ptr,s.mem⟩

inductive Runs (low high : Nat) : List Nat → Concrete → Concrete → Prop
  | done (s : Concrete) : Runs low high [] s s
  | next {before after : List Nat} {s t u : Concrete} :
      Step low high before s after t → Runs low high after t u → Runs low high before s u

-- Every instruction preserves bytes outside the selected stack region.
theorem step_outside {low high : Nat} {before after : List Nat} {s t : Concrete}
    (step : Step low high before s after t) (addr : Nat)
    (outside : addr < low ∨ high ≤ addr) : t.mem addr = s.mem addr := by
  cases step with
  | digit s n rest small space below =>
    apply store_outside
    omega
  | push s rest space below =>
    apply store_outside
    omega
  | popAx | popCx | neg | add | sub | mul => rfl

theorem runs_outside {low high : Nat} {code : List Nat} {s t : Concrete}
    (steps : Runs low high code s t) (addr : Nat)
    (outside : addr < low ∨ high ≤ addr) : t.mem addr = s.mem addr := by
  induction steps with
  | done => rfl
  | next step rest ih => exact ih.trans (step_outside step addr outside)

-- A pop on a represented nonempty stack reads its exact top word.
theorem pop_loaded (s : Concrete) (w : Word) (tail : List Word)
    (rep : represents s.mem s.ptr (w :: tail)) : loaded s = w := by
  have h : load s.mem s.ptr = w.toNat := by rw [load, rep.1, PostfixLinux.read_word]
  simp [loaded, h, BitVec.ofNat_toNat]

#print axioms step_outside
#print axioms runs_outside
#print axioms pop_loaded
end PostfixRefine
