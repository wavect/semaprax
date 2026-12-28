"""Check single programs with statements: loops, early exits and prints.

Lean compares the source text, the results and streams of both sides and the bytes
of the module. Node runs the package. This theorem is about one file at a time. Lean
also computes the module from the program, including selected self-tail loops.
When it is the one of the certified build, a theorem about every such program applies.
A plain build omits the overflow checks that cannot fail, so that its module can differ.
"""

import argparse
from graphlib import CycleError, TopologicalSorter
import json
from pathlib import Path
import re
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
import artifacts  # noqa: E402
from core import trace  # noqa: E402
from reify import EFFECTS, reify  # noqa: E402
import replay as scalar  # noqa: E402
from replay import array, need, observation, read, run, sha, spelling, term  # noqa: E402

SCALAR = "Eval Bindings Source Lower Check Encoding Module Execute Render Agreement"
CORE = (
    "Wire Numeric Inline Machine Depth Decode Raw Fuel Joint Relation Blocks Layout "
    "Compose Primitives Scope BlockRuns Call Simulation"
)
PARTS = [
    HERE.parents[1] / "kernel0-lean/Kernel0.lean",
    HERE.parents[1] / "wasm-arithmetic/Host.lean",
    *(HERE.parent / (n + ".lean") for n in SCALAR.split()),
    *(HERE.parent / "core" / (n + ".lean") for n in CORE.split()),
    *(HERE / (n + ".lean") for n in "Say Page Heard Speak Follow Every".split()),
]
STATEMENTS = set(
    "done close leave give fork bind act set print when loop count".split()
)
TAILS = ("ite", "letIn", "and", "or")
COMMON = "PrintCommon"
SCRIPT = HERE / "run.mjs"
CASES = "pieces streams nested fault broken twice loops exits returns tail step".split()
# `semaprax.js` of a package with these two imports, with `@` for the module digest.
RUNTIME_SHA256 = "522c585dd1b8dc040088e9d1967c0bfc28c92d4118952afed27b2d5c2dd1e4c1"
# Each turn of a loop takes one, and so does each nested construct.
FUEL = 4096
THEOREMS = [
    "KernelStack.quiet_eval",
    "KernelStack.say_more",
    "CoreBytes.perform_more",
    "CoreBytes.perform_reset",
    "CoreBytes.hear",
    "Bridge.Speak.image_says",
    "Bridge.Speak.image_settles",
    "Bridge.Speak.every_program",
    "Bridge.Speak.every_finite",
    "Bridge.Speak.every_ending",
]
# The theorem, the statement, whether calls have ranks, and whether there can be
# assignments, loops and early exits.
GENERAL = {
    "every": ("every_program", "Same program {} {}", "true", "false"),
    "finite": ("every_finite", "SameOrDeep program {} {}", "false", "false"),
    "ending": ("every_ending", "SameWhenDone program {} true {}", "true", "true"),
    "deep": ("every_ending", "SameWhenDone program {} false {}", "false", "true"),
}
DAMAGED = "altered countless drift".split()


def message(m):
    if m[0] == "text":
        return f"(.text {array(m[1])})"
    if m[0] == "number":
        return f"(.number {term(m[1])})"
    if m[0] == "join":
        return f"(.join {message(m[1])} {message(m[2])})"
    parts = (
        f".inl {array(p)}" if kind == "text" else f".inr {term(p)}" for kind, p in m[1]
    )
    return f"(.format {array(parts)})"


def talk(t):
    if t[0] == "print":
        flags = " ".join(str(flag).lower() for flag in t[1:3])
        return f"(.print {flags} {message(t[3])} {talk(t[4])})"
    if t[0] == "leave":
        return f"(.leave {str(t[1]).lower()})"
    if t[0] == "set":
        return f"(.set {t[1]} {term(t[2])} {talk(t[3])})"
    # The first parts are expressions and the others are statements.
    expressions = {"close": 0, "count": 2}.get(t[0], 1)
    parts = [term(x) for x in t[1 : expressions + 1]]
    parts += [talk(x) for x in t[expressions + 1 :]]
    return f"(.{' '.join([t[0], *parts])})"


def straight(t):
    """Whether a body has no assignment, loop or early exit."""
    if t[0] in ("set", "loop", "count", "leave", "give"):
        return False
    return all(straight(x) for x in t[2:] if type(x) is tuple and x[0] in STATEMENTS)


def callees(tree, restart=None):
    """Calls that consume depth, including arguments to a restart and all guards.

    Mirror codec/statements.py:nested without importing that client of this module.
    Only a call ending this function can restart it.
    """
    if type(tree) not in (tuple, list):
        return set()
    kind = tree[0] if tree and type(tree[0]) is str else ""
    found = {tree[1]} if kind == "call" and tree[1] != restart else set()
    if restart is None:
        return found.union(*map(callees, tree))
    ends = {"ite": (2, 3), "and": (2,), "or": (2,), "done": (1,), "give": (1,)}
    for at, x in enumerate(tree):
        block = type(x) is tuple and x and x[0] in STATEMENTS
        last = at in ends.get(kind, ()) or kind in STATEMENTS and block
        found |= callees(x, restart if last else None)
    return found


def ends_in(tree, index):
    """Whether the end of a body or a `return` in it can be a call of this function."""
    if tree[0] == "call":
        return tree[1] == index
    if tree[0] in ("done", "give") + TAILS:
        return any(ends_in(x, index) for x in tree[-2 if tree[0] == "ite" else -1 :])
    return any(
        ends_in(x, index)
        for x in tree[1:]
        if tree[0] in STATEMENTS and type(x) is tuple and x and x[0] in STATEMENTS
    )


def restarts(program, nodes):
    """Select candidate loops on the checked scalar projection in graph order.
    Lean still requires the resulting image to match the actual module.
    """
    need([fn["id"] for fn in program] == [node["id"] for node in nodes], "function order")
    return [
        i for i, (fn, node) in enumerate(zip(program, nodes))
        if not node["effects"] and not fn["ensures"] and ends_in(fn["body"], i)
    ]


def general(program, tails=()):
    """Use the ending theorem for restarts, retaining all other recursion."""
    narrow = not tails and all(straight(f["body"]) for f in program)
    calls = {
        i: callees(f["body"], i if i in tails else None)
        | callees([*f["requires"], *f["ensures"]])
        for i, f in enumerate(program)
    }
    try:
        list(TopologicalSorter(calls).static_order())
        return "every" if narrow else "ending"
    except CycleError:
        return "finite" if narrow else "deep"


def loop_offset(raw):
    """First function's loop immediately after depth admission in tail.spx."""
    module = artifacts.Reader(raw)
    need(module.take(8) == b"\0asm\x01\0\0\0", "Wasm header")
    while module.byte() != 10:
        module.vector()
    size = module.integer()
    start = module.pos
    code = artifacts.Reader(module.take(size))
    need(code.integer() == 4, "three functions and one wrapper")
    size = code.integer()
    start += code.pos
    body = artifacts.Reader(code.take(size))
    for _ in range(body.integer()):
        body.integer()
        body.byte()
    enter = bytes.fromhex("23 00 41 01 6a 24 00 23 00 41 80 02 4b 04 40 41 12 10 06 00 0b")
    need(body.take(len(enter)) == enter, "depth admission")
    offset = start + body.pos
    need(body.take(2) == b"\x03\x40", "self-tail loop")
    return offset


def function(fn):
    # Only the body differs from the functions of the other certifier.
    ty = {"i64": ".int", "bool": ".bool"}
    clauses = [array(map(term, fn[k])) for k in ("requires", "ensures")]
    params = array(ty[t] for t in fn["params"])
    return "⟨" + ",".join([params, ty[fn["ret"]], talk(fn["body"]), *clauses]) + "⟩"


def effects(items):
    need(set(items) <= EFFECTS, "effects")
    return array(map(spelling, items))


def label(fn):
    names = [spelling(fn["id"]), spelling(fn["name"]), effects(fn["effects"])]
    return "⟨" + ",".join(names) + "⟩"


def observe(node, work, module):
    raw = read(module)
    runtime = read(module.with_name("semaprax.js"))
    if b"spx_print_literal_v1" in raw:
        digest = sha(raw).encode()
        need(
            runtime.count(digest) == 1
            and sha(runtime.replace(digest, b"@")) == RUNTIME_SHA256,
            "emitted runtime drift",
        )
    else:
        need(artifacts.runtime_bytes(module, raw) == runtime, "emitted runtime drift")
    with tempfile.TemporaryDirectory(dir=work) as scratch:
        directory = Path(scratch)
        for name, data in {
            "app.wasm": raw,
            "exposed.wasm": trace.with_depth(raw),
            "semaprax.mjs": runtime,
            SCRIPT.name: SCRIPT.read_bytes(),
        }.items():
            (directory / name).write_bytes(data)
        row = json.loads(run(directory, node, SCRIPT.name))
    artifacts.outcome(json.dumps(row["outcome"], separators=(",", ":")).encode())
    for event in row["events"]:
        event[1] = [trace.signed(arg) for arg in event[1]]
        if event[2] is not None:
            event[2] = trace.signed(event[2])
    return row


def result(row):
    out = row["outcome"]
    if "value" in out:
        return f".ok (.i ({int(out['value'])}))"
    status = out["status"]
    kind = {
        "semaprax.arithmetic.v1": "arithmetic",
        "semaprax.contract.v1": "contract",
    }.get(status["domain_id"])
    need(kind, "outside the fault model")
    return f".error (.{kind} {int(status['code'])})"


def literal(raw, events):
    """The offsets of the word and of the count of the first literal print."""
    word, count = next(args for slot, args, _ in events if slot == 7)
    code = b"\x42" + artifacts.leb(word, True) + bytes([0x41, count, 0x10, 7])
    need(raw.count(code) == 1, "one literal print")
    start = raw.index(code) + 1
    return start, start + len(code) - 4


def module_def(name, raw, row):
    return f"""
def {name} : CoreBytes.Bytes := {array(raw)}
def {name}Report : Observation := {observation(row)}"""


def damaged(raw, row, spelled):
    """That the claims are not empty: three changes that Lean has to notice."""
    word, count = literal(raw, row["events"])
    return f"""{module_def("file", raw, row)}
-- Another character in a literal changes what the module writes.
theorem altered : (performFile (file.set {word} {raw[word] ^ 1}) {FUEL} 0).map (heard ·.events) ≠
    some (heard fileReport.events) := by decide +kernel
theorem countless : (performFile (file.set {count} 0) {FUEL} 0).isNone = true := by decide +kernel
theorem drift : {spelled} (source ++ [59]) = false := by decide +kernel
#print axioms altered
#print axioms countless
#print axioms drift
"""


def proof(i, program, main, source, graph, builds, damage, unrun, judge):
    """The files for Lean, and the theorems of each. A process for each module
    keeps the memory of a long run bounded."""
    nodes = [f for f in graph["nodes"] if f["kind"] == "function"]
    labels = array(map(label, nodes))
    tails = restarts(program, nodes)
    kind = general(program, tails)
    module, permits = spelling(graph["module"]), effects(graph["permits"])
    row = builds[0][1]
    spelled = f"spells {FUEL} {module} {permits} labels program"
    kernel = all(straight(f["body"]) for f in program)
    output = f"⟨{array(row['stdout'])},{array(row['stderr'])}⟩"
    start = f"""import {COMMON}
namespace PrintCase{i}
open Kernel0 KernelStack CoreBytes
set_option maxRecDepth 8192
set_option maxHeartbeats 5000000
def program : List TalkFun := {array(map(function, program))}
def labels : List Label := {labels}
def source : CoreBytes.Bytes := {array(source)}
"""
    end = f"\nend PrintCase{i}\n"

    def heard(name, raw, row):
        return f"""{module_def("file", raw, row)}
def answered : Result := {result(row)}
def output : Output := {output}
def written : Written := match say program {FUEL} [] (.call {main} []) with
  | some (_, w) => w
  | none => []
theorem {name} : Heard program {main} {FUEL} {module} {permits} labels source file answered output :=
  hear (by decide +kernel : {spelled} source = true) (by decide)
    (by decide +kernel : say program {FUEL} [] (.call {main} []) = some (answered, written))
    (by decide +kernel : performFile file {FUEL} 0 = some fileReport)
    (by decide +kernel) (by decide +kernel) (by decide +kernel) (by decide +kernel)
#print axioms {name}
"""

    checks = f"""
-- Whether the program without its output is one of Kernel-0.
theorem kernel : (quiet program).isSome = {str(kernel).lower()} := by decide +kernel
#print axioms kernel
{damaged(*builds[0], spelled) if damage else ""}"""
    files = []
    if not unrun:
        files = [
            (heard("certified", *builds[0]), ["certified"]),
            (heard("plainCertified", *builds[1]), ["plainCertified"]),
            (checks, ["kernel", *DAMAGED * damage]),
        ]
    # These fixtures require the plain image too. Other programs may
    # still have optimizations outside the simulation.
    fixture = graph["module"]
    if fixture not in ("step", "tail", "quotients", "neutral") or source != read(
        HERE / "cases" / (fixture + ".spx")
    ):
        fixture = None
    if fixture == "step":
        need(kind == "ending", "guarded loop needs the ending theorem")
        need(
            row["outcome"] == {"value": "0"} and not row["stderr"]
            and bytes(row["stdout"]) == b"items: 9223372036854775806\n2\n3\n4\n",
            "guarded loop result or output",
        )
    if fixture == "tail":
        need(kind == "ending" and tails == [0, 1], "expected two ranked restarts")
        need(
            row["outcome"] == {"value": "45150"} and not row["stderr"]
            and bytes(row["stdout"]) == b"21\n",
            "self-tail result or output",
        )
    files.append(image(kind, main, builds, damage, spelled, start, judge, tails, fixture))
    return [
        ((start + text + end).encode(), [f"PrintCase{i}.{n}" for n in names])
        for text, names in files
    ]


def image(kind, main, builds, damage, spelled, start, judge, tails, fixture):
    """That the modules are the ones that Lean computes from the program. For the
    plain one Lean says whether it is, and proves what it says."""
    (raw, row), (plain, _) = builds
    extra = " " + array(tails) if tails else ""
    theorem, statement, ranked, wide = GENERAL[kind]
    text = f"""
open Bridge.Speak
def file : CoreBytes.Bytes := {array(raw)}
def plain : CoreBytes.Bytes := {array(plain)}
"""
    is_plain = f"isImage program {main} true {ranked} plain {wide}{extra}"
    names = [kind, "plain" + kind.title(), "text"]
    text += f"""theorem {kind} : {statement.format(main, "file")} :=
  {theorem} (by decide +kernel : isImage program {main} false {ranked} file {wide}{extra} = true)
"""
    if judge(f"{start}{text}#eval {is_plain}\n"):
        text += f"""theorem {names[1]} : {statement.format(main, "plain")} :=
  {theorem} (by decide +kernel : {is_plain} = true)
"""
    else:
        need(not fixture, "plain build did not match the fixture image")
        names[1] = "plainDiffers"
        text += f"""theorem plainDiffers : {is_plain} = false := by decide +kernel
"""
    text += f"theorem text : {spelled} source = true := by decide +kernel\n"
    if fixture == "step":
        # show has two parameters and a result local, then its counter at 3.
        # local.get 3, i64.const 1, i64.add, local.set 3. Change only add to sub.
        sequence = bytes.fromhex("20 03 42 01 7c 21 03")
        need(plain.count(sequence) == 1, "expected one guarded plain step")
        opcode = plain.index(sequence) + 4
        names.append("alteredStep")
        text += f"""
theorem alteredStep : isImage program {main} true {ranked} (plain.set {opcode} 125) {wide} = false := by
  decide +kernel
"""
    if fixture == "tail":
        for file, inline, module, prefix in (
            ("file", "false", raw, "certified"), ("plain", "true", plain, "plain")
        ):
            # Replace loop with block only in the proof input. Never run the mutation.
            offset = loop_offset(module)
            names.extend([prefix + "NoTails", prefix + "AlteredLoop"])
            text += f"""
theorem {prefix}NoTails : isImage program {main} {inline} true {file} true = false := by
  decide +kernel
theorem {prefix}AlteredLoop :
    isImage program {main} {inline} true ({file}.set {offset} 2) true{extra} = false := by
  decide +kernel
"""
    if fixture in ("quotients", "neutral"):
        need(kind == "every", "expected a ranked straight-line fixture")
        # Match local.get 0, i64.const k and the plain operation only.
        # The final operation follows a checked division and has a different prefix.
        changes = (
            ("swappedDivision", 2, 0x7F, 0x81),
            ("swappedRemainder", 3, 0x81, 0x7F),
        ) if fixture == "quotients" else (
            ("changedAddition", 0, 0x7C, 0x7E),
            ("changedSubtraction", 0, 0x7D, 0x7E),
        )
        for name, constant, opcode, other in changes:
            pattern = bytes([0x20, 0, 0x42, constant, opcode])
            need(plain.count(pattern) == 1, "expected a unique raw operation")
            at = plain.index(pattern) + len(pattern) - 1
            names.append(name)
            text += f"""
theorem {name} : isImage program {main} true true (plain.set {at} {other}) = false := by
  decide +kernel
"""
    if damage and any(event[0] == 7 for event in row["events"]):
        word, _ = literal(raw, row["events"])
        names.append("another")
        text += f"""
theorem another : isImage program {main} false {ranked} (file.set {word} {raw[word] ^ 1}) {wide}{extra} = false := by
  decide +kernel
"""
    return text + "".join(f"#print axioms {name}\n" for name in names), names


def build(args, root, i, source):
    work = root / str(i)
    work.mkdir()
    path = work / "case.spx"
    path.write_bytes(source)
    graph = json.loads(
        run(work, args.compiler, "graph", path.name),
        object_pairs_hook=scalar.unique,
    )
    program = reify(graph, statements=True)
    main = [f["id"] for f in program].index(graph["entrypoint"])
    builds = []
    for out, extra in (("web", ["--certify"]), ("plain", [])):
        target = ("--target", "wasm", *extra, "-o", out)
        run(work, args.compiler, "build", path.name, *target)
        module = work / out / "app.wasm"
        builds.append((read(module), observe(args.node, work, module)))
    (raw, row), (plain, plain_row) = builds
    need(
        all(row[k] == plain_row[k] for k in ("outcome", "stdout", "stderr")),
        "plain and certified builds disagree",
    )

    def judge(content):
        output = lean_output(args.lean, root, f"Judge{i}", content.encode())
        need(output in ("true\n", "false\n"), "unexpected Lean output: " + output[:120])
        return output == "true\n"

    files = proof(
        i, program, main, source, graph, builds, not args.source, args.unrun, judge
    )
    need(read(path) == source, "build drift")
    return files, dict(source=sha(source), module=sha(raw), plain=sha(plain), **row)


def lean_output(lean, work, name, content, *options):
    """Run Lean on one file."""
    (work / f"{name}.lean").write_bytes(content)
    p = subprocess.run(
        [lean, "-j1", *options, f"{name}.lean"],
        cwd=work,
        stdin=subprocess.DEVNULL,
        capture_output=True,
        timeout=420,
        env=dict(HOME=str(work), PATH="/usr/bin:/bin", LC_ALL="C", LEAN_PATH=str(work)),
    )
    output = p.stdout.decode()
    if p.returncode or p.stderr:
        i = max(output.find("error") - 60, 0)
        raise ValueError(f"Lean refused {name}: {output[i : i + 600]!r}")
    return output


def check(lean, work, name, content, wanted, *options):
    """Run Lean on one file and return the axioms of its theorems."""
    output = lean_output(lean, work, name, content, *options)
    inventory = {}
    for line in output.splitlines():
        m = re.fullmatch(
            r"'([.\w]+)' (?:does not depend on any axioms|depends on axioms: \[([^\]]+)\])",
            line,
        )
        need(m and m[1] not in inventory, "unexpected Lean output: " + line[:120])
        axioms = m[2].split(", ") if m[2] else []
        need(
            set(axioms) <= {"propext", "Classical.choice", "Quot.sound"},
            "unapproved axiom",
        )
        inventory[m[1]] = axioms
    need([k for k in inventory if k in wanted] == wanted, "proof inventory")
    return inventory


def replay(args):
    tools = [args.compiler, args.lean, args.node]
    need(
        all(f.is_absolute() and f.is_file() for f in tools)
        and args.scratch.is_absolute()
        and args.scratch.is_dir(),
        "absolute tools and scratch",
    )
    sources = args.source or [HERE / "cases" / (name + ".spx") for name in CASES]
    common = b"\n".join(map(read, PARTS))
    rows = []
    with tempfile.TemporaryDirectory(dir=args.scratch) as root:
        work = Path(root)
        shared = check(
            args.lean, work, COMMON, common, THEOREMS, "-o", f"{COMMON}.olean"
        )
        for i, path in enumerate(sources):
            files, row = build(args, work, i, read(path, 65536))
            axioms = {}
            for k, (content, wanted) in enumerate(files):
                axioms |= check(args.lean, work, f"Print{i}_{k}", content, wanted)
            rows.append(dict(row, axioms=axioms))
    evidence = dict(
        schema="semaprax.kernel-print.v1",
        runtime=RUNTIME_SHA256,
        axioms=shared,
        cases=rows,
    )
    return (json.dumps(evidence, sort_keys=True, separators=(",", ":")) + "\n").encode()


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "lean", "node", "scratch"):
        parser.add_argument("--" + name, type=Path, required=True)
    parser.add_argument("--source", type=Path, action="append")
    parser.add_argument(
        "--unrun",
        action="store_true",
        help="apply only the theorems about every program, without a run in Lean",
    )
    try:
        sys.stdout.buffer.write(replay(parser.parse_args()))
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
