import Refine
import Checked

namespace PostfixRefine
open PostfixX86 PostfixMemory PostfixStack

-- The upper end is fixed. Each live word occupies eight bytes in the region.
def aligned (lo cap p : Nat) (m : Memory) (xs : List Word) : Prop :=
  lo ≤ p ∧ p + 8 * xs.length = lo + 8 * cap ∧ represents m p xs

def concrete (s : State) (p : Nat) (m : Memory) : Concrete := ⟨s.rax, s.rcx, p, m⟩

def Sim (lo cap : Nat) (bs : List Nat) (s t : State) : Prop :=
  ∀ p m, aligned lo cap p m s.stack →
    ∃ q n, Runs lo (lo + 8 * cap) bs (concrete s p m) (concrete t q n) ∧
      aligned lo cap q n t.stack

variable {lo cap : Nat} {bs rest : List Nat} {s t u : State}

theorem extend (tail : Sim lo cap rest u t)
    (one : ∀ p m, aligned lo cap p m s.stack →
      ∃ q n, Step lo (lo + 8 * cap) bs (concrete s p m) rest (concrete u q n) ∧
        aligned lo cap q n u.stack) : Sim lo cap bs s t := by
  intro p m h
  obtain ⟨q,n,first,hq⟩ := one p m h
  obtain ⟨r,o,more,hr⟩ := tail q n hq
  exact ⟨r,o,.next first more,hr⟩

theorem grow {w : Word} (top : lo + 8 * cap < 2^64) (room : s.stack.length < cap)
    (tail : Sim lo cap rest {s with stack := w :: s.stack} t)
    (push : ∀ z : Concrete, lo + 8 ≤ z.ptr → z.ptr ≤ lo + 8 * cap → z.ax = s.rax →
      Step lo (lo + 8 * cap) bs z rest ⟨z.ax,z.cx,z.ptr - 8,store z.mem (z.ptr - 8) w⟩) :
    Sim lo cap bs s t := by
  apply extend tail
  intro p m h
  obtain ⟨lower,depth,rep⟩ := h
  have space : lo + 8 ≤ p := by omega
  have bounds : region p s.stack := by unfold region; omega
  have keep := (push_refines m p w s.stack (by omega) bounds rep).1
  refine ⟨p-8,store m (p-8) w,push (concrete s p m) space (by simp [concrete]; omega) rfl, ?_⟩
  exact ⟨by omega,by simp only [List.length_cons]; omega,keep⟩

theorem simulate (lo cap : Nat) (bs : List Nat) (s t : State)
    (top : lo + 8 * cap < 2^64) :
    execBounded cap bs s = some t → Sim lo cap bs s t := by
  fun_induction execBounded cap bs s
  all_goals intro ok
  all_goals try contradiction
  · cases ok
    exact fun p m h => ⟨p,m,.done _,h⟩
  · rename_i cond ih
    apply grow top cond.2 (ih top ok)
    intro z sp bd _
    exact .digit z _ _ cond.1 sp bd
  · rename_i k rest a c w xs ih
    apply extend (ih top ok)
    intro p m h
    obtain ⟨lower,depth,rep⟩ := h
    simp only [List.length_cons] at depth
    refine ⟨p+8,m,?_,by exact ⟨by omega,by change p + 8 + 8 * xs.length = lo + 8 * k; omega,rep.2⟩⟩
    have read := Step.popAx (low := lo) (high := lo + 8 * k) ⟨a,c,p,m⟩ rest (by simp; omega)
    rw [pop_loaded _ w xs rep] at read
    exact read
  · rename_i k rest a c w xs ih
    apply extend (ih top ok)
    intro p m h
    obtain ⟨lower,depth,rep⟩ := h
    simp only [List.length_cons] at depth
    refine ⟨p+8,m,?_,by exact ⟨by omega,by change p + 8 + 8 * xs.length = lo + 8 * k; omega,rep.2⟩⟩
    have read := Step.popCx (low := lo) (high := lo + 8 * k) ⟨a,c,p,m⟩ rest (by simp; omega)
    rw [pop_loaded _ w xs rep] at read
    exact read
  · rename_i cond ih
    apply grow top cond (ih top ok)
    intro z sp bd ax
    rw [← ax]
    exact .push z _ sp bd
  · rename_i ih
    apply extend (ih top ok)
    exact fun p m h => ⟨p,m,.neg _ _,h⟩
  · rename_i ih
    apply extend (ih top ok)
    exact fun p m h => ⟨p,m,.add _ _,h⟩
  · rename_i ih
    apply extend (ih top ok)
    exact fun p m h => ⟨p,m,.sub _ _,h⟩
  · rename_i ih
    apply extend (ih top ok)
    exact fun p m h => ⟨p,m,.mul _ _,h⟩

-- A concrete execution for a scratch region of exactly cap machine words.
-- All reads come from live slots, even with arbitrary initial scratch bytes.
theorem machine (e : Postfix.Expr) (lo cap : Nat) (m : Memory) (a c : Word)
    (top : lo + 8 * cap < 2^64) (space : need e ≤ cap) :
    ∃ n : Memory,
      Runs lo (lo + 8 * cap) (encode e) ⟨a,c,lo + 8 * cap,m⟩
        ⟨finalRax e a c,finalRcx e a c,lo + 8 * cap - 8,n⟩ ∧
      bytes n (lo + 8 * cap - 8) = PostfixLinux.le64 (BitVec.ofInt 64 (Postfix.value e)).toNat ∧
      ∀ addr, addr < lo ∨ lo + 8 * cap ≤ addr → n addr = m addr := by
  have bounded := encode_bounded e [] a c cap (by simpa using space)
  have execution := simulate lo cap _ _ _ top bounded
  obtain ⟨q,n,steps,_,depth,rep⟩ := execution (lo + 8 * cap) m
    ⟨by omega, by simp, by exact True.intro⟩
  change q + 8 * 1 = lo + 8 * cap at depth
  have endPtr : q = lo + 8 * cap - 8 := by omega
  subst q
  exact ⟨n,steps,rep.1,runs_outside steps⟩

-- Connect the terminal block's observation to the bytes actually stored
-- by the final push, including the prefix exposed by a short write.
theorem machine_output (e : Postfix.Expr) (lo cap : Nat) (m : Memory) (a c : Word)
    (top : lo + 8 * cap < 2^64) (space : need e ≤ cap) (h : (Postfix.code e).length ≤ 31)
    (ret : Nat) :
    ∃ n : Memory,
      Runs lo (lo + 8 * cap) (encode e) ⟨a,c,lo + 8 * cap,m⟩
        ⟨finalRax e a c,finalRcx e a c,lo + 8 * cap - 8,n⟩ ∧
      (∀ addr, addr < lo ∨ lo + 8 * cap ≤ addr → n addr = m addr) ∧
      PostfixChecked.run (PostfixChecked.link (encode e)) a c [] ret =
        some ((if ret ≤ 8 then (bytes n (lo + 8 * cap - 8)).take ret else []),
          if ret = 8 then 0 else 1) := by
  obtain ⟨n,steps,stored,frame⟩ := machine e lo cap m a c top space
  refine ⟨n,steps,frame,?_⟩
  rw [stored, PostfixChecked.observed e h]
  rfl

#print axioms machine_output
#print axioms simulate
#print axioms machine
end PostfixRefine
