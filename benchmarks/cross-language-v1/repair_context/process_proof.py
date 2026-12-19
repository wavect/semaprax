"""Instantiate the pinned x86/Linux theorem on observed SEMAPRAX instruction plans."""

import argparse
import os
from pathlib import Path
import re
import subprocess
import tempfile

from common import (
    CheckedFailure,
    REPO_ROOT,
    compiler_argv,
    compiler_identity,
    dumps,
    file_sha256,
    run_ok,
    sha256,
    strict_json,
    write_new,
)
from exprc_pair import CASES
from portable_grammar import emit, check_corpus
from x86_kernel import expression, literal

HERE = REPO_ROOT / "proofs/postfix"
UPSTREAM = "3237c1496bb7566637d2bacf51c67d8c984d4e56"
STANDARD = {"propext", "Classical.choice", "Quot.sound"}
HEADER = """import Portable
open X86 X86.User X86.User.Linux X86.Demo Portable
set_option maxHeartbeats 16000000
set_option maxRecDepth 8192
"""


def require(ok, detail):
    if not ok:
        raise CheckedFailure("process_proof", detail)


def audit(log, expected):
    found = {}
    for line in log.splitlines():
        match = re.fullmatch(
            r"'([^']+)' (?:does not depend on any axioms|depends on axioms: \[([^\]]*)\])", line
        )
        require(match is not None, f"unexpected Lean output {line[:160]}")
        name, axioms = match.groups()
        require(name not in found, "duplicate theorem")
        actual = set(axioms.split(", ")) if axioms else set()
        require(actual <= STANDARD, f"unapproved axioms {actual}")
        found[name] = sorted(actual)
    require(set(found) == set(expected), f"theorem inventory drift {list(found)}")
    return found


def lean_run(lean, root, filename, program, output=None, reject=False):
    (root / filename).write_text(program, encoding="utf-8")
    env = {"LEAN_PATH": ".:" + os.environ["LEAN_PATH"], "PATH": os.environ["PATH"]}
    command = [str(lean), "-j1", "-s65536", filename]
    if output:
        command += ["-o", output]
    result = subprocess.run(
        command,
        cwd=root,
        env=env,
        stdin=subprocess.DEVNULL,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        text=True,
        timeout=480,
    )
    if reject:
        require(
            result.returncode == 1
            and result.stdout.count("error:") == 1
            and "error: Tactic `rfl` failed" in result.stdout
            and "is not definitionally equal to the right-hand side" in result.stdout
            and "heartbeat" not in result.stdout
            and "timeout" not in result.stdout,
            result.stdout[:900],
        )
    else:
        require(result.returncode == 0, result.stdout[:4000])
    return result.stdout


def plan_tree(source, answer):
    tree, number = expression(source)
    require(number == answer, "incorrect reference value")
    return tree.replace("Postfix.Expr.digit", "Tree.const").replace("Postfix.Expr.", "Tree.")


def assemble(lean, root, plans):
    # Evaluation supplies candidate data only. Kernel equality checks every byte below.
    program = HEADER + "".join(
        f'#eval IO.println ("[" ++ String.intercalate "," ((assemblePlan {literal(plan)}).map (fun b => toString b.toNat)) ++ "]")\n'
        for plan in plans
    )
    lines = lean_run(lean, root, "Emit.lean", program).splitlines()
    require(len(lines) == len(plans), f"missing assembler output {str(lines)[:350]}")
    images = []
    for line in lines:
        data = strict_json(line.encode(), "assembled image")
        require(
            type(data) is list
            and 176 < len(data) <= 4096
            and all(type(n) is int and 0 <= n <= 255 for n in data),
            "invalid image",
        )
        images.append(bytes(data))
    return images


def obligations(index, source, answer, plan, image):
    return f"""def tree{index} : Tree := {plan_tree(source, answer)}
def input{index} : List Nat := {literal(source)}
def plan{index} : List Nat := {literal(plan)}
def image{index} : List X86.Byte := {literal(image)}
theorem parsing{index} : Portable.parse input{index} = some tree{index} := by rfl
theorem lowering{index} : plan{index} = tree{index}.plan := by rfl
theorem artifact{index} : assemblePlan plan{index} = image{index} := by kernel_rfl
theorem fits{index} : fits (File.ofList image{index}).size := by decide +kernel
theorem prints{index} : PrintsWhenRun (.ofList image{index}) "{answer}\\n" := by
  have line : s!"{{tree{index}.expr.eval}}\\n" = "{answer}\\n" := by decide +kernel
  rw [← line]
  exact certified tree{index} plan{index} image{index} lowering{index} artifact{index} fits{index}
theorem source{index} : SourceCorrect input{index} image{index} "{answer}\\n" := by
  exact ⟨tree{index}, parsing{index}, by decide +kernel, prints{index}⟩
#print axioms parsing{index}
#print axioms source{index}
#print axioms lowering{index}
#print axioms artifact{index}
#print axioms fits{index}
#print axioms prints{index}
"""


def controls(lean, root, plan, image):
    # Mutate a concrete operand and opcode, then the ELF magic and final instruction.
    targets = [
        ("operand", plan.replace(b"7", b"8", 1), image),
        ("operation", plan.replace(b"+", b"-", 1), image),
        ("header", plan, b"\x7e" + image[1:]),
        ("exit", plan, image[:-1] + bytes([image[-1] ^ 1])),
    ]
    for name, altered, candidate in targets:
        require((altered, candidate) != (plan, image), "missing mutation")
        program = (
            HEADER
            + f"example : assemblePlan {literal(altered)} = ({literal(candidate)} : List X86.Byte) := by rfl\n"
        )
        lean_run(lean, root, "Reject.lean", program, reject=True)
    return [name for name, _, _ in targets]


def prove(lean, spx, root, images_path):
    source = HERE / "portable.spx"
    translator = root / "translator"
    argv = compiler_argv(spx)
    run_ok([*argv, "fmt", str(source), "--check"], root, timeout=30)
    run_ok(
        [*argv, "build", str(source), "--target", "native", "-o", str(translator)], root, timeout=60
    )
    plans = [emit(translator, data.decode("ascii"))[:-1] for _, data, _ in CASES]
    bridge = HERE / "Portable.lean"
    receipt = {
        "schema": "semaprax.decimal-proof.v1",
        "upstream": UPSTREAM,
        "lean": file_sha256(lean),
        "compiler": compiler_identity(argv, root, 30),
        "translator_source": file_sha256(source),
        "translator": file_sha256(translator),
        "bridge": file_sha256(bridge),
    }
    require(
        all(
            bad not in bridge.read_text()
            for bad in ("sorry", "native_decide", "axiom ", "ofReduceBool")
        ),
        "invalid bridge",
    )
    require(
        run_ok([str(lean), "--version"], root, timeout=10).startswith(b"Lean (version 4.33.1,"),
        "Lean version",
    )
    log = lean_run(lean, root, bridge.name, bridge.read_text(), "Portable.olean")
    receipt["bridge_axioms"] = audit(
        log, ["Portable.plan_executable", "Portable.certified", "X86.Demo.compilerCorrect"]
    )
    images = assemble(lean, root, plans)
    receipt["cases"] = []
    for i, ((name, data, answer), plan, image) in enumerate(zip(CASES, plans, images, strict=True)):
        program = HEADER + obligations(i, data, answer, plan, image)
        log = lean_run(lean, root, "Case.lean", program)
        names = [
            f"{tag}{i}" for tag in ("parsing", "source", "lowering", "artifact", "fits", "prints")
        ]
        receipt["cases"].append(
            {
                "name": name,
                "source": sha256(data),
                "plan": plan.decode("ascii"),
                "image": sha256(image),
                "bytes": len(image),
                "line": f"{answer}\n",
                "obligations": sha256(program.encode()),
                "axioms": audit(log, names),
            }
        )
    receipt["rejected"] = controls(lean, root, plans[0], images[0])
    receipt["grammar"] = check_corpus(translator, root)
    write_new(images_path, dumps([image.hex() for image in images]))
    return receipt


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--lean", type=Path, required=True)
    parser.add_argument("--semaprax", type=Path, required=True)
    parser.add_argument("--images", type=Path, required=True)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as tmp:
        receipt = prove(args.lean.resolve(), args.semaprax, Path(tmp), args.images)
    print(dumps(receipt).decode(), end="")


if __name__ == "__main__":
    main()
