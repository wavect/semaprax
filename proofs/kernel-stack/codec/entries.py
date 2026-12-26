"""Plan the proof for the exports of a module that has other functions as well.

The graph, the source text and the module are only hints here. This script picks the
functions and explains why the others stay out. Lean then checks every pick, so a
wrong one is refused.
"""

from collections import namedtuple
import re

import codec_replay as codec
import reify as kernel
import statements

r, need = codec.r, codec.need
PART = codec.HERE / "Entries.lean"
THEOREM = "Bridge.Entries.computes"
ENTRY = "semaprax_main"
PREFIX = "spx_scalar_"
SECTIONS = [1, 2, 3, 6, 7, 10]


def imports(names, types):
    return bytes([len(names)]) + b"".join(
        b"\x03env" + bytes([len(name) + 4]) + b"spx_" + name + bytes([0, ty])
        for name, ty in zip(names, types, strict=True)
    )


# With prints the module has two more.
IMPORTS = {
    imports(r.artifacts.IMPORTS, (0, 0, 0, 0, 0, 1, 2)): 7,
    imports((*r.artifacts.IMPORTS, *statements.PRINTS), (0, 0, 0, 0, 0, 1, 2, 3, 3)): 9,
}
HOST = dict(add="spx_add", sub="spx_sub", mul="spx_mul", div="spx_div", mod="spx_rem")
WORD = re.compile(r"[A-Za-z][A-Za-z0-9_]*")
RESERVED = set(
    re.findall(
        r'"(\w+)"',
        re.search(
            r"reserved : List String :=(.*?)\]",
            (codec.STACK / "Render.lean").read_text(),
            re.DOTALL,
        )[1],
    )
)
# What the theorem needs from the functions that it says nothing about.
REST = dict(
    proved=[
        "a certified function calls certified functions and the listed host functions only, "
        "also in a branch that is not taken (functions)",
        "the file has no start function, memory, table, element, data or custom section, "
        "and its one global is the call depth (functions)",
        "the wrapper of each certified export resets the call depth, so nothing that an "
        "earlier call left behind changes the result (exported)",
    ],
    assumed=[
        "the engine accepts the file: the types inside other functions are not checked",
        "a host function does not call an export of the module before it returns",
    ],
)


# `asked` are the functions of the questions in `judge`, whether the text spells them,
# or `CODE`, whether the file has the code of a group.
CODE = None
Plan = namedtuple("Plan", "rows chunk theorems wide judge asked")


def layout(raw, declared):
    """The number of imports, or why the file has another layout."""
    reader = r.artifacts.Reader(raw)
    need(reader.take(8) == b"\0asm\1\0\0\0", "Wasm header")
    sections = []
    while reader.pos < len(raw):
        sections.append((reader.byte(), reader.vector()))
    need(
        [tag for tag, _ in sections] == SECTIONS,
        "the module has a memory, a table, a start function or data",
    )
    parts = dict(sections)
    need(
        parts[2] in IMPORTS and parts[6] == bytes.fromhex("01 7f 01 41 00 0b"),
        "the module has other imports or globals",
    )
    need(
        r.artifacts.Reader(parts[3]).integer() == declared,
        "the module has other functions than the source",
    )
    return IMPORTS[parts[2]]


def frames(raw):
    """How many of the 256 nested calls each function counts for, from its first
    instructions. The model has one, and Lean refuses the code of another number."""
    reader, found = r.artifacts.Reader(raw), []
    reader.take(8)
    while reader.byte() != 10:
        reader.vector()
    code = r.artifacts.Reader(reader.vector())
    for _ in range(code.integer()):
        body = r.artifacts.Reader(code.vector())
        for _ in range(body.integer()):
            body.integer()
            body.byte()
        # `global.get 0; i32.const N`
        guarded = body.take(3) == b"\x23\0\x41"
        found.append(body.integer(signed=True) if guarded else 1)
    return found


def nested(term, chain):
    """Whether a binding is outside the first statements of a body."""
    if term[0] == "letIn" and chain:
        return nested(term[1], False) or nested(term[2], True)
    return term[0] == "letIn" or any(
        nested(child, False)
        for part in term[1:]
        for child in (part if type(part) is list else [part])
        if type(child) is tuple
    )


def spelled(node, fn):
    """The forms of a declaration that `Render.lean` can write."""
    bindings = [p["name"] for p in node["params"]]
    bindings += [s["binding"]["name"] for s in node["body"]["statements"]]
    words = [node["name"], *bindings]
    if node["identity_origin"] == "explicit":
        words += node["id"].split(".")
    need(
        all(WORD.fullmatch(w) and w not in RESERVED for w in words)
        and len(set(bindings)) == len(bindings),
        "has a name that the source model does not have",
    )
    need(
        not nested(fn["body"], True)
        and not any(nested(q, False) for q in fn["requires"] + fn["ensures"]),
        "has a `let` inside an expression",
    )


def declaration(source, node, comments=False):
    """Where the source text declares this function."""
    head = f"fn {node['name']}(".encode()
    if node["identity_origin"] == "explicit":
        head = f'@id("{node["id"]}")\n'.encode() + head
    starts = [
        m.start() for m in re.finditer(rb"^" + re.escape(head), source, re.MULTILINE)
    ]
    need(len(starts) == 1, "is not declared once in the source text")
    end = source.find(b"\n}\n", starts[0])
    need(end >= 0, "has no end in the source text")
    need(comments or b"//" not in source[starts[0] : end], "has a comment inside")
    return starts[0], end + 3


def functions(graph, source, wide=False, unread=frozenset(), counts=()):
    """Each function of the source in the order of the module: the term, its place
    in the text and the rank, or the reason why it is outside the profile. With `wide`
    it can have the forms of statements.py, and it has no rank if it calls itself."""
    nodes = [
        n
        for n in graph["nodes"]
        if n["kind"] == "function" and n["identity_origin"] != "compiler_owned"
    ]
    entry, module = graph["entrypoint"], graph["module"]
    found, reasons, signatures = {}, {}, {}

    def attempt(i, step, words="{}"):
        try:
            step(nodes[i])
        except ValueError as exc:
            reasons[i] = words.format(exc)
        except (KeyError, TypeError, IndexError, RecursionError):
            reasons[i] = "is outside the profile"

    def head(node):
        i = len(signatures)
        signatures[node["id"]] = (i, *kernel.signature(node, entry, module, wide))

    for i, units in enumerate(counts[: len(nodes)]):
        if units != 1:
            reasons[i] = f"has a large frame and counts as {units} nested calls"
    for i in range(len(nodes)):
        before = len(signatures)
        attempt(i, head, "is outside the profile ({})")
        if len(signatures) == before:
            signatures[nodes[i]["id"]] = (i, None, None)

    def body(node):
        fn = kernel.body(node, signatures, {"i64", "bool"}, wide)
        found[signatures[node["id"]][0]] = fn

    def text(node):
        fn = found[signatures[node["id"]][0]]
        if wide:
            statements.spelled(node, fn)
            for word in [node["name"], *statements.names(node)]:
                need(
                    WORD.fullmatch(word) and word not in RESERVED,
                    f"has the name `{word}`, which the source model does not have",
                )
        else:
            spelled(node, fn)
        fn["place"] = declaration(source, node, wide)
        need(
            (wide, node["id"]) not in unread,
            "has another source text than the model gives to it",
        )

    for i, node in enumerate(nodes):
        if i in reasons:
            continue
        for callee in node["calls"]:
            j = signatures.get(callee, (None,))[0]
            if j in reasons and j < len(nodes) and signatures[callee][1] is None:
                reasons[i] = f"calls `{callee}`, which {reasons[j]}"
                break
        else:
            attempt(i, body, "is outside the profile ({})")
        if i not in reasons:
            attempt(i, text)
            if i in reasons:
                found.pop(i)
    for i, fn in found.items():
        fn["again"] = wide and statements.restarts(nodes[i], fn, i)
        fn["calls"] = calls(fn)
        if fn["again"]:
            # That call is a jump and goes no deeper.
            clauses = set().union(*map(statements.words.callees, fn["requires"]))
            fn["calls"] = statements.nested(fn["body"], i) | clauses
    # Only a function whose callees are all in the profile stays.
    for i in list(found):
        for j in sorted(closure(found, i, strict=True)):
            if i not in reasons and j in reasons:
                reasons[i] = f"calls `{nodes[j]['id']}`, which {reasons[j]}"
    found = {i: fn for i, fn in found.items() if i not in reasons}
    ranks, waiting = {}, set(found)
    while True:
        ready = {
            i: max((1 + ranks[j] for j in found[i]["calls"]), default=0)
            for i in waiting
            if found[i]["calls"] <= ranks.keys()
        }
        if not ready:
            break
        ranks |= ready
        waiting -= ready.keys()
    for i, fn in found.items():
        fn["rank"] = ranks.get(i, 0)
        # Calls can form a cycle, or nest too deeply for another reason.
        fn["deep"] = i in waiting or ranks[i] >= 256
        if fn["deep"] and not wide:
            cycle = [
                j for j in closure(found, i) if j in closure(found, j, strict=True)
            ]
            reasons[i] = (
                "is recursive"
                if i in cycle
                else f"calls `{nodes[min(cycle)]['id']}`, which is recursive"
                if cycle
                else "has a call chain above 255"
            )
    return nodes, found, reasons


def calls(fn):
    return statements.words.callees([fn["body"], *fn["requires"], *fn["ensures"]])


def closure(found, i, strict=False):
    """The functions that `i` calls, directly or not, and itself unless `strict`."""
    seen, pending = set() if strict else {i}, [i]
    while pending:
        j = pending.pop()
        if j in found:
            new = calls(found[j]) - seen
            seen |= new
            pending += new
    return seen


def plan(data, raw, exports, unread=frozenset()):
    """A row for each export, and the proof for the certified ones: the text, its
    theorems, and whether it needs `Statements.lean`."""
    graph, source = data["graph"], data["source"].encode()
    try:
        need(type(graph) is dict, "the graph is malformed")
        r.spelling(graph["module"])
        counts = frames(raw)
        nodes, found, reasons = functions(graph, source, False, unread, counts)
        _, wide, others = functions(graph, source, True, unread, counts)
        prints = layout(raw, len(nodes) + len(exports)) != 7
        line = b"module " + graph["module"].encode() + b";\n"
        starts = [
            m.start()
            for m in re.finditer(rb"^" + re.escape(line), source, re.MULTILINE)
        ]
        need(len(starts) == 1, "the source has no single module line")
    except (KeyError, TypeError, AttributeError) as exc:
        raise ValueError("the graph is malformed") from exc
    ids = {n["id"]: i for i, n in enumerate(nodes)}
    # The first group has the theorem of this file, the others that of statements.py.
    rows, groups = [], {}
    for name, kind in exports:
        stable = None
        if name == ENTRY:
            stable = graph["entrypoint"]
        elif re.fullmatch(PREFIX + "([0-9a-f]{2})+", name):
            stable = bytes.fromhex(name[len(PREFIX) :]).decode("utf-8", "replace")
        i = ids.get(stable)
        reason = None
        if kind != "function" or i is None:
            reason = "the export is no function of the source"
        elif i in found and i not in reasons and not prints:
            group, ends, deep, table = 0, True, False, found
        elif i not in others:
            table, reached = wide, closure(wide, i)
            deep = any(wide[j]["deep"] for j in reached)
            ends = not deep and not any(
                wide[j]["again"] or not statements.steady(wide[j]["body"])
                for j in reached
            )
            group = 1 if ends else 3 if deep else 2
        else:
            reason = f"`{stable}` {others[i]}"
        if reason:
            rows.append(dict(name=name, status="uncertified", reason=reason))
            continue
        groups.setdefault(group, []).append((name, i))
        reached = closure(table, i)
        rows.append(
            dict(
                name=name,
                status="certified",
                function=stable,
                ends="proved" if ends else "not claimed",
                depth_limit="can be reached" if deep else "not reached",
                calls=[nodes[j]["id"] for j in sorted(closure(table, i, strict=True))],
                host=statements.host(table[j] for j in reached),
            )
        )
    wides = bool(groups.keys() - {0})
    text = judge = statements.shared(raw, source) if wides else ""
    theorems, asked = [], []
    for group, picked in sorted(groups.items()):
        table = found if group == 0 else wide
        members = sorted(set().union(*(closure(table, i) for _, i in picked)))
        place = source, starts[0], len(line), graph["module"], nodes, table
        if group == 0:
            part, names, ask = proof(raw, *place, members, picked)
        else:
            ends, deep = group == 1, group == 3
            part, names, ask = statements.proof(
                group, *place, members, picked, ends, deep
            )
        text += part
        judge += ask
        theorems += names
        asked += [(group != 0, nodes[i]["id"]) for i in members]
        asked += [CODE] if group else []
    return Plan(rows, text if groups else "", theorems, wides, judge, asked)


def proof(raw, source, start, line, module, nodes, found, members, picked):
    dummy = dict(params=[], ret="i64", body=("i", 0), requires=[], ensures=[])
    program = [found[i] if i in members else dummy for i in range(len(nodes))]
    names = [
        r.names(n) if i in members else '⟨"","",[],[]⟩' for i, n in enumerate(nodes)
    ]
    ranks = [found[i]["rank"] if i in members else 0 for i in range(len(nodes))]
    pieces, at = [], start + line
    for (first, last), i in sorted((found[i]["place"], i) for i in members):
        need(at <= first, "overlapping declarations")
        pieces += [f".other {r.array(source[at:first])}", f".declared {i}"]
        at = last
    pieces.append(f".other {r.array(source[at:])}")
    theorems = ["functions", "printed"]
    given = f"""
namespace StackCase0
open Kernel0 KernelStack
set_option maxRecDepth 8192
set_option maxHeartbeats 5000000
def program : Prog := {r.array(map(r.function, program))}
def labels : List Names := {r.array(names)}
"""
    # Include the surrounding bytes in each preliminary judgment. A
    # declaration by itself can spell a function inside another string.
    asks = []
    for i in members:
        first, last = found[i]["place"]
        asks.append(
            f"excerpt {r.FUEL} {r.spelling(module)} labels program (source.take {start}) "
            f"[.other ((source.take {first}).drop {start + line}), .declared {i}, "
            f".other (source.drop {last})] == some source"
        )
    judge = f"""{given}def source : Bytes := {r.array(source)}
#eval {r.array(asks)}
end StackCase0
"""
    chunk = f"""{given}def file : Bytes := {r.array(raw)}
def source : Bytes := {r.array(source)}
def ranks : List Nat := {ranks}
def pieces : List Piece := {r.array(pieces)}
theorem functions : Bridge.Entries.certifies file {r.FUEL} program (certified pieces) = true := by
  decide
theorem printed : excerpt {r.FUEL} {r.spelling(module)} labels program
    {r.array(source[:start])} pieces = some source := by decide
#print axioms functions
#print axioms printed
"""
    for i, (name, j) in enumerate(picked):
        theorems.append(f"exported{i}")
        chunk += f"""
theorem exported{i} : Bridge.Entries.Computes file {r.array(name.encode())} program {j} :=
  Bridge.Entries.computes (ranks := ranks) functions (by decide) (by decide)
#print axioms exported{i}
"""
    names = ["StackCase0." + t for t in theorems]
    return chunk + "end StackCase0\n", names, judge
