"""Rebuild attested native images, instantiate instruction rules and time the same bytes."""

import json
from pathlib import Path
import sys
import tempfile

from common import file_sha256, run_ok, sha256
from exprc_pair import CASES
from native_elf import inspect_elf
from process_proof import HERE, audit, lean_run, literal, require
from production_native import OPS, proof
from production_replay import sources_for
from release_pair import compare, receipts

RULES = (
    "preserves",
    "adjacent",
    "encoded",
    "clearArg",
    "clearVarargs",
    "add",
    "negate",
    "multiply",
    "unsigned",
    "signed",
)
# Layouts admitted by ProductionNative.chain in the pinned Clang release.
CHAINS = {
    "spx_rt_add": (
        "seedAdd",
        143,
        "rdx",
        9,
        "plus",
        5,
        "add",
        3,
        ".rsi (fun t => t.get .rsi + t.get .rdx)",
    ),
    "spx_rt_mul": (
        "seedTimes",
        165,
        "rsi",
        729,
        "times",
        13,
        "multiply",
        4,
        ".rax (fun t => t.get .rsi * 9#64)",
    ),
    "spx_rt_sub": (
        "seedNeg",
        134,
        "rsi",
        1,
        "neg",
        28,
        "negate",
        3,
        ".rsi (fun t => -t.get .rsi)",
    ),
}
ADD_OFFSETS = [138, 185, 223, 261, 299]


def printf_clear(entry, text, plt):
    # Diagnostic calls can use the same variadic prefix later in main.
    matches = [
        i
        for i in range(len(text) - 6)
        if text[i : i + 3] == bytes.fromhex("31c0e8")
        and entry + i + 7 + int.from_bytes(text[i + 3 : i + 7], "little", signed=True)
        == plt
    ]
    require(len(matches) == 1, "missing or ambiguous printf")
    return matches[0]


def obligations(facts, source, answer, module, old):
    base, names = proof(facts, source, answer, module)
    require(sha256(base.encode()) == old["obligations"], "native proof drift")
    text = facts["main"][1]
    helper = next((name for name in OPS if name in facts), None)
    lines = ["import NativeISA", base]
    loads = []

    def effect(label, target, offset, width, semantics, rule):
        data = text if target == "textBytes" else facts[helper][1]
        chunk = data[offset : offset + width]
        require(len(chunk) == width, "short instruction")
        cut = f"NativeISA.slice {target} {offset} {width}"
        lines.append(f"""theorem {label} : NativeISA.Effect ({cut}) {semantics} := by
  rw [show {cut} = {literal(chunk)} from by kernel_rfl]
  exact NativeISA.{rule}""")

    def load(offset, reg, n):
        width = 7 if n < 0 else 5 if n else 2
        rule = (
            f"signed ({n}#64) (by kernel_rfl)"
            if n < 0
            else (f"unsigned .{reg} {n} (by kernel_rfl)" if n else "clearArg")
        )
        effect(
            f"load{len(loads)}",
            "textBytes",
            offset,
            width,
            f".{reg} (fun _ => {n}#64)",
            rule,
        )
        loads.append([offset, width, reg, n])

    if helper:
        seed, offset, reg, value, op, count, rule, width, semantics = CHAINS[helper]
        load(offset, reg, value)
        effect("arithmetic", "helperBytes", 7, width, semantics, rule)
        start = f"{seed} (by kernel_rfl) load0"
    else:
        count, value = 0, answer
        lines.append("def helperBytes : Bytes := []")
        load(8, "rsi", answer)
        start = f"argument (width := {loads[0][1]}) rfl load0"

    path = "NativeISA.DataPath textBytes helperBytes"
    lines.append(f"theorem step0 : {path} 0 ({value}#64) := .{start}")
    values = [value]
    for k in range(count):
        term = f".{op} step{k}"
        if op == "plus":
            n = k + 5
            load(ADD_OFFSETS[k], "rsi", n)
            term = f".plus (n := {n}#64) step{k} (by decide) load{k + 1}"
            value += n
        elif op == "times":
            value *= 9
        else:
            value = -value
        values.append(value)
        lines.append(
            f"theorem step{k + 1} : {path} {k + 1} ({value}#64) := {term} arithmetic"
        )
    require(value == answer, "register chain")
    clear = printf_clear(facts["main"][0], text, facts["printf"])
    effect("varargs", "textBytes", clear, 2, ".rax (fun _ => 0#64)", "clearVarargs")
    off = loads[0][0]
    zero = f"(NativeISA.slice textBytes {clear} 2)"
    if helper:
        call = f"NativeISA.ClearsAL {zero}"
        final = "NativeISA.preserves varargs"
    else:
        require(clear == 8 + loads[0][1], "non-adjacent argument setup")
        call = f"NativeISA.Arguments (NativeISA.slice textBytes 8 {loads[0][1]}) {zero} (BitVec.ofInt 64 v)"
        final = f"by rw [show BitVec.ofInt 64 ({answer}) = ({answer}#64) from by kernel_rfl]; exact NativeISA.adjacent load0 varargs"
    lines.append(f"""theorem badLoad : check (textBytes.set {off} 0) {facts["printf"]} = none := by decide +kernel
theorem releaseResult : ∃ v : Int,
    ProductionWasm.meaning moduleBytes selectedOps exactModule = some v ∧
    check textBytes {facts["printf"]} = some v ∧
    {path} {count} (BitVec.ofInt 64 v) ∧
    {call} := by
  refine ⟨{answer}, ?_, ?_, ?_, {final}⟩
  · rw [projection, sourceValue]
  · rw [argument, sourceValue]
  · exact step{count}
#print axioms badLoad
#print axioms releaseResult
""")
    return (
        "\n".join(lines),
        [*names, "badLoad", "releaseResult"],
        {
            "helper": helper,
            "applications": count,
            "loads": loads,
            "values": values,
            "clear_offset": clear,
        },
    )


def replay(spx, lean, exprc, log, root):
    receipt, _, _ = receipts()
    require(receipt["compiler"]["executable_sha256"] == file_sha256(spx), "compiler")
    require(
        receipt["translator_source"] == file_sha256(HERE / "compiler.spx"), "translator"
    )
    require(
        receipt["native"]["model"] == file_sha256(HERE / "ProductionNative.lean"),
        "native model",
    )
    require(
        receipt["wasm"]["proof"] == file_sha256(HERE / "ProductionWasm.lean"),
        "source model",
    )
    require(
        run_ok([str(lean), "--version"], root, timeout=10).startswith(
            b"Lean (version 4.33.1,"
        ),
        "Lean",
    )
    result = {
        "schema": "semaprax.native-isa.v1",
        "rules": file_sha256(HERE / "NativeISA.lean"),
        "axioms": audit(log.read_text(), ["NativeISA." + n for n in RULES]),
        "cases": [],
    }
    for model in ["ProductionWasm", "ProductionNative", "Portable"]:
        filename = model + ".lean"
        output = lean_run(
            lean, root, filename, (HERE / filename).read_text(), model + ".olean"
        )
        audit(
            output,
            [
                "Portable.plan_executable",
                "Portable.certified",
                "X86.Demo.compilerCorrect",
            ]
            if model == "Portable"
            else [],
        )
    modules = sources_for(spx, root)
    binaries = []
    for (name, source, answer), module, old in zip(
        CASES, modules, receipt["native"]["cases"], strict=True
    ):
        work = root / name
        work.mkdir()
        (work / "test.spx").write_bytes(module)
        binary = work / "app"
        run_ok(
            [str(spx), "build", "test.spx", "--target", "native", "-o", str(binary)],
            work,
            timeout=60,
        )
        image = binary.read_bytes()
        require(
            sha256(image) == old["image"]
            and sha256(module) == old["generated"]
            and (work / "test.spx").read_bytes() == module,
            "unrecognized release output",
        )
        code, names, details = obligations(
            inspect_elf(image), source, answer, module, old
        )
        axioms = audit(lean_run(lean, root, "Effects.lean", code), names)
        require(binary.read_bytes() == image, "image drift")
        binaries.append(image)
        result["cases"].append(
            {
                "name": name,
                "image": sha256(image),
                "bytes": len(image),
                "obligations": sha256(code.encode()),
                "axioms": axioms,
                **details,
            }
        )
    result["comparison"], timing = compare(exprc, modules, binaries, root)
    return result, timing


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as tmp:
        observed, launches = replay(*(Path(p) for p in sys.argv[1:]), Path(tmp))
        for tag, record in (("ISA_TRACE", observed), ("TIMING_TRACE", launches)):
            print(tag, json.dumps(record, sort_keys=True, separators=(",", ":")))
