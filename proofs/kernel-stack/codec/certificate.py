"""Check a Wasm file against its Kernel-0 receipt, without the compiler or Node."""

import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import codec_replay as codec  # noqa: E402
import entries  # noqa: E402

r, need = codec.r, codec.need
SCHEMA = "semaprax.wasm-kernel-receipt.v1"
REPORT = "semaprax.wasm-kernel-verification.v3"
ENTRY = entries.ENTRY
KINDS = ("function", "table", "memory", "global", "tag")
PARTS = [*r.PARTS, *codec.PARTS]
CASE = ["codec", "exactFile", "automatic", "printed"]
# The receipt fits the module, but at least one export has no proof.
UNCERTIFIED = 3
# What `certified` says, beside the theorem names that carry each part.
CLAIM = dict(
    question="what these exact bytes compute",
    meaning="the source text of this receipt: the certified functions render to it "
    "(printed) and compile to the bytes of the file (exactFile)",
    scope="the entry, which takes no arguments, at every incoming call depth (automatic)",
    ends="the run ends, with a value or with a failure code (automatic)",
    failures=[
        "arithmetic: overflow, division by zero, remainder by zero",
        "contract: requires, ensures",
    ],
    assumes=[
        "the host functions for arithmetic and contracts do what the Lean model says",
        "the engine runs the file as the Lean machine model says, with enough memory and stack",
        "the Lean kernel, SHA-256 and this script are right",
    ],
    excluded="that the source in the receipt is the one you mean: compare it with --source",
)
# The same for a module with exports or functions outside the profile.
ENTRIES_CLAIM = dict(
    CLAIM,
    meaning="the declarations of the certified functions in the source text of this receipt: "
    "they stand in it (printed), and their code in the file is what they compile to (functions)",
    scope="each certified export, for every argument list of its types, at every incoming "
    "call depth (exported)",
    ends="the run ends, with a value or with a failure code, or with a trap if a word for a "
    "bool is neither 0 nor 1 (exported)",
    assumes=CLAIM["assumes"] + entries.REST["assumed"],
    rest=entries.REST["proved"],
    excluded=CLAIM["excluded"]
    + "; anything about an uncertified export; that the other text is a valid program",
)

# leanchecker 4.34.0 replays a mutual block from the member that it meets first. It
# adds what the constructors use, but not what the types of the other members use:
#   abbrev N := Nat
#   mutual
#   inductive C : N → Prop | mk : C (0 : Nat)
#   inductive D : Nat → Prop | mk : D 0
#   end
# is refused as "unknown constant 'N'". `Eval` is such a block. The checker goes by
# the hash of the names, and this name has a very small one, so this definition brings
# the types first. It proves nothing. If the order changes, the replay is refused.
ORDER = b"""
namespace KernelStack
def order2872371 (_ : Prog) (_ : Env) (_ : Fun) (_ : Result) (_ : Results) : Prop := True
end KernelStack
"""


def exports(raw):
    """Every export of a Core Wasm file, also outside the profile."""
    reader = r.artifacts.Reader(raw)
    need(reader.take(8) == b"\0asm\1\0\0\0", "Wasm header")
    found, seen = [], False
    while reader.pos < len(raw):
        tag, section = reader.byte(), r.artifacts.Reader(reader.vector())
        if tag != 7:
            continue
        need(not seen, "second export section")
        seen = True
        for _ in range(section.integer()):
            name, kind = section.vector().decode("utf-8"), section.byte()
            section.integer()
            need(kind < len(KINDS), "export kind")
            found.append((name, KINDS[kind]))
        section.done()
    return found


def receipt(wire, raw):
    data = json.loads(wire, object_pairs_hook=r.unique)
    need(
        type(data) is dict
        and data.keys() == {"schema", "module", "source", "graph", "exports"}
        and data["schema"] == SCHEMA
        and type(data["source"]) is str,
        "receipt fields",
    )
    need(
        data["module"] == {"sha256": r.sha(raw), "bytes": len(raw)},
        "the receipt belongs to another module",
    )
    reasons = {}
    for item in data["exports"]:
        need(
            type(item) is dict
            and item.keys() in ({"name", "status"}, {"name", "status", "reason"})
            and (item["status"] == "uncertified") == ("reason" in item)
            and item["status"] in ("claimed", "uncertified")
            and item["name"] not in reasons,
            "receipt export",
        )
        reasons[item["name"]] = item.get("reason")
    need(
        list(reasons) == [name for name, _ in exports(raw)],
        "the receipt lists other exports than the module has",
    )
    return data, reasons


def claim(data, raw):
    """The theorem that the bytes are the file of the source, or the reason why
    the module is outside the profile. The graph is only a hint: Lean checks the
    functions read from it against the source text and against the bytes."""
    need([name for name, _ in exports(raw)] == [ENTRY], "the module has other exports")
    need("//" not in data["source"], "the source has comments")
    program = r.reify(data["graph"])
    functions, main = r.artifacts.parse(raw)
    need(
        len(functions) == len(program)
        and program[main]["id"] == data["graph"]["entrypoint"],
        "the module and the graph have different functions",
    )
    for fn, body in zip(program, functions, strict=True):
        need(
            fn["params"] == body["params"] and fn["ret"] == body["ret"],
            "a function has another signature in the module",
        )
    need(r.ranks.witness(program, main), "a call cycle or a call chain above 255")
    nodes = [f for f in data["graph"]["nodes"] if f["kind"] == "function"]
    source = data["source"].encode()
    return (
        codec.case(0, program, main, raw)
        + f"""
namespace StackCase0
open Kernel0 KernelStack
set_option maxRecDepth 8192
set_option maxHeartbeats 5000000
def labels : List Names := {r.array(map(r.names, nodes))}
def source : Bytes := {r.array(source)}
theorem printed : render {r.FUEL} {r.spelling(data["graph"]["module"])} labels program = some source := by decide
#print axioms printed
end StackCase0
""".encode()
    )


def prove(args, chunk, parts, general, theorems):
    library = b"\n".join(map(r.read, parts))
    if args.replay:
        chunk += ORDER
    with tempfile.TemporaryDirectory(dir=args.scratch) as root:
        work = Path(root)
        version = r.run(work, args.lean, "--version").decode().strip()
        need(version.startswith("Lean (version 4.34.0,"), "unexpected Lean")
        proof = work / "Certificate.lean"
        proof.write_bytes(library + b"\n" + chunk)
        compiled = ["-o", "Certificate.olean"] if args.replay else []
        output = r.run(work, args.lean, "-j1", *compiled, proof.name, timeout=420)
        if args.replay:
            # The kernel checks every declaration again, without the elaborator.
            r.run(
                work,
                "/usr/bin/env",
                f"LEAN_PATH={work}",
                f"PATH={args.lean.parent}:/usr/bin:/bin",
                args.replay,
                "--fresh",
                "Certificate",
                timeout=1800,
            )
        need(r.read(proof, 8 * r.LIMIT) == library + b"\n" + chunk, "proof drift")
    found = codec.declarations(output)
    need(
        [name for name in found if name.startswith("StackCase")]
        == ["StackCase0." + name for name in theorems]
        and set(general) <= found.keys(),
        "proof inventory",
    )
    axioms = sorted({axiom for name in found for axiom in found[name]})
    return dict(
        version=version,
        library=hashlib.sha256(library).hexdigest(),
        axioms=axioms,
        replayed=args.replay is not None,
    )


def verify(args):
    need(
        args.lean.is_absolute()
        and args.lean.is_file()
        and args.scratch.is_absolute()
        and args.scratch.is_dir(),
        "absolute Lean executable and scratch directory required",
    )
    need(
        args.replay is None or args.replay.is_absolute() and args.replay.is_file(),
        "absolute leanchecker executable required",
    )
    raw = r.read(args.module)
    data, reasons = receipt(r.read(args.receipt, 8 * r.LIMIT), raw)
    if args.source:
        need(
            r.read(args.source) == data["source"].encode(),
            "the receipt has another source than --source; "
            "compare the canonical text that `semaprax fmt` writes",
        )
    stated, lean = None, None
    try:
        chunk = claim(data, raw)
    except ValueError:
        # Not the whole file. Its exports can still be certified one by one.
        try:
            rows, chunk, theorems = entries.plan(data, raw, exports(raw))
        except ValueError as exc:
            rows = [
                dict(name=name, status="uncertified", reason=reason or str(exc))
                for name, reason in reasons.items()
            ]
        else:
            if chunk:
                stated = ENTRIES_CLAIM
                parts = [*PARTS, entries.PART]
                general = [*codec.GENERAL, entries.THEOREM]
                lean = prove(args, chunk, parts, general, theorems)
    else:
        stated = CLAIM
        lean = prove(args, chunk, PARTS, codec.GENERAL, CASE)
        rows = [dict(name=ENTRY, status="certified")]
    report = dict(
        schema=REPORT,
        module=data["module"],
        source=dict(
            sha256=r.sha(data["source"].encode()),
            compared="matches" if args.source else "not compared",
        ),
        claim=stated,
        lean=lean,
        exports=rows,
    )
    wire = json.dumps(report, sort_keys=True, separators=(",", ":")) + "\n"
    return wire, 0 if all(row["status"] == "certified" for row in rows) else UNCERTIFIED


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("module", "receipt", "lean", "scratch"):
        parser.add_argument("--" + name, type=Path, required=True)
    parser.add_argument("--source", type=Path, help="the source that you mean")
    parser.add_argument("--replay", type=Path, help="leanchecker of the same Lean")
    try:
        wire, status = verify(parser.parse_args())
        sys.stdout.write(wire)
        sys.exit(status)
    except (
        OSError,
        ValueError,
        KeyError,
        TypeError,
        IndexError,
        RecursionError,
        subprocess.TimeoutExpired,
    ) as exc:
        sys.exit(f"refused: {exc}")
