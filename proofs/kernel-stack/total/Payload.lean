namespace CoreBytes.StackProof
open Kernel0 KernelStack Bridge

def signatureOf (fd : FunDef) : Sig := (fd.params.map tag, some (tag fd.ret))

def calls (P : Program) := hostSigs ++ P.map signatureOf

theorem resolve {P : Program} {i fd} (h : P[i]? = some fd) :
    (calls P)[7+i]? = some (fd.params.map tag, some (tag fd.ret)) := by
  have large : hostSigs.length ≤ 7+i := by simp [hostSigs]
  unfold calls
  rw [List.getElem?_append_right large]
  have diff : 7 + i - hostSigs.length = i := by simp [hostSigs]
  simp [diff, h, signatureOf]

private theorem arithmetic (P arity slots s) (op : ArithOp) :
    Typed (calls P) arity slots [.call (binarySlot op)] (126 :: 126 :: s) (126 :: s) :=
  .invoke (params := [126,126]) (by cases op <;> rfl)

private theorem push {a slots Γ i t} (ok : Access a slots Γ)
    (hi : a < i) (site : slots[i]? = some (tag t)) : Access a slots ((i,t)::Γ) := by
  rintro (_|j) k u h
  · have eq : (i,t) = (k,u) := Option.some.inj h
    cases eq
    exact ⟨by omega, site⟩
  · exact ok j k u h

def Produces (P : Program) (a : Nat) (slots : Bridge.Slots) (Γ : Context)
    (ops : List Op) (result : List Nat) : Prop :=
  Access a slots Γ → Above a ops →
    ∀ s, Typed (calls P) a slots ops s (result ++ s)

theorem payloadTyped {P slots Γ e t ops} (h : Layout P slots Γ e t ops) (a : Nat) :
    Produces P a slots Γ ops [tag t] := by
  induction h using Layout.rec
      (motive_2 := fun ctx _ ts code _ => Produces P a slots ctx code (ts.map tag).reverse) with
  | num x => exact fun _ _ _ => .num x
  | flag b => exact fun _ _ _ => .flag b
  | read atIndex =>
    intro access _ s
    obtain ⟨ne, site⟩ := access _ _ _ atIndex
    exact .get ne site
  | bin op _ _ l r =>
    intro access above s
    simp only [Above.append] at above
    obtain ⟨one, two, _⟩ := above
    exact .join (l access one s) (.join (r access two _) (arithmetic P a slots s op))
  | cmp op valid _ _ l r =>
    intro access above s
    simp only [Above.append] at above
    exact .join (l access above.1 s)
      (.join (r access above.2.1 _) (.cmp _ op valid))
  | neg _ ih =>
    intro access above s
    exact .join (ih access (Above.append.mp above).1 s)
      (.invoke (params := [126]) (by rfl))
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

end CoreBytes.StackProof
