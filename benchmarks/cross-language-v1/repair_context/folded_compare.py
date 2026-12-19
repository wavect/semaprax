"""Check the alternative decimal output program on the same nine native and model runs."""

from pathlib import Path
import sys
import tempfile

from common import dumps, file_sha256, sha256, strict_json
from exprc_pair import CASES, notation, run_fixed, require
from independent_pair import full_control
from independent_proof import build, controls, encode
from model_guest import replay
from portable_grammar import emit
from process_proof import HERE, HEADER, audit, lean_run, literal, plan_tree


def program_for(source, answer, data):
    return (
        HEADER.replace("import Portable", "import Portable\nimport Folded")
        + f'''
def expression : Tree := {plan_tree(source, answer)}
def output : String := "{answer}\\n"
def payload : List X86.Byte := {literal(data)}
theorem matches : Folded.image output = payload := by kernel_rfl
theorem correct : SourceCorrect {literal(source)} payload output := by
  refine ⟨expression, by kernel_rfl, by decide +kernel, ?_⟩
  exact Folded.certified output payload (by decide +kernel) matches (by decide +kernel)
    (by decide +kernel) (by decide +kernel)
theorem reject : Folded.image output ≠ payload.set 189 0 := by
  rw [matches]
  decide +kernel
#print axioms matches
#print axioms correct
#print axioms reject
'''
    )


def verify(spx, lean, exprc, runner, root):
    prior = strict_json((HERE / "model-observations.json").read_bytes(), "runner")
    reference = strict_json((HERE / "exprc-observations.json").read_bytes(), "exprc")
    require(
        file_sha256(runner) == prior["runner"]
        and file_sha256(exprc) == prior["exprc"] == reference["exprc"],
        "unrecognized tools",
    )
    frontend = build(spx, root, "portable")
    stage = build(spx, root, "folded")
    controls(stage, root)
    rows = []
    for i, (name, source, value) in enumerate(CASES):
        expected = f"{value}\n".encode()
        plan = emit(frontend, source.decode("ascii"))
        image = encode(stage, plan, root)
        program = program_for(source, value, image)
        axioms = audit(
            lean_run(lean, root, "Output.lean", program), ["matches", "correct", "reject"]
        )
        status, upstream, err = run_fixed([str(exprc)], notation(source, value), root)
        ref = reference["cases"][i]
        require(
            status == 0
            and not err
            and name == ref["name"]
            and sha256(upstream) == ref["execution"]["elf_sha256"],
            "Rattle drift",
        )
        row = {
            "name": name,
            "value": value,
            "source": sha256(source),
            "plan": sha256(plan),
            "obligations": sha256(program.encode()),
            "axioms": axioms,
        }
        for role, blob in (("folded", image), ("rattle", upstream)):
            path = root / f"{role}-{i}"
            with path.open("xb") as f:
                f.write(blob)
            path.chmod(0o500)
            require(path.read_bytes() == blob, "image drift")
            status, out, err = run_fixed([str(path)], b"", root)
            require((status, out, err) == (0, expected, b""), "native execution")
            full_control(path, root)
            guest = replay(runner, blob, sha256(blob), expected, root)
            if role == "rattle":
                require(guest == prior["cases"][i]["rattle"], "model drift")
            row[role] = {
                "bytes": len(blob),
                "status": status,
                "stdout": sha256(out),
                "write_failure": 1,
                "guest": guest,
            }
        rows.append(row)
    return {
        "schema": "semaprax.folded-linux.v1",
        "cases": rows,
        "compiler": file_sha256(spx),
        "exprc": file_sha256(exprc),
        "runner": file_sha256(runner),
        "frontend": file_sha256(frontend),
        "stage": file_sha256(stage),
        "source": file_sha256(HERE / "folded.spx"),
        "model": file_sha256(HERE / "Folded.lean"),
    }


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as work:
        print(dumps(verify(*(Path(arg) for arg in sys.argv[1:]), Path(work))).decode(), end="")
