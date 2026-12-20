/- Exact-block semantics for the depth record's reachable push path.
   Stack slots, the context and the arena are distinct live regions. All
   record addresses below are offsets from a nonnull arena base. Assume
   ABI register preservation, 80 bytes of push stack plus libc stack, and
   the ordinary strcmp, memcpy and bzero contracts at the imported stubs. -/
namespace LinkedTransfer.Arena

def pushBody : List Nat :=
  [ -- Save context, validate pointers, enter the frame, call strcmp.
   0xaa0003e8,0xf9400020,0xb40002e0,0xa9bb67fa,0xa9015ff8,0xa90257f6,
   0xa9034ff4,0xa9047bfd,0x910103fd,0xf9400434,0xb4000134,0xaa0103f5,
   0xaa0803f7,0xaa0203f6,0x90000013,0x913cfe73,0xaa1303e1,0x940000dc,
   -- Branch on equality. Both paths share the restore block at 0x50.
   0x34000100,0x52800000,0xa9447bfd,0xa9434ff4,0xa94257f6,0xa9415ff8,
   0xa8c567fa,0xd65f03c0,
   -- Nonempty domain, nonzero code, class and retryability checks.
   0x39400288,0x34ffff08,0xb94012a9,0x34fffec9,0xaa1503e8,0xb94016a9,
   0x51001929,0x3100153f,0x54fffe23,0xb9401908,0x7100091f,0x54fffdc8,
   -- First bounded scan, validator call, capacity and array checks.
   0xd2800001,0x38616a88,0x340000c8,0x52800000,0x91000421,0xf104003f,
   0x54ffff61,0x17ffffe7,0xb4fffca1,0xaa1403e0,0x94000025,0x34fffc60,
   0x294426e8,0x6b08013f,0x54fffbe2,0xf9400eeb,0xb4fffbab,
   -- Second bounded scan and addressing of the next slot.
   0xaa1503e8,0xd280000a,0x386a6a8c,0x340000cc,0x52800000,0x9100054a,
   0xf104015f,0x54ffff61,0x17ffffd5,0xb4fffa6a,0x11000538,0x5280a90c,
   0x9bac2d39,0x91110335,0x91000542,0xaa1503e0,0xaa0803fa,0xaa1403e1,
   -- Domain copy, record copy, pointer overrides, detail reset and commit.
   0x9400009b,0xad400341,0xad000321,0xa9005733,0x91008320,0x52808401,
   0x9400008c,0x3915033f,0xb90026f8,0x52800020,0xb90002d8,0x17ffffc0]

def asciiBody : List (Nat × Nat) :=
  [(0,0xb40009e1),(4,0xd2800009),(8,0x14000004),
   (12,0x91000529),(16,0xeb01013f),(20,0x54000942),
   (24,0x8b09000b),(28,0x39c00168),(32,0x36ffff68),
   (0x13c,0x52800028),(0x140,0xaa0803e0),(0x144,0xd65f03c0)]

-- Link the target of each BL and the schema page to the depth stub.
def boundImage : Prop :=
  code = pushBody ∧ asciiCode = asciiBody ∧
  (pushAddress + 0x38) / 4096 * 4096 = Limit.page ∧
  pushAddress + 0x44 + 4*0xdc = strcmpStub ∧
  pushAddress + 0xc0 + 4*0x25 = validator ∧
  pushAddress + 0x124 + 4*0x9b = memcpyStub ∧
  pushAddress + 0x13c + 4*0x8c = bzeroStub

instance : Decidable boundImage := by unfold boundImage; infer_instance

set_option maxRecDepth 4096 in
theorem linked : boundImage := by unfold boundImage Limit.page helperAddress; decide

-- CBZ on the byte precedes the increment and the 256-byte bound.
def scan : List Nat → Nat → Option Nat
  | [], _ => none
  | b::bs, i => if b = 0 then some i else
      if i + 1 = 256 then none else scan bs (i+1)

-- LDRSB followed by TBZ bit 31. Refuse non-ASCII, whose blocks are absent.
def ascii : List Nat → Nat → Bool
  | _, 0 => true
  | [], _+1 => false
  | b::bs, i+1 => b < 128 && ascii bs i

structure Published where
  slot : Nat
  schemaAddress : Nat
  domainAddress : Nat
  domainBytes : List Nat
  detail : Nat
  clearedStart : Nat
  clearedSize : Nat
  clearedFlag : Nat
  count : Nat
  returned : Nat
  tokenSlot : Nat
  deriving DecidableEq

def expectedSchema : List Nat :=
  [115,101,109,97,112,114,97,120,46,115,116,97,116,117,115,46,118,49,0]

def expectedDomain : List Nat :=
  [115,101,109,97,112,114,97,120,46,114,117,110,116,105,109,101,46,118,49,0]

-- Failure here means no publication. The single-slot proof only uses
-- count 0 or 1. The input record is the one built by Limit.execute.
def push (capacity count : Nat) (nonnull : Bool) : Option Published := do
  guard boundImage
  guard (schema = expectedSchema)
  let codeField := payload % 2^32
  let classField := payload / 2^32 % 2^32
  let retry := payload / 2^64 % 2^32
  guard (codeField ≠ 0)
  -- SUB W9, #6 followed by CMN W9, #5 requires unsigned carry.
  guard ((classField + 2^32 - 6) % 2^32 + 5 ≥ 2^32)
  guard (retry ≤ 2)
  let len ← scan domain 0
  guard (len ≠ 0 ∧ ascii domain len = true)
  guard (count < capacity ∧ nonnull = true)
  let len2 ← scan domain 0
  guard (len2 ≠ 0)
  let w24 := (count+1) % 2^32
  let x25 := count * 0x548
  let x21 := x25 + 0x440
  let copied := domain.take (len2+1)
  return ⟨x25, Limit.page+0xf3f, x21, copied, payload,
          x25 + 0x20, 0x420, x25 + 0x540, w24, 1, w24⟩

def token : Nat := ((push 1 0 true).map Published.tokenSlot).getD 0

set_option maxRecDepth 4096 in
theorem committed : push 1 0 true = some
    ⟨0, Limit.page+0xf3f, 0x440, expectedDomain, 1+5*2^32+2^64,
      0x20, 0x420, 0x540, 1, 1, 1⟩ := by decide +kernel

theorem token_eq : token = 1 := by unfold token; rw [committed]; rfl

set_option maxRecDepth 4096 in
theorem full : push 1 1 true = none ∧ push 1 0 false = none := by decide +kernel

#print axioms linked
#print axioms committed
#print axioms token_eq
#print axioms full
end LinkedTransfer.Arena
