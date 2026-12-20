"""Validate the successful main-to-printf path of actual linked release binaries."""

from common import CheckedFailure, file_sha256, run_ok, sha256
from exprc_pair import CASES, run_fixed
from production_wasm import lean_ops
from native_elf import inspect_elf
from postfix_oracle import validate
from process_proof import HERE, audit, lean_run, literal, plan_tree

OPS = {"spx_rt_mul": "timesNine", "spx_rt_add": "add", "spx_rt_sub": "negate"}


def require(ok, detail):
    if not ok:
        raise CheckedFailure("production_native", detail)


def proof(facts, source, expected, module):
    entry, text = facts["main"]
    fmt, printf = facts["format"], facts["printf"]
    require(facts["format_bytes"] == b"%lld\n\0", "unexpected printf format")
    names = [name for name in OPS if name in facts]
    require(len(names) <= 1, "unsupported helper inventory")
    tree = plan_tree(source, expected)
    code = f"""import ProductionNative
import Portable
import ProductionWasm
open ProductionNative Portable
set_option maxHeartbeats 32000000
set_option maxRecDepth 16384
def expression : Tree := {tree}
theorem sourceParse : Portable.parse {literal(source)} = some expression := by kernel_rfl
theorem sourceValue : expression.expr.eval.toInt = ({expected} : Int) := by decide +kernel
def moduleBytes : Bytes := {literal(module)}
def selectedOps : List ProductionWasm.Op := {lean_ops(validate(source, module))}
theorem exactModule : ProductionWasm.render selectedOps = moduleBytes := by kernel_rfl
theorem projection : ProductionWasm.meaning moduleBytes selectedOps exactModule = some expression.expr.eval.toInt := by decide +kernel
def textBytes : Bytes := {literal(text)}
"""
    if names:
        key = names[0]
        address, body = facts[key]
        require(len(body) == 622, "unrecognized arithmetic helper")
        code += f"""def helperBytes : Bytes := {literal(body)}
def check (bs : Bytes) (target : Nat) := chain {entry} {fmt} target {address} .{OPS[key]} bs helperBytes
theorem badArithmetic : helper .{OPS[key]} (helperBytes.set 8 0) = false := by decide +kernel
"""
    else:
        code += f"def check (bs : Bytes) (target : Nat) := folded {entry} {fmt} target bs\n"
    code += f"""theorem argument : check textBytes {printf} = some expression.expr.eval.toInt := by decide +kernel
theorem equivalent : check textBytes {printf} = ProductionWasm.meaning moduleBytes selectedOps exactModule :=
  argument.trans projection.symm
theorem badCall : check textBytes {printf + 1} = none := by decide +kernel
theorem badEntry : check (textBytes.set 0 0) {printf} = none := by decide +kernel
"""
    inventory = [
        "sourceParse",
        "sourceValue",
        "exactModule",
        "projection",
        "equivalent",
        "argument",
        "badCall",
        "badEntry",
    ] + (["badArithmetic"] if names else [])
    return code + "".join(f"#print axioms {n}\n" for n in inventory), inventory


def verify(spx, lean, sources, root):
    require(
        not lean_run(
            lean,
            root,
            "ProductionWasm.lean",
            (HERE / "ProductionWasm.lean").read_text(),
            "ProductionWasm.olean",
        ).strip(),
        "source model diagnostics",
    )
    template = HERE / "ProductionNative.lean"
    receipt = {"model": file_sha256(template), "cases": []}
    require(
        not lean_run(
            lean, root, template.name, template.read_text(), "ProductionNative.olean"
        ).strip(),
        "unexpected diagnostics",
    )
    for (name, source, expected), generated in zip(CASES, sources, strict=True):
        validate(source, generated)
        work = root / name
        work.mkdir()
        (work / "test.spx").write_bytes(generated)
        binary = work / "app"
        run_ok(
            [str(spx), "build", "test.spx", "--target", "native", "-o", str(binary)],
            work,
            timeout=60,
        )
        image = binary.read_bytes()
        facts = inspect_elf(image)
        program, names = proof(facts, source, expected, generated)
        require((work / "test.spx").read_bytes() == generated, "changed module")
        output = lean_run(lean, root, "CheckNative.lean", program)
        axioms = audit(output, names)
        require(image == binary.read_bytes(), "binary changed during proof")
        status, out, err = run_fixed([str(binary)], b"", work)
        require((status, out, err) == (0, f"{expected}\n".encode(), b""), "native execution")
        receipt["cases"].append(
            {
                "name": name,
                "source": sha256(source),
                "generated": sha256(generated),
                "image": sha256(image),
                "functions": {
                    k: {"address": v[0], "bytes": len(v[1]), "sha256": sha256(v[1])}
                    for k, v in facts.items()
                    if isinstance(v, tuple)
                },
                "plt": facts["printf"],
                "format": facts["format"],
                "value": expected,
                "status": status,
                "stdout": sha256(out),
                "obligations": sha256(program.encode()),
                "axioms": axioms,
            }
        )
    return receipt
