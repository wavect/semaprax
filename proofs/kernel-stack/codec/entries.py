"""Plan the proof for the exports of a module that has other functions as well.

The graph, the source text and the module are only hints here. This script picks the
functions and explains why the others stay out. Lean then checks every pick, so a
wrong one is refused.
"""

import re

import codec_replay as codec
import reify as kernel

r, need = codec.r, codec.need
PART = codec.HERE / "Entries.lean"
THEOREM = "Bridge.Entries.computes"
ENTRY = "semaprax_main"
PREFIX = "spx_scalar_"
SECTIONS = [1, 2, 3, 6, 7, 10]
IMPORTS = b"\x07" + b"".join(
    b"\x03env" + bytes([len(name) + 4]) + b"spx_" + name + bytes([0, ty])
    for name, ty in zip(r.artifacts.IMPORTS, (0, 0, 0, 0, 0, 1, 2), strict=True)
)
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


def layout(raw, declared):
    """The code of each defined function, or why the file has another layout."""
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
        parts[2] == IMPORTS and parts[6] == bytes.fromhex("01 7f 01 41 00 0b"),
        "the module has other imports or globals",
    )
    need(
        r.artifacts.Reader(parts[3]).integer() == declared,
        "the module has other functions than the source",
    )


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


def declaration(source, node):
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
    need(b"//" not in source[starts[0] : end], "has a comment inside")
    return starts[0], end + 3


def functions(graph, source):
    """Each function of the source in the order of the module: the term, its place
    in the text and the rank, or the reason why it is outside the profile."""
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
        signatures[node["id"]] = (i, *kernel.signature(node, entry, module))

    for i in range(len(nodes)):
        before = len(signatures)
        attempt(i, head, "is outside the profile ({})")
        if len(signatures) == before:
            signatures[nodes[i]["id"]] = (i, None, None)

    def body(node):
        fn = kernel.body(node, signatures, {"i64", "bool"})
        found[signatures[node["id"]][0]] = fn

    def text(node):
        fn = found[signatures[node["id"]][0]]
        spelled(node, fn)
        fn["place"] = declaration(source, node)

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
    # Only a function whose callees are all in the profile joins them, so a cycle
    # never does.
    ranks, waiting = {}, dict(found)
    while True:
        ready = {}
        for i, fn in waiting.items():
            calls = r.ranks.callees(fn, len(nodes))
            if calls <= ranks.keys():
                ready[i] = max((1 + ranks[j] for j in calls), default=0)
        if not ready:
            break
        ranks |= ready
        waiting = {i: fn for i, fn in waiting.items() if i not in ready}
    late = {}
    for i in waiting:
        reached = closure(waiting, i, strict=True)
        if i in reached:
            late[i] = "is recursive"
    for i in waiting.keys() - late.keys():
        roots = closure(waiting, i, strict=True) & (reasons.keys() | late.keys())
        root = min(roots)
        why = (late | reasons)[root]
        reasons[i] = f"calls `{nodes[root]['id']}`, which {why}"
    reasons |= late
    for i in waiting:
        found.pop(i)
    for i, rank in ranks.items():
        found[i]["rank"] = rank
        if rank >= 256:
            reasons[i] = "has a call chain above 255"
    return nodes, found, reasons


def closure(found, i, strict=False):
    """The functions that `i` calls, directly or not, and itself unless `strict`."""
    seen, pending = set() if strict else {i}, [i]
    while pending:
        j = pending.pop()
        if j in found:
            new = r.ranks.callees(found[j], 1 << 32) - seen
            seen |= new
            pending += new
    return seen


def host(terms):
    """The host functions in these terms. Each function reports a depth limit."""
    used, pending = {"spx_contract_fail"}, list(terms)
    while pending:
        term = pending.pop()
        if term[0] == "arith":
            used.add(HOST[term[1]])
        if term[0] == "neg":
            used.add("spx_neg")
        for part in term[1:]:
            pending += [
                c for c in (part if type(part) is list else [part]) if type(c) is tuple
            ]
    return sorted(used)


def plan(data, raw, exports):
    """A row for each export, the proof for the certified ones, and its theorems."""
    graph, source = data["graph"], data["source"].encode()
    try:
        need(type(graph) is dict, "the graph is malformed")
        r.spelling(graph["module"])
        nodes, found, reasons = functions(graph, source)
        layout(raw, len(nodes) + len(exports))
        line = b"module " + graph["module"].encode() + b";\n"
        starts = [
            m.start()
            for m in re.finditer(rb"^" + re.escape(line), source, re.MULTILINE)
        ]
        need(len(starts) == 1, "the source has no single module line")
    except (KeyError, TypeError, AttributeError) as exc:
        raise ValueError("the graph is malformed") from exc
    ids = {n["id"]: i for i, n in enumerate(nodes)}
    rows, picked = [], []
    for name, kind in exports:
        stable = None
        if name == ENTRY:
            stable = graph["entrypoint"]
        elif re.fullmatch(PREFIX + "([0-9a-f]{2})+", name):
            stable = bytes.fromhex(name[len(PREFIX) :]).decode("utf-8", "replace")
        i = ids.get(stable)
        if kind != "function" or i is None:
            rows.append((name, stable, "the export is no function of the source"))
        elif i in reasons:
            rows.append((name, stable, f"`{stable}` {reasons[i]}"))
        else:
            rows.append((name, stable, None))
            picked.append((name, i))
    members = sorted(set().union(*(closure(found, i) for _, i in picked)))
    table = [
        dict(
            name=name,
            status="certified",
            function=stable,
            calls=[
                nodes[j]["id"] for j in sorted(closure(found, ids[stable], strict=True))
            ],
            host=host(
                term
                for j in closure(found, ids[stable])
                for term in (
                    found[j]["body"],
                    *found[j]["requires"],
                    *found[j]["ensures"],
                )
            ),
        )
        if reason is None
        else dict(name=name, status="uncertified", reason=reason)
        for name, stable, reason in rows
    ]
    if not picked:
        return table, None, []
    chunk, theorems = proof(
        raw,
        source,
        starts[0],
        len(line),
        graph["module"],
        nodes,
        found,
        members,
        picked,
    )
    return table, chunk, theorems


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
    chunk = f"""
namespace StackCase0
open Kernel0 KernelStack
set_option maxRecDepth 8192
set_option maxHeartbeats 5000000
def program : Prog := {r.array(map(r.function, program))}
def file : Bytes := {r.array(raw)}
def labels : List Names := {r.array(names)}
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
    return (chunk + "end StackCase0\n").encode(), theorems
