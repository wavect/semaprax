"""Instantiate the scalar refinement theorems on the exact released artifacts."""

from pathlib import Path
import os
import sys
import tempfile

from common import file_sha256, run_ok, sha256, strict_json
from exprc_pair import CASES
from native_elf import inspect_elf
from postfix_oracle import validate
from process_proof import HERE, audit, lean_run, require
from production_native import OPS
from production_replay import sources_for
from production_wasm import expected_envelope, lean_ops, sections
from scalar_wasm_check import MODELS, check, compile_models, statement, witness

THEOREMS = {
    **MODELS,
    "ProductionNative": [],
    "NativeRefinement": [
        f"NativeRefinement.{name}"
        for name in (
            "unsigned_i64",
            "signed_i64",
            "zero",
            "unsigned32",
            "signed32",
            "packed",
            "octets",
            "translated",
        )
    ],
}


def obligations(source, module, body, facts, value):
    entry, main = facts["main"]
    fmt, plt = facts["format"], facts["printf"]
    require(facts["format_bytes"] == b"%lld\n\0", "printf format")
    names = [name for name in OPS if name in facts]
    require(len(names) <= 1, "unexpected helper set")
    rows = validate(source, module)
    require(lean_ops(rows) == lean_ops(witness(body)), "operation witness drift")
    program = f"""import WasmRefinement
import NativeRefinement
open ProductionNative NativeRefinement
{statement(module, body)}
def elfMain : Bytes := {list(main)}
theorem result : ProductionWasm.meaning src ops input = some ({value} : Int) := by decide +kernel
"""
    if names:
        address, fn = facts[names[0]]
        program += f"""def helperCode : Bytes := {list(fn)}
def check (bs : Bytes) := chain {entry} {fmt} {plt} {address} .{OPS[names[0]]} bs helperCode
theorem nativeCorrect : check elfMain = ProductionWasm.meaning src ops input := by
  rw [result]
  decide +kernel
"""
    else:
        require(21 <= len(main) <= 26, "folded main length")
        disp = " ".join(map(str, main[4:8] + main[-8:-4]))
        program += f"""def check := folded {entry} {fmt} {plt}
theorem nativeCorrect : check elfMain = ProductionWasm.meaning src ops input :=
  NativeRefinement.translated ops src elfMain input ({value}) result (by decide +kernel)
    {entry} {fmt} {plt} {disp}
    (by unfold bytes4; decide +kernel) (by unfold bytes4; decide +kernel)
    (by unfold fmtTarget; decide +kernel) (by unfold callTarget; decide +kernel)
    (by decide +kernel)
"""
    program += """theorem badNative : check (elfMain.set 0 0) = none := by decide +kernel
theorem agree : ProductionWasm.machine wasm = check elfMain :=
  wasmCorrect.trans nativeCorrect.symm
"""
    inventory = (
        "input",
        "result",
        "wasmCorrect",
        "badWasm",
        "nativeCorrect",
        "badNative",
        "agree",
    )
    return program + "".join(f"#print axioms {n}\n" for n in inventory), inventory


def shared_operand(spx, lean, root):
    # This DAG uses the same local twice. Its final square overflows i64.
    module = b'module compiled;\n\n@id("compiled.main")\nfn main() -> i64\n{\n    let v0 = 9;\n'
    for i in range(5):
        module += f"    let v{i + 1} = v{i} * v{i};\n".encode()
    module += b"    v5\n}\n"
    work = root / "shared"
    work.mkdir()
    (work / "test.spx").write_bytes(module)
    run_ok(
        [str(spx), "build", "test.spx", "--target", "wasm", "-o", "web"],
        work,
        timeout=90,
    )
    blob = (work / "web/app.wasm").read_bytes()
    require((work / "test.spx").read_bytes() == module, "shared source changed")
    result = check(lean, root, module, blob)
    require(result["operations"] == 6, "shared operation inventory")
    proof = "import WasmRefinement\n" + statement(module, expected_envelope(sections(blob)))
    proof += """theorem overflowed : ProductionWasm.machine wasm = none := by
  rw [wasmCorrect]
  decide +kernel
#print axioms overflowed
"""
    audit(lean_run(lean, root, "Overflow.lean", proof), ["overflowed"])
    # Change one legal digit, leaving an otherwise well-scoped expression.
    bad = module.replace(b"v0 = 9", b"v0 = 8")
    program = "import WasmRefinement\n" + statement(
        bad, expected_envelope(sections(blob))
    )
    lean_run(lean, root, "BadScalar.lean", program, reject=True)
    print("Shared operand checked and source mutation rejected", flush=True)


def replay(spx, lean, root):
    receipt = strict_json(
        (HERE / "production-observations.json").read_bytes(), "production"
    )
    require(
        file_sha256(spx) == receipt["compiler"]["executable_sha256"], "compiler drift"
    )
    require(
        file_sha256(HERE / "compiler.spx") == receipt["translator_source"],
        "translator drift",
    )
    require(
        file_sha256(HERE / "ProductionNative.lean") == receipt["native"]["model"],
        "native model",
    )
    require(
        file_sha256(HERE / "ProductionWasm.lean") == receipt["wasm"]["proof"],
        "Wasm model",
    )
    rows = zip(
        CASES,
        sources_for(spx, root),
        receipt["wasm"]["cases"],
        receipt["native"]["cases"],
        strict=True,
    )
    for (name, source, value), module, w, n in rows:
        work = root / name
        work.mkdir()
        (work / "test.spx").write_bytes(module)
        for record in (w, n):
            require(
                (record["name"], record["source"], record["value"], record["generated"])
                == (name, sha256(source), value, sha256(module)),
                "case substitution",
            )
        for target, output in (("wasm", "web"), ("native", str(work / "app"))):
            run_ok(
                [str(spx), "build", "test.spx", "--target", target, "-o", output],
                work,
                timeout=90,
            )
            require((work / "test.spx").read_bytes() == module, "source changed")
        wasm, elf = (work / "web/app.wasm").read_bytes(), (work / "app").read_bytes()
        require(
            (sha256(wasm), sha256(elf)) == (w["wasm"], n["image"]), "artifact drift"
        )
        body = expected_envelope(sections(wasm))
        facts = inspect_elf(elf)
        code, inventory = obligations(source, module, body, facts, value)
        audit(lean_run(lean, root, "Agreement.lean", code), inventory)
        print(f"{name} proved agreement and rejected both mutations", flush=True)
    shared_operand(spx, lean, root)


if __name__ == "__main__":
    os.environ["LEAN_PATH"] = "."
    tool = Path(sys.argv[1]).absolute()
    with tempfile.TemporaryDirectory() as temp:
        for name, model in compile_models(tool, Path(temp), THEOREMS).items():
            print(name, sorted(model["axioms"]), flush=True)
        if len(sys.argv) == 3:
            replay(Path(sys.argv[2]).absolute(), tool, Path(temp))
        elif len(sys.argv) != 2:
            raise SystemExit("expected LEAN [SEMAPRAX]")
