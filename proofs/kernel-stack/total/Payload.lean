namespace CoreBytes.StackProof
open Kernel0 KernelStack Bridge

def signatureOf (fd : Fun) : Sig := (fd.params.map tag, some (tag fd.ret))

def calls (P : Prog) := hostSigs ++ P.map signatureOf

theorem resolve {P : Prog} {i fd} (h : P[i]? = some fd) :
    (calls P)[7+i]? = some (fd.params.map tag, some (tag fd.ret)) := by
  have large : hostSigs.length ≤ 7+i := by simp [hostSigs]
  unfold calls
  rw [List.getElem?_append_right large]
  have diff : 7 + i - hostSigs.length = i := by simp [hostSigs]
  simp [diff, h, signatureOf]

private theorem arithmetic (phase P arity slots s) (op : ArithOp) :
    Typed phase (calls P) arity slots [.call (binarySlot op)] (126 :: 126 :: s) (126 :: s) :=
  .invoke (params := [126,126]) (by cases op <;> rfl)

theorem Typed.cons {phase targets a slots op ops s t u} (first : Typed phase targets a slots [op] s t)
    (rest : Typed phase targets a slots ops t u) : Typed phase targets a slots (op :: ops) s u :=
  .join (l := [op]) first rest

-- Each instruction has one rule. The three hypotheses type the scratch locals.
local macro "typed_code" x:ident y:ident z:ident : tactic => `(tactic|
  repeat' first
    | exact .empty
    | refine .cons (.get (by omega) $x) ?_
    | refine .cons (.get (by omega) $y) ?_
    | refine .cons (.get (by omega) $z) ?_
    | refine .cons (.put (by omega) $x) ?_
    | refine .cons (.put (by omega) $y) ?_
    | refine .cons (.put (by omega) $z) ?_
    | refine .cons (.tee (by omega) $x) ?_
    | refine .cons (.num _) ?_
    | refine .cons (.flag false) ?_
    | refine .cons (.code (args := [126, 126]) (t := 126) rfl) ?_
    | refine .cons (.code (args := [126]) (t := 127) rfl) ?_
    | refine .cons (.code (args := [126, 126]) (t := 127) rfl) ?_
    | refine .cons (.code (args := [127, 127]) (t := 127) rfl) ?_
    | refine .cons (.cmp .int .eq (by intro h; cases h)) ?_
    | refine .cons (.cmp .int .ne (by intro h; cases h)) ?_
    | refine .cons (.cmp .int .lt (by intro h; cases h)) ?_
    | refine .cons (.invoke (params := [126, 126]) (t := 126) rfl) ?_
    | refine .cons (.invoke (params := [126]) (t := 126) rfl) ?_
    | refine .cons (.cond ?_ ?_) ?_)

private theorem arithTyped {phase P a slots Γ s} (way : Way) (op : ArithOp)
    (room : ∀ k, way = some k → Scratch slots Γ k) (above : Above a (arithCode way op)) :
    Typed phase (calls P) a slots (arithCode way op) (126 :: 126 :: s) (126 :: s) := by
  cases way with
  | none => exact arithmetic phase P a slots s op
  | some k =>
    have x := (room k rfl k (by omega) (by omega)).1
    have y := (room k rfl (k+1) (by omega) (by omega)).1
    have z := (room k rfl (k+2) (by omega) (by omega)).1
    have low : a < k := by
      simp only [arithCode, binaryCode, List.cons_append, Above] at above
      exact above.2.1
    cases op <;> simp only [arithCode, binaryCode, blockCode, blockCode.divideTest, storeCode,
      signCode, smallCode, nearZeroCode, hostIf, binarySlot, List.cons_append, List.nil_append] <;>
      typed_code x y z

private theorem negTyped {phase P a slots Γ s} (way : Way)
    (room : ∀ k, way = some k → Scratch slots Γ k) (above : Above a (negCode way)) :
    Typed phase (calls P) a slots (negCode way) (126 :: s) (126 :: s) := by
  cases way with
  | none => exact .invoke (params := [126]) (by rfl)
  | some k =>
    have x := (room k rfl k (by omega) (by omega)).1
    have low : a < k := by
      simp only [negCode, negateCode, negateTest, List.cons_append, Above] at above
      exact above.1
    simp only [negCode, negateCode, negateTest, List.cons_append, List.nil_append]
    typed_code x x x

private theorem push {phase a slots Γ i t} (ok : Access phase a slots Γ)
    (hi : a < i) (site : slots[i]? = some (tag t)) : Access phase a slots ((i,t)::Γ) := by
  rintro (_|j) k u h
  · have eq : (i,t) = (k,u) := Option.some.inj h
    cases eq
    exact ⟨by omega, site⟩
  · exact ok j k u h

def Produces (phase : Nat) (P : Prog) (a : Nat) (slots : Bridge.Slots) (Γ : Context)
    (ops : List Op) (result : List Nat) : Prop :=
  Access phase a slots Γ → Above a ops →
    ∀ s, Typed phase (calls P) a slots ops s (result ++ s)

theorem payloadTyped {P slots Γ e t ops} (h : Layout P slots Γ e t ops) (phase a : Nat) :
    Produces phase P a slots Γ ops [tag t] := by
  induction h using Layout.rec
      (motive_2 := fun ctx _ ts code _ => Produces phase P a slots ctx code (ts.map tag).reverse) with
  | num x => exact fun _ _ _ => .num x
  | flag b => exact fun _ _ _ => .flag b
  | read atIndex =>
    intro access _ s
    obtain ⟨ne, site⟩ := access _ _ _ atIndex
    exact .get ne site
  | bin op way room _ _ l r =>
    intro access above s
    simp only [Above.append] at above
    obtain ⟨one, two, code⟩ := above
    exact .join (l access one s) (.join (r access two _) (arithTyped way op room code))
  | cmp op valid _ _ l r =>
    intro access above s
    simp only [Above.append] at above
    exact .join (l access above.1 s)
      (.join (r access above.2.1 _) (.cmp _ op valid))
  | neg way room _ ih =>
    intro access above s
    exact .join (ih access (Above.append.mp above).1 s)
      (negTyped way room (Above.append.mp above).2)
  | flip _ ih =>
    intro access above s
    exact .join (ih access (Above.append.mp above).1 s) .flip
  | conj _ _ l r =>
    intro access above s
    simp only [Above.append, Above] at above
    exact .join (l access above.1 s) (.cond (r access above.2.1 []) (.flag false))
  | disj _ _ l r =>
    intro access above s
    simp only [Above.append, Above] at above
    exact .join (l access above.1 s) (.cond (.flag true) (r access above.2.2.1 []))
  | cond _ _ _ test l r =>
    intro access above s
    simp only [Above.append, Above] at above
    exact .join (test access above.1 s)
      (.cond (l access above.2.1 []) (r access above.2.2.1 []))
  | bind i site _ _ _ first body =>
    intro access above s
    simp only [Above.append, Above] at above
    exact .join (first access above.1 s) (.join (l := [.setLocal i])
      (.put above.2.1 site) (body (push access above.2.1 site) above.2.2 s))
  | call found _ args =>
    intro access above s
    exact .join (args access (Above.append.mp above).1 s) (.invoke (resolve found))
  | nil => exact fun _ _ _ => .empty
  | cons _ _ item items =>
    intro access above s
    obtain ⟨one, two⟩ := Above.append.mp above
    simpa [List.append_assoc] using
      Typed.join (item access one s) (items access two _)

theorem demandsTyped {P slots Γ phase qs ops} (h : Demands P slots Γ phase qs ops) (a : Nat) :
    Produces phase P a slots Γ ops [] := by
  induction h with
  | nil => exact fun _ _ _ => .empty
  | cons x _ ih =>
    intro access above s
    simp only [Above.append] at above
    exact .join (payloadTyped x phase a access above.1 s)
      (.join (.cons .flip .refuse) (ih access above.2.2 s))

end CoreBytes.StackProof
