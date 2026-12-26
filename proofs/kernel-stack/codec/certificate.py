"""Check a Wasm file against its Kernel-0 receipt, without the compiler or Node."""

import argparse
import hashlib
import json
from pathlib import Path
import re
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import codec_replay as codec  # noqa: E402
import copy_export  # noqa: E402
import entries  # noqa: E402
import floating  # noqa: E402
import read_only  # noqa: E402
import statements  # noqa: E402

r, need = codec.r, codec.need
SCHEMA = "semaprax.wasm-kernel-receipt.v1"
REPORT = "semaprax.wasm-kernel-verification.v4"
ENTRY = entries.ENTRY
KINDS = ("function", "table", "memory", "global", "tag")
PARTS = [*r.PARTS, *codec.PARTS]
CASE = ["StackCase0." + t for t in ("codec", "exactFile", "automatic", "printed")]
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
        "semaprax.arithmetic.v1 codes 1–3 for addition, subtraction and multiplication "
        "overflow, 4–5 for division by zero and overflow, 6–7 for remainder by zero "
        "and overflow, 8 for negation overflow",
        "semaprax.contract.v1 code 1 for requires and 2 for ensures",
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
# The same when an export has assignments, loops, early exits, prints or recursion.
STATEMENTS_CLAIM = dict(
    ENTRIES_CLAIM,
    meaning="the declarations of the certified functions in the source text of this receipt: "
    "its tokens spell them (printed), and their code in the file is what they compile to "
    "(functions). `say` in Say.lean is what they mean",
    ends="with `ends: proved` the run ends for every argument list (ends), with a value or "
    "with a failure code; with `ends: not claimed` this holds for each argument list for which "
    "the source run ends, and nothing is said about the others (exported). With `depth_limit: "
    "can be reached` it can also end with the failure for a call more than 256 deep. If a "
    "word for a bool is neither 0 nor 1 it ends with a trap",
    failures=CLAIM["failures"] + [
        "semaprax.runtime.v1 code 1 for call depth when the export reports "
        "`depth_limit: can be reached`"
    ],
    output="the bytes written to each stream are those of the source run (exported)",
    assumes=ENTRIES_CLAIM["assumes"] + statements.ASSUMED,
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
        and type(data["source"]) is str
        and type(data["graph"]) is dict
        and type(data["exports"]) is list
        and data["exports"]
        and type(data["module"]) is dict
        and type(data["module"].get("bytes")) is int,
        "receipt fields",
    )
    need(
        data["module"] == {"sha256": r.sha(raw), "bytes": len(raw)},
        "the receipt belongs to another module",
    )
    # Both proof plans index functions by identity. A duplicate must never
    # redirect a call or change a later function's index in the partial plan.
    nodes = data["graph"].get("nodes")
    need(type(nodes) is list, "receipt graph nodes")
    identities = set()
    for node in nodes:
        need(
            type(node) is dict
            and type(node.get("id")) is str
            and node["id"]
            and node["id"] not in identities,
            "receipt graph identity",
        )
        identities.add(node["id"])
    names, seen = [], set()
    for item in data["exports"]:
        need(
            type(item) is dict
            and item.keys() in ({"name", "status"}, {"name", "status", "reason"})
            and (item["status"] == "uncertified") == ("reason" in item)
            and item["status"] in ("claimed", "uncertified")
            and type(item["name"]) is str
            and item["name"] not in seen
            and ("reason" not in item or type(item["reason"]) is str and item["reason"]),
            "receipt export",
        )
        names.append(item["name"])
        seen.add(item["name"])
    need(
        names == [name for name, _ in exports(raw)],
        "the receipt lists other exports than the module has",
    )
    return data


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
    spelled = f"""
namespace StackCase0
open Kernel0 KernelStack
set_option maxRecDepth 8192
set_option maxHeartbeats 5000000
def labels : List Names := {r.array(map(r.names, nodes))}
def source : Bytes := {r.array(data["source"].encode())}
"""
    text = f"render {r.FUEL} {r.spelling(data['graph']['module'])} labels"
    chunk = f"""{spelled}theorem printed : {text} program = some source := by decide
#print axioms printed
end StackCase0
"""
    judge = f"""{spelled}def program : Prog := {r.array(map(r.function, program))}
#eval [{text} program == some source]
end StackCase0
"""
    return codec.case(0, program, main, raw).decode() + chunk, judge


class Lean:
    """The library as one compiled file, and proofs that import it."""

    def __init__(self, args, root, parts):
        self.args, self.work = args, Path(root)
        # Only the scalar library contains the mutual Eval block that needs ORDER.
        memory = next((p for p in (copy_export, read_only) if parts == p.PARTS), None)
        self.scalar = memory is None
        self.library = (
            b"\n".join(map(r.read, parts)) if memory is None
            else copy_export.library(parts, memory.IMPORTS)
        )
        version = r.run(self.work, args.lean, "--version").decode().strip()
        need(version.startswith("Lean (version 4.34.0,"), "unexpected Lean")
        self.version = version
        self.output = self.compile("Library", self.library)

    def run(self, tool, *arguments, timeout):
        """Run a tool of Lean that finds the library in the work directory."""
        paths = f"LEAN_PATH={self.work}", f"PATH={tool.parent}:/usr/bin:/bin"
        try:
            return r.run(
                self.work, "/usr/bin/env", *paths, tool, *arguments, timeout=timeout
            )
        except ValueError as exc:
            detail = str(exc).removeprefix("env")
            raise ValueError(tool.name + detail) from None

    def compile(self, name, content):
        path = self.work / f"{name}.lean"
        path.write_bytes(content)
        output = self.run(
            self.args.lean, "-j1", "-o", f"{name}.olean", path.name, timeout=420
        )
        need(r.read(path, 8 * r.LIMIT) == content, "proof drift")
        return output

    def judge(self, text):
        """What Lean computes for these questions, without a proof."""
        output = self.compile("Judge", f"import Library\n{text}".encode()).decode()
        need(
            re.fullmatch(r"(\[((true|false)(,\s+|(?=\])))*\]\n)*", output),
            "unexpected Lean output: " + output[:120],
        )
        return [word == "true" for word in re.findall("true|false", output)]

    def prove(self, chunk, general, theorems):
        content = f"import Library\n{chunk}".encode()
        if self.args.replay and self.scalar:
            content += ORDER
        output = self.compile("Certificate", content)
        if self.args.replay:
            # The kernel checks every declaration again, without the elaborator.
            self.run(self.args.replay, "--fresh", "Certificate", timeout=1800)
        found = codec.declarations(self.output + output)
        need(
            [name for name in found if name.startswith("StackCase")] == theorems
            and set(general) <= found.keys(),
            "proof inventory",
        )
        return dict(
            version=self.version,
            library=hashlib.sha256(self.library).hexdigest(),
            axioms=sorted({axiom for name in found for axiom in found[name]}),
            replayed=self.args.replay is not None,
        )


def certify(args, data, raw):
    """The rows, the claim and what Lean says. A function whose text the source model
    does not spell is outside the profile, and not a reason to refuse the file."""
    names = [name for name, _ in exports(raw)]
    for profile in (copy_export, read_only):
        candidate = profile.candidate(data, raw, names)
        if candidate:
            rows, judge, proof, claim_text = candidate
            with tempfile.TemporaryDirectory(dir=args.scratch) as root:
                tool = Lean(args, root, profile.PARTS)
                need(tool.judge(judge) == [True], "the file does not have the code of the source")
                checked = tool.prove(proof, profile.GENERAL, profile.CASES)
                return rows, claim_text, checked
    tools = {}

    def lean(extra=()):
        key = tuple(extra)
        if key not in tools:
            root = tempfile.TemporaryDirectory(dir=args.scratch)
            parts = [*PARTS, entries.PART, *key]
            tools[key] = root, Lean(args, root.name, parts)
        return tools[key][1]

    unread = set()
    try:
        candidate = floating.candidate(data, raw, names)
        if candidate:
            row, judge, proof, claim_text = candidate
            tool = lean(floating.PARTS)
            answers = tool.judge(judge)
            need(len(answers) == 2, "unexpected Lean output")
            if answers[0]:
                need(answers[1], "the file does not have the code of the source")
                checked = tool.prove(proof, [*codec.GENERAL, *floating.GENERAL], floating.CASES)
                return [row], claim_text, checked
        try:
            chunk, judge = claim(data, raw)
        except ValueError:
            pass
        else:
            if lean().judge(judge) == [True]:
                proved = lean().prove(chunk, codec.GENERAL, CASE)
                return (
                    [dict(name=ENTRY, status="certified", ends="proved")],
                    CLAIM,
                    proved,
                )
        while True:
            # Not the whole file. Its exports can still be certified one by one.
            try:
                plan = entries.plan(data, raw, exports(raw), unread)
            except ValueError as exc:
                rows = [
                    dict(name=name, status="uncertified", reason=str(exc))
                    for name in names
                ]
                return rows, None, None
            if not plan.chunk:
                return plan.rows, None, None
            tool = lean(statements.PARTS if plan.wide else ())
            answers = tool.judge(plan.judge)
            need(len(answers) == len(plan.asked), "unexpected Lean output")
            new = {ask for ask, fine in zip(plan.asked, answers) if not fine}
            unread |= new - {entries.CODE}
            if new <= {entries.CODE}:
                need(not new, "the file does not have the code of the source")
                break
        general = [*codec.GENERAL, entries.THEOREM]
        general += statements.THEOREMS if plan.wide else []
        proved = tool.prove(plan.chunk, general, plan.theorems)
        return plan.rows, STATEMENTS_CLAIM if plan.wide else ENTRIES_CLAIM, proved
    finally:
        for root, _ in tools.values():
            root.cleanup()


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
    data = receipt(r.read(args.receipt, 8 * r.LIMIT), raw)
    if args.source:
        need(
            r.read(args.source) == data["source"].encode(),
            "the receipt has another source than --source; "
            "compare the canonical text that `semaprax fmt` writes",
        )
    rows, stated, lean = certify(args, data, raw)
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
