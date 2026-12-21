"""Translate two linked Darwin arm64 probes and refute any return-value mismatch."""

import argparse
import hashlib
import itertools
import json
from pathlib import Path
import platform
import shutil
import struct
import subprocess
import tempfile

import z3

HERE = Path(__file__).resolve().parent
CASES = HERE.parents[1] / "benchmarks/cross-language-v1/thera/cases"
PINS = {
    "clip": "16205a9ba304112984b877ab1b40b745933ac29adfa3b9ddb7cc217346913f2e",
    "bucket": "1c24e3e4d80040afdf320bb06cf06eacebe077622f80f63887c4c5a084895337",
}
BOUNDARIES = (-(1 << 63), -1, 0, 9, 10, 19, 20, (1 << 63) - 1)


def require(ok, message):
    if not ok:
        raise ValueError(message)


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def run(root, *args):
    return subprocess.check_output(args, cwd=root, timeout=30, text=True).strip()


def extract(root):
    # nm supplies symbol names and virtual addresses. Read the actual bytes
    # from the single file-backed executable __TEXT,__text section.
    symbols = []
    for line in run(root, "nm", "-n", "probe").splitlines():
        fields = line.split()
        if len(fields) == 3 and fields[1] in ("t", "T"):
            symbols.append((fields[2], int(fields[0], 16)))
    (start,) = [addr for name, addr in symbols if name == "_thera_probe"]
    (end,) = [addr for name, addr in symbols if name == "_main"]
    size = end - start
    require(0 < size <= 256 and not (start | end) & 3, "invalid symbol range")
    require(not any(start < a < end for _, a in symbols), "intervening symbol")
    data = (root / "probe").read_bytes()
    magic, cpu, _, kind, count, length, _, _ = struct.unpack_from("<8I", data)
    require(
        (magic, cpu, kind) == (0xFEEDFACF, 0x100000C, 2),
        "expected thin arm64 executable",
    )
    pos = 32
    require(pos + length <= len(data), "truncated commands")
    sections = []
    for _ in range(count):
        cmd, n = struct.unpack_from("<II", data, pos)
        require(n >= 8 and pos + n <= 32 + length, "bad load command")
        if cmd == 0x19:
            _, _, seg, vm, mem, fileoff, filesize, _, prot, num, _ = struct.unpack_from(
                "<II16sQQQQIIII", data, pos
            )
            require(n == 72 + 80 * num, "bad segment")
            if seg.rstrip(b"\0") == b"__TEXT":
                require(
                    prot == 5 and fileoff + filesize <= len(data) and filesize <= mem,
                    "invalid text mapping",
                )
                for i in range(num):
                    sect, owner, addr, span, offset = struct.unpack_from(
                        "<16s16sQQI", data, pos + 72 + 80 * i
                    )
                    if sect.rstrip(b"\0") == b"__text" and owner == seg:
                        require(
                            vm <= addr <= start < end <= addr + span <= vm + filesize,
                            "outside text",
                        )
                        require(offset == fileoff + addr - vm, "section mapping")
                        sections.append(offset + start - addr)
        pos += n
    require(pos == 32 + length, "command size")
    (offset,) = sections
    return list(struct.unpack_from(f"<{size // 4}I", data, offset))


def graph_value(graph, case, x, y):
    (fn,) = [row for row in graph["nodes"] if row["id"] == "app." + case]
    require(
        graph["schema"] == "semaprax.graph.v10"
        and fn["kind"] == "function"
        and fn["return_type_id"] == "i64"
        and not any(
            fn[k] for k in ("effects", "calls", "requires_graph", "ensures_graph")
        ),
        "unsupported function",
    )
    params = fn["params"]
    require(
        len(params) == (2 if case == "clip" else 1)
        and all(p["type_id"] == "i64" for p in params),
        "parameters",
    )
    env = {p["id"]: v for p, v in zip(params, (x, y))}

    def expression(e):
        k = e["kind"]
        if k == "block" and not e["statements"]:
            return expression(e["tail"])
        if k == "place" and not e["place"]["projections"]:
            return env[e["place"]["root"]]
        if k == "int" and 0 <= int(e["value"]) < 2**63:
            return z3.BitVecVal(int(e["value"]), 64)
        if k == "if":
            return z3.If(
                expression(e["condition"]), expression(e["then"]), expression(e["else"])
            )
        if k == "binary" and e["op"] in ("<", ">"):
            a, b = expression(e["left"]), expression(e["right"])
            return a < b if e["op"] == "<" else a > b
        raise ValueError("unmodeled expression")

    return expression(fn["body"])


def machine(words, x, y):
    # Only initialized argument registers, X8 scratch and XZR are readable.
    # No memory, branch, stack, link register or callee-saved register updates.
    require(1 < len(words) <= 64 and words[-1] == 0xD65F03C0, "missing RET X30")
    regs = {0: x, 1: y, 31: z3.BitVecVal(0, 64)}
    flags = {}
    for w in words[:-1]:
        rd, rn, rm = w & 31, (w >> 5) & 31, (w >> 16) & 31
        if w & 0xFFE0FC1F == 0xEB00001F or w & 0xFFC0001F == 0xF100001F:
            require(rn != 31, "SP comparison")
            a = regs[rn]
            b = regs[rm] if w >> 24 == 0xEB else z3.BitVecVal((w >> 10) & 4095, 64)
            # CMP computes NZCV as SUBS. LO is borrow, LT is N != V.
            flags = {2: z3.UGE(a, b), 3: z3.ULT(a, b), 10: a >= b, 11: a < b}
        elif w & 0xFFE00000 == 0x52800000 and rd in (0, 8):
            regs[rd] = z3.BitVecVal((w >> 5) & 65535, 64)  # MOVZ Wd, zero extended
        elif w & 0xFFE00800 == 0x9A800000 and rd in (0, 8):
            cond = (w >> 12) & 15
            require(cond in flags, "unknown condition")
            regs[rd] = z3.If(
                flags[cond], regs[rn], regs[rm] + ((w >> 10) & 1)
            )  # CSEL / CSINC
        else:
            raise ValueError(f"unmodeled instruction {w:08x}")
    return regs[0]


def solve(mismatch):
    solver = z3.Solver()
    solver.set(timeout=10000)
    solver.add(mismatch)
    result = solver.check()
    require(result in (z3.sat, z3.unsat), "inconclusive solver")
    return result


def check(root, emitter, case):
    shutil.copyfile(CASES / (case + ".spx"), root / "source.spx")
    require(sha(root / "source.spx") == PINS[case], "source changed")
    shutil.copyfile(HERE / "driver.c", root / "driver.c")
    run(root, emitter)
    run(
        root, "clang", "-std=c11", "-O2", "-D" + case.upper(), "driver.c", "-o", "probe"
    )
    words = extract(root)
    graph = json.loads((root / "graph.json").read_bytes())
    x, y = z3.BitVecs("x y", 64)
    expected = (
        z3.If(x > y, y, x)
        if case == "clip"
        else z3.If(
            x < 10,
            z3.BitVecVal(1, 64),
            z3.If(x < 20, z3.BitVecVal(2, 64), z3.BitVecVal(3, 64)),
        )
    )
    require(
        solve(graph_value(graph, case, x, y) != expected) == z3.unsat, "graph mismatch"
    )
    require(solve(machine(words, x, y) != expected) == z3.unsat, "machine mismatch")
    wrong = words.copy()
    wrong[-2] ^= 1 << 12  # invert final condition
    require(solve(machine(wrong, x, y) != expected) == z3.sat, "ineffective mutation")
    for bad in (words[:-1], [0xD503201F] + words, words + [0xD65F03C0]):
        try:
            machine(bad, x, y)
        except ValueError:
            continue
        raise ValueError("malformed probe accepted")
    for a, b in itertools.product(BOUNDARIES, repeat=2):
        value = min(a, b) if case == "clip" else 1 + (a >= 10) + (a >= 20)
        require(
            run(root, "./probe", str(a), str(b)) == str(value), "execution mismatch"
        )
    return {
        "sha256": {
            f: sha(root / f)
            for f in ("source.spx", "graph.json", "generated.c", "driver.c", "probe")
        },
        "words": [f"{w:08x}" for w in words],
        "graph_mismatch": "unsat",
        "machine_mismatch": "unsat",
        "inverted_condition_mismatch": "sat",
        "rejected_controls": 3,
        "executions": len(BOUNDARIES) ** 2,
    }


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--emitter", required=True, type=Path)
    parser.add_argument("--scratch", required=True, type=Path)
    parser.add_argument("--lean", required=True, type=Path)
    args = parser.parse_args()
    require(
        (platform.system(), platform.machine()) == ("Darwin", "arm64"),
        "requires native Darwin arm64",
    )
    lean = args.lean.resolve(strict=True)
    lines = run(HERE, lean, "-j1", "Select.lean").splitlines()
    axioms = " ".join(line.strip() for line in lines[:-2])
    require("sorryAx" not in axioms and "warning:" not in axioms, "unfinished proof")
    for theorem in ("linked_clip", "linked_bucket"):
        require(f"'Select.{theorem}' depends on axioms" in axioms, "missing theorem")
    report = {
        "schema": "semaprax.thera.probe.v1",
        "z3": z3.get_version_string(),
        "clang": run(HERE, "clang", "--version").splitlines()[0],
        "emitter_source": sha(HERE / "emit.rs"),
        "lean": run(HERE, lean, "--version"),
        "lean_source": sha(HERE / "Select.lean"),
        "lean_dependencies": axioms,
        "cases": {},
    }
    for case, line in zip(("clip", "bucket"), lines[-2:], strict=True):
        with tempfile.TemporaryDirectory(dir=args.scratch) as root:
            report["cases"][case] = check(
                Path(root), args.emitter.resolve(strict=True), case
            )
            require(
                json.loads(line) == [int(w, 16) for w in report["cases"][case]["words"]],
                "linked code differs from proved Lean template",
            )
    print(json.dumps(report, indent=2, sort_keys=True))


if __name__ == "__main__":
    main()
