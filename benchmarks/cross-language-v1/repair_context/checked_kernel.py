"""Kernel-check exact checked-write ELF images and their bounded stacks."""

import hashlib
from pathlib import Path

from x86_kernel import check_axioms, expression, literal, require, run_lean


def source_for_case(index, source, image):
    tree, number = expression(source)
    output = (number % (1 << 64)).to_bytes(8, "little")
    return f"""def expression{index} : Postfix.Expr := {tree}
theorem image{index} : {literal(image)} = PostfixChecked.link (PostfixX86.encode expression{index}) := by rfl
theorem capacity{index} : PostfixStack.need expression{index} ≤ 8 := by decide
theorem bounded{index} (a c : PostfixX86.Word) :
  PostfixStack.execBounded 8 (PostfixX86.encode expression{index}) ⟨a,c,[]⟩ = some
    ⟨PostfixX86.finalRax expression{index} a c, PostfixX86.finalRcx expression{index} a c,
      [BitVec.ofInt 64 (Postfix.value expression{index})]⟩ := by
  apply PostfixStack.encode_bounded
  simpa using capacity{index}
theorem execution{index} (a c : PostfixX86.Word) (tail : List PostfixX86.Word) :
  PostfixChecked.run {literal(image)} a c tail 8 = some ({literal(output)}, 0) := by
  rw [image{index}]
  exact PostfixChecked.compiled expression{index} (by decide) a c tail
theorem result{index} (a c : PostfixX86.Word) (tail : List PostfixX86.Word) (ret : Nat) :
  (PostfixChecked.run {literal(image)} a c tail ret).bind PostfixLinux.receive =
    if ret = 8 then some (Postfix.value expression{index}) else none := by
  rw [image{index}]
  exact PostfixChecked.exact_result expression{index} (by decide) a c tail ret
theorem failure{index} (a c : PostfixX86.Word) (tail : List PostfixX86.Word) (ret : Nat) (h : ret ≠ 8) :
  PostfixChecked.run {literal(image)} a c tail ret =
    some (PostfixChecked.delivered (BitVec.ofInt 64 (Postfix.value expression{index})) ret, 1) := by
  rw [image{index}, PostfixChecked.observed expression{index} (by decide)]
  simp [h]
theorem frame{index} (lo : Nat) (m : PostfixMemory.Memory) (a c : PostfixX86.Word)
    (top : lo + 8 * 8 < 2^64) (ret : Nat) :
    ∃ n : PostfixMemory.Memory,
      PostfixRefine.Runs lo (lo + 8 * 8) (PostfixX86.encode expression{index}) ⟨a,c,lo + 8 * 8,m⟩
        ⟨PostfixX86.finalRax expression{index} a c,PostfixX86.finalRcx expression{index} a c,lo + 8 * 8 - 8,n⟩ ∧
      (∀ addr, addr < lo ∨ lo + 8 * 8 ≤ addr → n addr = m addr) ∧
      PostfixChecked.run {literal(image)} a c [] ret =
        some ((if ret ≤ 8 then (PostfixMemory.bytes n (lo + 8 * 8 - 8)).take ret else []),
          if ret = 8 then 0 else 1) := by
  rw [image{index}]
  exact PostfixRefine.machine_output expression{index} lo 8 m a c top capacity{index} (by decide) ret
#print axioms frame{index}
#print axioms image{index}
#print axioms capacity{index}
#print axioms bounded{index}
#print axioms execution{index}
#print axioms result{index}
#print axioms failure{index}
"""


def negative_cases(cases):
    comparison = setne = reorder = None
    for source, image in cases:
        pos = image.rfind(b"\x48\x83\xf8\x08")
        if pos >= 0:
            comparison = (source, image, pos + 3)
        pos = image.rfind(b"\x40\x0f\x95\xc7")
        if pos >= 0:
            setne = (source, image, pos + 2)
        pos = image.find(b"\x59\x58", 120)
        if pos >= 0:
            reorder = (source, image, pos)
    require(
        all(x is not None for x in (comparison, setne, reorder)),
        "missing checked negative fixtures",
    )
    return [comparison, setne, reorder]


def verify(lean: Path, root: Path, cases: list[tuple[bytes, bytes]]) -> dict:
    require(lean.is_absolute() and lean.is_file() and root.is_dir(), "invalid paths")
    require(len(cases) == 9, "expected nine cases")
    for module in ("Model", "X86", "Linux", "Stack", "Memory", "Refine", "Checked", "Simulation"):
        require((root / f"{module}.olean").is_file(), f"missing compiled {module}")
    code = (
        "import Simulation\nset_option maxRecDepth 2048\n"
        "set_option maxHeartbeats 1500000\n"
        + "\n".join(source_for_case(i, s, image) for i, (s, image) in enumerate(cases))
    )
    (root / "CheckedCases.lean").write_text(code)
    result = run_lean(lean, root, "CheckedCases.lean")
    require(
        result.returncode == 0,
        f"checked case compilation failed: {(result.stdout + result.stderr).decode(errors='replace')[-2500:]}",
    )
    check_axioms(
        result.stdout,
        [
            f"{kind}{i}"
            for i in range(9)
            for kind in ("image", "capacity", "bounded", "execution", "result", "failure", "frame")
        ],
    )
    for i, (source, image, offset) in enumerate(negative_cases(cases)):
        altered = bytearray(image)
        if i == 2:
            altered[offset], altered[offset + 1] = altered[offset + 1], altered[offset]
        else:
            altered[offset] ^= 1
        tree, _ = expression(source)
        name = f"CheckedNegative{i}.lean"
        (root / name).write_text(
            f"import Checked\nset_option maxRecDepth 2048\nset_option maxHeartbeats 1500000\ndef e : Postfix.Expr := {tree}\nexample : {literal(bytes(altered))} = PostfixChecked.link (PostfixX86.encode e) := by rfl\n"
        )
        result = run_lean(lean, root, name)
        message = (result.stdout + result.stderr).decode(errors="replace")
        require(
            result.returncode != 0
            and "error:" in message
            and ("rfl" in message or "reflexivity" in message),
            "negative proof did not fail at reflexivity",
        )
    tree, _ = expression(cases[0][0])
    (root / "CheckedDepth.lean").write_text(
        f"import Stack\ndef e : Postfix.Expr := {tree}\nexample : PostfixStack.need e ≤ 0 := by decide\n"
    )
    depth = run_lean(lean, root, "CheckedDepth.lean")
    message = (depth.stdout + depth.stderr).decode(errors="replace")
    require(
        depth.returncode != 0 and "error:" in message and "decide" in message,
        "depth negative did not fail",
    )
    return {
        "schema": "semaprax.postfix-checked-kernel.v1",
        "cases": 9,
        "negative_probes": 4,
        "lean_sha256": hashlib.sha256(code.encode()).hexdigest(),
    }
