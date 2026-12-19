"""Validate the exact output of the two SEMAPRAX stages before launching either ELF."""

import hashlib
from pathlib import Path
import re
import sys
import tempfile

from common import CheckedFailure, dumps, file_sha256, run, run_ok, sha256, strict_json
from independent_pair import cases, compare
from portable_grammar import emit
from process_proof import HERE, HEADER, UPSTREAM, audit, lean_run, literal, plan_tree

INTRO = HEADER.replace("import Portable", "import Independent")
BAD_PLANS = (
    b"",
    b"\n",
    b"1",
    b"1\n\n",
    b"12\n",
    b"p\n",
    b"12+\n",
    b"2p1r\n",
    b"2p1r~\n",
    b"1r+\n",
    b"1p\n",
    b"1!\n",
    b"1\n2\n",
    b"0" + b"~" * 31 + b"\n",
    b"1p" * 16 + b"2" + b"r+" * 16 + b"\n",
)


def require(ok, detail):
    if not ok:
        raise CheckedFailure("independent_proof", detail)


def encode(encoder: Path, plan: bytes, root: Path) -> bytes:
    (root / "plan").write_bytes(plan)
    answer = run([str(encoder), "plan"], root, timeout=10, max_stdout=4096)
    require(
        answer.status == 0
        and not answer.stderr
        and re.fullmatch(rb"(?:[a-f0-9]{2}){176,1024}\n", answer.stdout),
        f"invalid ELF encoding for {plan!r} ({answer.status}, {answer.stderr[:128]!r})",
    )
    return bytes.fromhex(answer.stdout.decode("ascii"))


def controls(encoder, root):
    for plan in BAD_PLANS:
        (root / "plan").write_bytes(plan)
        result = run([str(encoder), "plan"], root, timeout=10)
        require(
            (result.status, result.stdout, result.stderr) == (2, b"", b"invalid plan\n"),
            f"accepted bad plan {plan!r}",
        )
    for args in ([], ["plan", "plan"]):
        result = run([str(encoder), *args], root, timeout=10)
        require(
            (result.status, result.stdout, result.stderr) == (2, b"", b"invalid plan\n"),
            "wrong encoder usage",
        )


def obligation(i, source, answer, image):
    return f'''def tree{i} : Tree := {plan_tree(source, answer)}
def elf{i} : List X86.Byte := {literal(image)}
theorem case{i} : SourceCorrect {literal(source)} elf{i} "{answer}\\n" := by
  have line : s!"{{tree{i}.expr.eval}}\\n" = "{answer}\\n" := by decide +kernel
  refine ⟨tree{i}, by kernel_rfl, line, ?_⟩
  rw [← line]
  exact Independent.certified tree{i} elf{i} (by decide +kernel) (by kernel_rfl)
#print axioms case{i}
'''


def prove(lean, root, records, images):
    require(len(records) == len(images) > 0, "empty or incomplete inventory")
    digest = hashlib.sha256()
    for start in range(0, len(images), 24):
        group = range(start, min(len(images), start + 24))
        program = INTRO + "".join(
            obligation(i, records[i][1], records[i][2], images[i]) for i in group
        )
        result = lean_run(lean, root, "Cases.lean", program)
        inventory = audit(result, [f"case{i}" for i in group])
        digest.update(dumps([sha256(program.encode()), inventory]))
    # Explicitly disprove equality on changes to header, operand, ALU instruction and exit.
    sample = images[0]
    mutations = {
        "magic": 0,
        "operand": 189,
        "opcode": sample.index(b"\x48\x01\xc8", 186) + 1,
        "exit": len(sample) - 1,
    }
    program = INTRO + f"def tree : Tree := {plan_tree(records[0][1], records[0][2])}\n"
    for label, pos in mutations.items():
        bad = bytearray(sample)
        bad[pos] ^= 1
        program += f"theorem {label}Drift : Independent.image tree ≠ {literal(bytes(bad))} := by decide +kernel\n#print axioms {label}Drift\n"
    audit(lean_run(lean, root, "Mutation.lean", program), [k + "Drift" for k in mutations])
    return {"proved": len(images), "proof_transcript": digest.hexdigest(), "corruptions": mutations}


def build(spx, root, name):
    source = HERE / f"{name}.spx"
    path = root / name
    run_ok([str(spx), "fmt", str(source), "--check"], root, timeout=10)
    run_ok(
        [str(spx), "build", str(source), "--target", "native", "-o", str(path)], root, timeout=60
    )
    return path


def replay(spx, lean, exprc, root):
    plans = build(spx, root, "portable")
    encoder = build(spx, root, "elf")
    controls(encoder, root)
    records = cases()
    images = [
        encode(encoder, emit(plans, source.decode("ascii")), root) for _, source, _ in records
    ]
    prior = strict_json((HERE / "portable-images-observations.json").read_bytes(), "prior")
    require([i.hex() for i in images[:9]] == prior, "original nine differ")
    receipt = prove(lean, root, records, images)
    receipt.update(
        {
            "schema": "semaprax.independent-elf.v1",
            "upstream": UPSTREAM,
            "compiler": file_sha256(spx),
            "sources": {
                name: file_sha256(HERE / name)
                for name in ("Independent.lean", "Portable.lean", "portable.spx", "elf.spx")
            },
            "usage_controls": 2,
            "malformed": len(BAD_PLANS),
            "sizes": [len(x) for x in images[-2:]],
            "comparison": compare(exprc, plans, encoder, images, root),
        }
    )
    return receipt


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as work:
        print(dumps(replay(*(Path(x) for x in sys.argv[1:]), Path(work))).decode(), end="")
