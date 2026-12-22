import Std

/- Mathematical model of nonnegative input, live SEMAPRAX frames and checked
   i64 addition. The current depth is tested before admitting even n = 0. -/
namespace SumProof

def tri : Nat → Nat
  | 0 => 0
  | n+1 => (n+1) + tri n

theorem closed (n : Nat) : 2 * tri n = n * (n + 1) := by
  induction n with
  | zero => rfl
  | succ n ih =>
    rw [tri, Nat.mul_add, ih, Nat.succ_mul n (n + 1 + 1), Nat.mul_succ n (n + 1)]
    omega

theorem bounded (n : Nat) (h : n ≤ 254) : tri n ≤ 32385 := by
  have p := Nat.mul_le_mul h (Nat.succ_le_succ h)
  change n * (n + 1) ≤ 64770 at p
  rw [← closed] at p
  omega

inductive Outcome where
  | ok (result : Nat)
  | depth
  | overflow
  deriving DecidableEq

def resume (x : Nat) : Outcome → Outcome
  | .ok child =>
    if x + child < 2 ^ 63 then .ok (x + child) else .overflow
  | .depth => .depth
  | .overflow => .overflow

def run : Nat → Nat → Outcome
  | 0, d => if d < 256 then .ok 0 else .depth
  | n+1, d => if d < 256 then resume (n+1) (run n (d+1)) else .depth

theorem exact_result (n d : Nat) (h : 1 ≤ d) :
    run n d = if n + d < 256 then .ok (tri n) else .depth := by
  induction n generalizing d with
  | zero => simp [run, tri]
  | succ n ih =>
    rw [run, ih (d + 1) (by omega)]
    by_cases cap : n + 1 + d < 256
    · have b := bounded (n + 1) (by omega)
      rw [tri] at b
      have safe : n + 1 + tri n < 2 ^ 63 := by omega
      simp [cap, show d < 256 by omega, show n + (d+1) < 256 by omega,
            resume, safe, tri]
    · simp [cap, show ¬ n + (d + 1) < 256 by omega, resume]

theorem entry (n : Nat) :
    run n 1 = if n < 255 then .ok (n * (n + 1) / 2) else .depth := by
  have h := closed n
  rw [exact_result n 1 (by omega), show n * (n + 1) / 2 = tri n by omega]
  simp [show n + 1 < 256 ↔ n < 255 by omega]

#print axioms closed
#print axioms bounded
#print axioms exact_result
#print axioms entry
end SumProof
