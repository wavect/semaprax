-- Copyright 2026 Anthropic PBC
-- SPDX-License-Identifier: Apache-2.0
-- The address-space lemmas follow the pinned X86Demo instruction proofs.
import HelperBranch

namespace X86.User.WpEnv
open X86 X86.User X86.User.Linux X86.Insn

-- The helpers use DS-relative [rcx] or [rdx], not the SS stack rule.
theorem Runs.dataSlot {s : WpEnv} {r : Regs} {x : InstrState} {la : U64} {kind bytes Q}
    (o : Ordinary s.config r) (plain : Plain x.saved.user)
    (restarts : s.Restarts x) (held : PointsTo s.space s.footprint x.mem kind la.toNat bytes)
    (size : bytes.length = 8) (aligned : la.toNat % 8 = 0) (low : la.toNat < 2 ^ 47)
    (k : ∀ loc, loc = s.space.loc kind la.toNat bytes.length → loc.length = 8 →
      (∀ cpu, Physical.tears cpu .ordinary (loc.headD 0) loc.length = .ret false) → Q loc r x) :
    s.Runs (Sem.locate .ds la 8 kind) r x Q := by
  have span : Span la 8 := ⟨by omega, by omega⟩
  have ⟨a, (found : s.space.lookup kind la.toNat = some a), _⟩ := held.at (k := 0) (by omega)
  refine .bind (.done (o.linearAligned (.flat rfl span) span) ?_)
  refine .bind (.done (o.programAccess _) ?_)
  rw [Physical.locate, show min 8 (pageBytes - la.toNat % pageBytes) = 8 by unfold pageBytes; omega,
    if_pos (by rfl), Physical.locateLines, if_pos (leb_iff.2 (by unfold lineBytes; omega))]
  obtain ⟨m, mapped, rfl⟩ := Option.map_eq_some_iff.1 found
  refine .lift (.bind (.translate plain low found restarts (k _ ?_ rfl fun cpu => ?_)))
  · have next j (within : j < 8) : s.space.lookup kind (la.toNat + j) =
        some (m.frame * pageBytes + la.toNat % pageBytes + j) := by
      have page : (la.toNat + j) / pageBytes = la.toNat / pageBytes := by unfold pageBytes; omega
      rw [AddressSpace.lookup, page, mapped, Option.map_some]
      exact congrArg some (by unfold pageBytes PAddr; omega)
    simp [size, AddressSpace.loc, List.range'_succ, Nat.add_assoc, next, found]
  · have whole : Physical.within 8 (m.frame * pageBytes + la.toNat % pageBytes) 8 = true :=
      leb_iff.2 (by unfold pageBytes; omega)
    simp [Physical.tears, Physical.tearing, List.range'_succ, whole]
    rfl

theorem Runs.storeData {s : WpEnv} {r : Regs} {x : InstrState} {p v : U64} {old Q}
    (plain : Plain x.saved.user) (restarts : s.Restarts x)
    (aligned : p.toNat % 8 = 0) (low : p.toNat < 2 ^ 47)
    (o : Ordinary s.config r)
    (held : PointsTo s.space s.footprint x.mem .write p.toNat old) (size : old.length = 8)
    (k : Q () r { x with mem := s.space.store x.mem p.toNat v.toBytes }) :
    s.Runs (Sem.locate .ds p 8 .write) r x fun loc r y => s.Runs (Sem.store loc v) r y Q := by
  refine .dataSlot o plain restarts held size aligned low fun loc here eight whole => ?_
  refine .bind (.done rfl (.lift ?_))
  have zip : loc.place v = loc.zip v.toBytes := by
    apply List.ext_getElem <;> simp [Loc.place, Bits.toBytes, eight]
  have places : (loc.place v).loc = _ := (loc.place_loc v).trans here
  rw [AddressSpace.store, length_toBytes, ← size, ← here, ← zip] at k
  rw [Physical.store, Physical.split, whole]
  exact ⟨(places ▸ permits_loc :), (places ▸ held.writes :), k⟩
end X86.User.WpEnv

namespace HelperMemory
open X86 X86.User X86.User.Linux WpEnv X86.Insn

def store (base src : Gpr) : Instr :=
  .move (.mov .b64 (.mem (Address.inReg .ds base .b64) (.reg (.low src))))

-- The decoder obligations bind each register choice to the release bytes.
theorem add_bytes : encodePortably (Encode.baseline .long64 []) (store .rcx .rsi) =
    some [72,137,49] := by kernel_rfl

theorem mul_bytes : encodePortably (Encode.baseline .long64 []) (store .rdx .rax) =
    some [72,137,2] := by kernel_rfl

theorem neg_bytes : encodePortably (Encode.baseline .long64 []) (store .rdx .rsi) =
    some [72,137,50] := by kernel_rfl

-- Memory is concrete upstream byte-addressed machine memory, with a writable,
-- aligned and low-canonical eight-byte slot. No capability follows from this.
theorem store_computes {s : WpEnv} {a : IntRegs} {x : InstrState} {base src : Gpr}
    {p : U64} {old : List Byte}
    (plain : Plain x.saved.user) (restarts : s.Restarts x)
    (address : a.gpr.get base = p) (aligned : p.toNat % 8 = 0) (low : p.toNat < 2 ^ 47)
    (held : PointsTo s.space s.footprint x.mem .write p.toNat old) (size : old.length = 8) :
    s.Computes (store base src) a x fun b m =>
      b = a ∧ m = s.space.store x.mem p.toNat (a.gpr.get src).toBytes := by
  rintro r o rfl
  refine .bind (.done rfl ?_)
  refine .bind (.done rfl ?_)
  simp only [TwoOperands.left, RegMem.write, writeMem, locateMem, effectiveAddress, Address.inReg, AddrOrigin.value]
  refine .bind (.bind (.done rfl ?_))
  simp only [Option.map, Option.getD, BitVec.add_zero, Bits.zext, Address.width, Size16Up.bits, BitVec.setWidth_eq]
  change r.gpr.get base = p at address
  rw [address]
  exact .storeData plain restarts aligned low o held size ⟨rfl, _, rfl, ⟨rfl, rfl⟩⟩

-- An independently held region, such as the caller's saved stack, remains
-- byte-for-byte unchanged when the mapped output slot is disjoint. The model's
-- Apart assumption rules out aliasing of disjoint virtual addresses.
theorem preserve_region {space : AddressSpace} {f : Footprint} {m : Contents}
    {kind : AccessKind} {start dest : Nat} {saved : List Byte} (v : U64)
    (held : PointsTo space f m kind start saved) (apart : space.Apart)
    (outside : start + saved.length ≤ dest ∨ dest + 8 ≤ start) :
    PointsTo space f (space.store m dest v.toBytes) kind start saved := by
  apply held.store_outside apart
  simpa [length_toBytes] using outside

#print axioms preserve_region

#print axioms add_bytes
#print axioms mul_bytes
#print axioms neg_bytes
#print axioms store_computes
end HelperMemory
