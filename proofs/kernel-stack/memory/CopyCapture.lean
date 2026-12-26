import CopyExport

/- Closed witness, separate from the wrapper theorem and production checker.
   Compiler 1339664d64dd40893f6596de3a5f2ce5b24d347b
   build case.spx --target wasm --certify --export aff.first
   app.wasm 940 bytes, sha256
   06174db53427b63b1a4cbb836dc03e83dd968df83438dc22b9fae8deec72fce2
   The actual receipt marked the export uncertified because of memory.
-/
namespace FrameMemory.CopyExport
set_option maxRecDepth 16384
set_option maxHeartbeats 6000000

private def capturedText : Raw :=
  ("module aff.core;\n\n@id(\"aff.pair\")\nrecord Pair {\n    @id(\"aff.pair.left\")\n    left: i64,\n}\n\n@id(\"aff.first\")\nfn first(value: i64) -> i64\n{\n    let pair = Pair { left: value };\n    pair.left\n}\n\n@id(\"aff.main\")\nfn main() -> i64\n{\n    0\n}\n").toList.map Char.toNat
private def capturedName : Raw :=
  "spx_scalar_6166662e6669727374".toList.map Char.toNat

def captured : Raw :=
  [0,97,115,109,1,0,0,0,1,31,6,96,2,126,126,1,126,96,1,126,1,126,96,1,
   127,0,96,2,126,127,1,127,96,1,127,1,127,96,0,1,126,2,109,7,3,101,110,118,
   7,115,112,120,95,97,100,100,0,0,3,101,110,118,7,115,112,120,95,115,117,98,0,0,
   3,101,110,118,7,115,112,120,95,109,117,108,0,0,3,101,110,118,7,115,112,120,95,100,
   105,118,0,0,3,101,110,118,7,115,112,120,95,114,101,109,0,0,3,101,110,118,7,115,
   112,120,95,110,101,103,0,1,3,101,110,118,17,115,112,120,95,99,111,110,116,114,97,99,
   116,95,102,97,105,108,0,2,3,5,4,3,4,5,1,5,3,1,0,1,6,18,3,127,
   1,65,128,128,4,11,127,1,65,0,11,127,1,65,0,11,7,33,1,29,115,112,120,95,
   115,99,97,108,97,114,95,54,49,54,54,54,54,50,101,54,54,54,57,55,50,55,51,55,
   52,0,10,10,206,5,4,127,7,1,127,1,127,1,127,1,126,1,126,1,126,1,126,35,
   0,33,2,32,2,65,16,107,34,3,36,0,65,0,33,4,2,64,35,1,65,1,106,36,
   1,35,1,65,128,2,75,32,3,32,2,75,114,4,64,65,1,36,2,65,18,33,4,12,
   1,11,32,0,33,7,32,3,32,7,55,3,0,32,3,32,3,41,0,0,55,0,8,32,
   3,65,8,106,41,3,0,33,8,32,8,33,6,32,6,33,5,32,1,32,5,55,3,0,
   11,35,1,65,1,107,36,1,32,2,36,0,32,4,11,92,6,1,127,1,127,1,127,1,
   126,1,126,1,126,35,0,33,1,32,1,65,0,107,34,2,36,0,65,0,33,3,2,64,
   35,1,65,1,106,36,1,35,1,65,128,2,75,4,64,65,1,36,2,65,18,33,3,12,
   1,11,66,0,33,6,32,6,33,5,32,5,33,4,32,0,32,4,55,3,0,11,35,1,
   65,1,107,36,1,32,1,36,0,32,3,11,244,1,3,1,127,1,127,1,127,35,0,34,
   0,65,8,73,4,64,0,11,32,0,65,8,107,34,1,36,0,32,1,16,8,33,2,32,
   0,36,0,32,2,65,127,70,4,64,0,11,32,2,65,1,70,4,64,66,255,255,255,255,
   255,255,255,255,255,0,66,1,16,0,26,0,11,32,2,65,2,70,4,64,66,128,128,128,
   128,128,128,128,128,128,127,66,1,16,1,26,0,11,32,2,65,3,70,4,64,66,255,255,
   255,255,255,255,255,255,255,0,66,2,16,2,26,0,11,32,2,65,4,70,4,64,66,1,
   66,0,16,3,26,0,11,32,2,65,5,70,4,64,66,128,128,128,128,128,128,128,128,128,
   127,66,127,16,3,26,0,11,32,2,65,6,70,4,64,66,1,66,0,16,4,26,0,11,
   32,2,65,7,70,4,64,66,128,128,128,128,128,128,128,128,128,127,66,127,16,4,26,0,
   11,32,2,65,8,70,4,64,66,128,128,128,128,128,128,128,128,128,127,16,5,26,0,11,
   32,2,69,4,64,5,32,2,16,6,0,11,32,1,41,3,0,11,248,1,2,3,127,1,
   126,35,0,34,1,65,8,73,4,64,0,11,32,1,65,8,107,34,2,36,0,32,0,32,
   2,16,7,33,3,32,1,36,0,32,3,65,127,70,4,64,0,11,32,3,65,1,70,4,
   64,66,255,255,255,255,255,255,255,255,255,0,66,1,16,0,26,0,11,32,3,65,2,70,
   4,64,66,128,128,128,128,128,128,128,128,128,127,66,1,16,1,26,0,11,32,3,65,3,
   70,4,64,66,255,255,255,255,255,255,255,255,255,0,66,2,16,2,26,0,11,32,3,65,
   4,70,4,64,66,1,66,0,16,3,26,0,11,32,3,65,5,70,4,64,66,128,128,128,
   128,128,128,128,128,128,127,66,127,16,3,26,0,11,32,3,65,6,70,4,64,66,1,66,
   0,16,4,26,0,11,32,3,65,7,70,4,64,66,128,128,128,128,128,128,128,128,128,127,
   66,127,16,4,26,0,11,32,3,65,8,70,4,64,66,128,128,128,128,128,128,128,128,128,
   127,16,5,26,0,11,32,3,69,4,64,5,32,3,16,6,0,11,32,2,41,3,0,33,
   4,32,4,11]

theorem checked : check capturedText captured capturedName = true := by decide +kernel

theorem captured_export : Certified capturedText captured capturedName :=
  certifies checked

theorem returns_first (m : Bytes) (x : BitVec 64) :
    ∃ finalMem, run captured m x = some ⟨x,65536,0,0,finalMem⟩ ∧
      Isolated m finalMem :=
  (agrees checked).2.2 m x

-- Change memory minimum, initial stack, exported index, copy destination,
-- direct call, saved-stack restore, status test, and final load offset.
example : check capturedText (captured.set 163 2) capturedName = false := by decide +kernel
example : check capturedText (captured.set 172 3) capturedName = false := by decide +kernel
example : check capturedText (captured.set 218 9) capturedName = false := by decide +kernel
example : check capturedText (captured.set 310 0) capturedName = false := by decide +kernel
example : check capturedText (captured.set 722 8) capturedName = false := by decide +kernel
example : check capturedText (captured.set 726 2) capturedName = false := by decide +kernel
example : check capturedText (captured.set 920 70) capturedName = false := by decide +kernel
example : check capturedText (captured.set 934 8) capturedName = false := by decide +kernel

#print axioms checked
#print axioms captured_export
#print axioms returns_first
end FrameMemory.CopyExport
