"""Bind actual emitted images to the Lean x86 and Linux models."""

import hashlib
import os
from pathlib import Path
import re
import subprocess

from common import CheckedFailure
from postfix_oracle import Refusal, evaluate
from x86_image import SUFFIX

REPO = Path(__file__).resolve().parents[3]
ALLOWED_AXIOMS = {"propext", "Quot.sound"}


def require(condition, detail):
    if not condition:
        raise CheckedFailure("x86_kernel", detail)


def expression(source):
    try:
        rows = evaluate(source)
    except Refusal as error:
        raise CheckedFailure("x86_kernel", "invalid source") from error
    stack = []
    for row in rows:
        token = row["token"]
        if token.isdigit():
            stack.append(f"(Postfix.Expr.digit ⟨{token}, by decide⟩)")
        elif token == "~":
            stack.append(f"(Postfix.Expr.neg {stack.pop()})")
        else:
            right, left = stack.pop(), stack.pop()
            constructor = {"+": "add", "-": "sub", "*": "mul"}[token]
            stack.append(f"(Postfix.Expr.{constructor} {left} {right})")
    require(len(stack) == 1, "invalid expression stack")
    return stack[0], rows[-1]["value"]


def literal(data):
    require(isinstance(data, bytes) and len(data) <= 4096, "invalid image")
    return "[" + ", ".join(str(byte) for byte in data) + "]"


def source_for_case(index, source, image):
    tree, number = expression(source)
    output = (number % (1 << 64)).to_bytes(8, "little")
    return f"""def expression{index} : Postfix.Expr := {tree}
theorem image{index} : {literal(image)} = PostfixLinux.link (PostfixX86.encode expression{index}) := by rfl
theorem execution{index} (a c : PostfixX86.Word) (tail : List PostfixX86.Word) :
  PostfixLinux.run {literal(image)} a c tail = some ({literal(output)}, 0) := by
  rw [image{index}]
  have h := PostfixLinux.compiled expression{index} (by decide) a c tail
  exact h
#print axioms image{index}
#print axioms execution{index}
"""


def run_lean(lean, root, filename, output=None):
    env = {k: os.environ[k] for k in ("PATH", "TMPDIR", "LANG", "LC_ALL") if k in os.environ}
    env["LEAN_PATH"] = "."
    args = [str(lean), "-j1"]
    if output:
        args += ["-o", output]
    try:
        return subprocess.run(
            args + [filename],
            cwd=root,
            env=env,
            stdin=subprocess.DEVNULL,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            timeout=180,
        )
    except (OSError, subprocess.TimeoutExpired) as error:
        raise CheckedFailure("x86_kernel", "Lean invocation failed") from error


def check_axioms(stdout, expected):
    text = stdout.decode("utf-8", "strict")
    require("sorryAx" not in text, "proof depends on sorryAx")
    found = re.findall(
        r"(?:'([^']+)' does not depend on any axioms|'([^']+)' depends on axioms: \[([^\]]*)\])",
        text,
    )
    names = []
    for no_axioms, with_axioms, axioms in found:
        names.append(no_axioms or with_axioms)
        require(
            set(filter(None, (x.strip() for x in axioms.split(",")))) <= ALLOWED_AXIOMS,
            "unexpected proof axiom",
        )
    require(set(names) == set(expected) and len(names) == len(expected), "missing axiom inventory")


def negative_cases(cases):
    header = (cases[0][0], cases[0][1], 0)
    operand = opcode = syscall = None
    for source, image in cases:
        pos = image.find(b"\x6a", 120, len(image) - len(SUFFIX))
        if pos >= 0 and operand is None:
            operand = (source, image, pos + 1)
        for pattern in (b"\x48\x29\xc8", b"\x48\x01\xc8", b"\x48\x0f\xaf\xc1"):
            pos = image.find(pattern, 120, len(image) - len(SUFFIX))
            if pos >= 0 and opcode is None:
                opcode = (source, image, pos + 1)
        pos = image.rfind(b"\x0f\x05")
        if pos >= 0:
            syscall = (source, image, pos + 1)
    require(all(x is not None for x in (operand, opcode, syscall)), "missing negative fixtures")
    return [header, operand, opcode, syscall]


def verify(lean: Path, root: Path, cases: list[tuple[bytes, bytes]]) -> dict:
    require(
        lean.is_absolute() and lean.is_file() and root.is_dir() and not any(root.iterdir()),
        "invalid paths",
    )
    require(len(cases) == 9, "expected nine cases")
    for module in ("Model", "X86", "Linux"):
        data = (REPO / "proofs/postfix" / f"{module}.lean").read_bytes()
        require(
            b"sorry" not in data and b"native_decide" not in data and b"axiom " not in data,
            "forbidden proof escape",
        )
        (root / f"{module}.lean").write_bytes(data)
        result = run_lean(lean, root, f"{module}.lean", f"{module}.olean")
        require(
            result.returncode == 0,
            f"{module} compilation failed: {(result.stdout + result.stderr).decode(errors='replace')[-2500:]}",
        )
        expected = {
            "Model": [
                "Postfix." + name
                for name in ("bounded_translation", "code_correct", "magnitude", "i64_magnitude")
            ],
            "X86": ["PostfixX86.encode_continuation", "PostfixX86.encode_correct"],
            "Linux": [
                "PostfixLinux.writes_word",
                "PostfixLinux.compiled",
                "PostfixLinux.read_word",
                "PostfixLinux.signed_result",
            ],
        }
        check_axioms(result.stdout, expected[module])
    text = (
        "import Linux\nset_option maxRecDepth 2048\nset_option maxHeartbeats 1500000\n"
        + "\n".join(source_for_case(i, s, image) for i, (s, image) in enumerate(cases))
    )
    (root / "Cases.lean").write_text(text)
    result = run_lean(lean, root, "Cases.lean")
    require(
        result.returncode == 0,
        f"case compilation failed: {(result.stdout + result.stderr).decode(errors='replace')[-2500:]}",
    )
    check_axioms(result.stdout, [f"{kind}{i}" for i in range(9) for kind in ("image", "execution")])
    for i, (source, image, offset) in enumerate(negative_cases(cases)):
        changed = bytearray(image)
        changed[offset] ^= 1
        tree, _ = expression(source)
        filename = f"Negative{i}.lean"
        (root / filename).write_text(
            f"import Linux\nset_option maxRecDepth 2048\nset_option maxHeartbeats 1500000\ndef e : Postfix.Expr := {tree}\nexample : {literal(bytes(changed))} = PostfixLinux.link (PostfixX86.encode e) := by rfl\n"
        )
        result = run_lean(lean, root, filename)
        message = (result.stdout + result.stderr).decode(errors="replace")
        require(
            result.returncode != 0
            and "error:" in message
            and ("rfl" in message or "reflexivity" in message),
            "negative proof did not fail at reflexivity",
        )
    return {
        "schema": "semaprax.postfix-kernel-replay.v1",
        "cases": 9,
        "negative_probes": 4,
        "images": [hashlib.sha256(image).hexdigest() for _, image in cases],
    }
