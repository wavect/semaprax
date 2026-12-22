/- Specialized block semantics after the linked BL. The caller's stack
slots and saved registers are isolated from helper writes apart from the
output, depth and arena. Imported functions obey their ordinary ABI. -/
namespace LinkedExit
open LinkedEntry LinkedTransfer

def expected : List (Nat × Nat) :=
  [(0x78,0x35000220), (0x7c,0xf9403fe8), (0x80,0xb4000868), (0xbc,0xb94073e8),
   (0xc0,0x34001008), (0xc4,0xb94047e8), (0xc8,0x6b08001f), (0xcc,0x540003c8),
   (0xd0,0xf9401fe8), (0xd4,0xb4000388), (0xd8,0x51000409), (0xdc,0x5280a90a),
   (0xe0,0x9baa2134), (0xe4,0x39550288), (0xe8,0xb9401689), (0xec,0x7100093f),
   (0xf0,0x540005e0), (0xf4,0x7100053f), (0xf8,0x54000761), (0x160,0xf85d83a8),
   (0x164,0x90000029), (0x168,0xf9400529), (0x16c,0xf9400129), (0x170,0xeb08013f),
   (0x174,0x54000a81), (0x178,0x912743ff), (0x17c,0xa9427bfd), (0x180,0xa9414ff4),
   (0x184,0xa8c357f6), (0x188,0xd65f03c0), (0x18c,0xb94073e8), (0x190,0x34000988),
   (0x194,0xf90003ff), (0x198,0x90000000), (0x19c,0x913a4000), (0x1a0,0x940001fb),
   (0x1a4,0x52800000), (0x1a8,0x17ffffee), (0x1e4,0xf9400693), (0x1e8,0x90000001),
   (0x1ec,0x913bcc21), (0x1f0,0xaa1303e0), (0x1f4,0x940001ec), (0x1f8,0xb9401295),
   (0x1fc,0x90000028), (0x200,0xf9400908), (0x204,0x340001e0), (0x240,0xf9400114),
   (0x244,0x710006bf), (0x248,0x540000c1), (0x24c,0x52802008), (0x250,0xf90003e8),
   (0x254,0xb0000001), (0x258,0x9104e421), (0x25c,0x14000015), (0x2b0,0xaa1403e0),
   (0x2b4,0x940001ad), (0x2b8,0x52800920), (0x2bc,0x17ffffa9), (0x2c4,0x940001a0)]

def page := ((address+0x198)/4096)*4096

-- Position in the checked offset/word list, not an instruction address.
def bits (i shift width : Nat) := (words.getD i (0,0)).2 / 2^shift % 2^width
def restoredBytes := bits 25 10 12 + 8 * bits 28 15 7
def okCode := bits 36 5 16
def limitCode := bits 57 5 16
def printedDepth := bits 50 5 16

theorem decoded : restoredBytes = 2560 ∧ okCode = 0 ∧ limitCode = 73 ∧ printedDepth = 256 := by
  decide

def bound : Prop :=
  words = expected ∧
  printfStub = address + 0x1a0 + 4*0x1fb ∧
  fprintfStub = address + 0x2b4 + 4*0x1ad ∧
  strcmpStub = address + 0x1f4 + 4*0x1ec ∧ strcmpStub = Arena.strcmpStub ∧
  failStub = address + 0x2c4 + 4*0x1a0 ∧
  guardSlot = page + 0x4008 ∧ guardSlot = LinkedEntry.guardSlot ∧
  stderrSlot = page + 0x4010 ∧
  (address+0x164)/4096 = (address+0x254)/4096 ∧
  domainBytes = Arena.expectedDomain ∧
  outBytes = [37,108,108,100,10,0] ∧
  errorBytes = [83,69,77,65,80,82,65,88,32,114,117,110,116,105,109,101,
                32,102,97,105,108,117,114,101,58,32,99,97,108,108,32,100,
                101,112,116,104,32,101,120,99,101,101,100,101,100,32,40,37,
                117,32,102,114,97,109,101,115,41,10,32,32,104,101,108,112,
                58,32,97,32,100,105,114,101,99,116,32,115,101,108,102,32,
                99,97,108,108,32,105,110,32,116,97,105,108,32,112,111,115,
                105,116,105,111,110,32,104,97,115,32,110,111,32,102,114,97,
                109,101,32,108,105,109,105,116,32,105,110,32,97,32,115,99,
                97,108,97,114,32,102,117,110,99,116,105,111,110,32,119,105,
                116,104,111,117,116,32,101,102,102,101,99,116,115,32,111,114,
                32,96,101,110,115,117,114,101,115,96,59,32,111,116,104,101,
                114,119,105,115,101,32,117,115,101,32,97,32,96,119,104,105,
                108,101,96,32,108,111,111,112,10,0]
instance : Decidable bound := by unfold bound; infer_instance

set_option maxRecDepth 4096 in
theorem linked : bound := by unfold bound; decide

structure Result where
  pc : Nat
  sp : Nat
  status : Nat
  stdout : String
  stderr : String

def depthMessage : String := "SEMAPRAX runtime failure: call depth exceeded (256 frames)\n  help: a direct self call in tail position has no frame limit in a scalar function without effects or `ensures`; otherwise use a `while` loop\n"

/-- Offsets 0xbc–0xf8, 0x1e4–0x204 and 0x240–0x25c. Select token-1
at the native stride, inspect the class, compare the copied NUL-terminated
domain with strcmp, then check the code before choosing the depth format. -/
def depthPath (status : Nat) (r : Arena.Published) : Bool :=
  let slot := (status - 1) * 0x548
  let cls := r.detail / 2^32 % 2^32
  let codeField := r.detail % 2^32
  status ≤ r.count && slot == r.slot && cls != 2 && cls != 1 &&
    r.domainAddress == slot + 0x440 && r.domainBytes == domainBytes && codeField == 1

/-- At offset 0x160 the saved canary must match before the two stack
adjustments and reload of the caller LR. A mismatch goes to the checked
failure stub at 0x2c4 with no normal return. -/
def restore (s f : MachineFrame.State) (status : Nat) (out err : String) : Option Result :=
  if s.currentCanary = (initial s).callerGuard then
    some ⟨(initial s).callerLR, f.sp + restoredBytes, status, out, err⟩
  else none

/-- The modeled I/O observations assume successful printf and fprintf.
A nonzero token never reads the helper output slot. Only the two reached
cases have semantics here. All other continuations refuse. -/
def run (s f : MachineFrame.State) (record : Option Arena.Published) : Option Result := do
  guard bound
  guard (s.pc = address ∧ f.pc = address + 0x78 ∧ f.depth ≠ 0)
  if f.x0 = 0 then
    guard (f.output = some 0)
    -- Offset 0x18c passes the zero variadic argument to "%lld\n".
    restore s f okCode "0\n" ""
  else
    let r ← record
    guard ((initial s).arena ≠ 0)
    guard (depthPath f.x0 r)
    -- MOV W8,#256 feeds the variadic stack slot and W0 becomes 73.
    guard (printedDepth = 256)
    restore s f limitCode "" depthMessage

theorem guard_failure (s f : MachineFrame.State) (status : Nat) (out err : String)
    (unstable : s.currentCanary ≠ s.canary) :
    restore s f status out err = none := by
  simp [restore, initial, unstable]

theorem success (s f : MachineFrame.State) (pc : s.pc = address)
    (space : 2560 ≤ s.sp) (_top : s.sp < 2^64) (_align : s.sp % 16 = 0)
    (stable : s.currentCanary = s.canary) (resume : f.pc = address + 120)
    (stack : f.sp = s.sp - 2560) (depth : f.depth = 1) (status : f.x0 = 0)
    (out : f.output = some 0) : run s f none = some ⟨s.x30, s.sp, 0, "0\n", ""⟩ := by
  have recovered : f.sp + restoredBytes = s.sp := by rw [decoded.1]; omega
  have ok : s.currentCanary = (initial s).callerGuard := stable
  have lr : (initial s).callerLR = s.x30 := rfl
  simp [run, linked, pc, resume, depth, status, out, guard, restore, ok, lr, recovered, decoded.2.1]

theorem failure (s f : MachineFrame.State) (pc : s.pc = address)
    (space : 2560 ≤ s.sp) (top : s.sp < 2^64) (align : s.sp % 16 = 0)
    (stable : s.currentCanary = s.canary) (resume : f.pc = address + 120)
    (stack : f.sp = s.sp - 2560) (depth : f.depth = 1)
    (r : Arena.Published) (pub : publish s = some r)
    (status : f.x0 = r.tokenSlot) : run s f (some r) = some ⟨s.x30, s.sp, 73, "", depthMessage⟩ := by
  obtain ⟨cap, count, live⟩ := arena_ready s pc space top align
  have ready : publish s = Arena.push 1 0 true := by simp [publish, cap, count, live]
  have selected : r.tokenSlot = 1 ∧ depthPath 1 r = true := by
    have eq := Option.some.inj (pub.symm.trans (ready.trans Arena.committed))
    rw [eq]
    decide
  have token := status.trans selected.1
  have recovered : f.sp + restoredBytes = s.sp := by rw [decoded.1]; omega
  have ok : s.currentCanary = (initial s).callerGuard := stable
  have lr : (initial s).callerLR = s.x30 := rfl
  simp [run, linked, pc, resume, depth, token, guard, live, selected.2, restore, ok, lr,
        recovered, decoded.2.2.1, decoded.2.2.2]

#print axioms decoded
#print axioms linked
#print axioms success
#print axioms failure
#print axioms guard_failure
end LinkedExit
