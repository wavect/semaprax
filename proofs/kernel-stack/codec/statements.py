"""Proofs for exports with assignments, loops, early exits, prints or recursion.

As in entries.py, everything here is a hint that Lean checks. An export is in one of three
groups, because each group has its own program: runs that end, runs of which that is not
claimed, and those that can also be refused at the call depth limit.
"""

import importlib.util
import re
import sys

import codec_replay as codec

r, need = codec.r, codec.need
PRINT = codec.STACK / "print"
_spec = importlib.util.spec_from_file_location("print_replay", PRINT / "replay.py")
words = importlib.util.module_from_spec(_spec)
sys.modules[_spec.name] = words
_spec.loader.exec_module(words)
PARTS = [PRINT / (n + ".lean") for n in "Say Page Heard Speak Follow Every".split()]
PARTS.append(codec.HERE / "Statements.lean")
THEOREMS = [
    "KernelStack.quiet_eval",
    "Bridge.Statements.agrees",
    "Bridge.Statements.ends",
]
# Lean reads a list of more than about 8,000 bytes only with these.
LIMITS = "set_option maxRecDepth 1000000\nset_option maxHeartbeats 5000000"
PRINTS = (b"print_literal_v1", b"print_i64_v1")
# The same number as in print/replay.py. It bounds the nesting of an expression.
FUEL = words.FUEL
# What is assumed in addition when a certified function prints.
ASSUMED = [
    "the host functions for prints write the bytes of their arguments, keep the order and "
    "do nothing else, up to 16,777,216 bytes in one call; a run with more is not covered",
    "the generated JavaScript gives a reader exactly these bytes after a return, and none "
    "after a failure",
]


def spelled(node, fn):
    """`Page.lean` reads a `let` in the blocks of an `if` that is all of a value, and in
    no other expression."""
    trees = [fn["body"], *fn["requires"], *fn["ensures"]]
    need(not any(map(buried, trees)), "has a `let` inside an operand or a condition")


def buried(tree, value=False, block=False):
    """Whether a `let` is where it is not read."""
    if type(tree) not in (tuple, list):
        return False
    kind = tree[0] if tree and type(tree[0]) is str else ""
    if kind == "letIn":
        return not block or buried(tree[1], True) or buried(tree[2], True, True)
    if kind == "ite":
        return buried(tree[1]) or any(buried(x, value, value) for x in tree[2:])
    at = {"done": 1, "give": 1, "bind": 1, "set": 2}.get(kind)
    return any(buried(x, i == at) for i, x in enumerate(tree))


def one_turn(body):
    """Every successful path must break or return, never fall through or continue."""
    kind = body[0]
    if kind == "leave":
        return body[1] is False
    if kind in ("bind", "act", "set", "print"):
        return one_turn(body[-1])
    if kind == "fork":
        return one_turn(body[2]) and one_turn(body[3])
    return kind == "give"


def counter(guard, body):
    """Propose the exact innermost i64 counter shape checked by Lean."""
    return (
        guard[:3] == ("cmp", "lt", ("var", 0))
        and guard[3][0] == "i"
        and -(1 << 63) <= guard[3][1] < (1 << 63)
        and body == ("set", 0, ("arith", "add", ("var", 0), ("i", 1)), ("close",))
    )


def steady(tree):
    """Propose a termination proof. Lean also checks assignments to held slots."""
    if type(tree) not in (tuple, list):
        return True
    if tree and tree[0] == "loop" and not (
        one_turn(tree[2]) or counter(tree[1], tree[2])
    ):
        return False
    return all(map(steady, tree))


def restarts(node, fn, i):
    """Whether the compiler makes a loop of each call that ends the function."""
    last = not node["effects"] and not fn["ensures"]
    return last and words.ends_in(fn["body"], i)


def nested(tree, i, last=True):
    """The functions that a body calls, except where it starts again."""
    if type(tree) not in (tuple, list):
        return set()
    kind = tree[0] if tree and type(tree[0]) is str else ""
    called = {tree[1]} if kind == "call" and not (last and tree[1] == i) else set()
    ends = {"ite": (2, 3), "and": (2,), "or": (2,), "done": (1,), "give": (1,)}
    for at, x in enumerate(tree):
        block = type(x) is tuple and x and x[0] in words.STATEMENTS
        tail = at in ends.get(kind, ()) or kind in words.STATEMENTS and block
        called |= nested(x, i, last and tail)
    return called


def host(functions):
    """The host functions that these can call. Each reports a depth limit."""
    from entries import HOST

    used, pending = {"spx_contract_fail"}, []
    for fn in functions:
        pending += [fn["body"], *fn["requires"], *fn["ensures"]]
    while pending:
        tree = pending.pop()
        if type(tree) is tuple and tree and type(tree[0]) is str:
            kind = tree[0]
            if kind == "arith":
                used.add(HOST[tree[1]])
            if kind == "neg":
                used.add("spx_neg")
            if kind == "count":
                used.add("spx_add")
            if kind in ("number", "num"):
                used.add("spx_print_i64_v1")
            if (kind == "text" and tree[1]) or (kind == "print" and tree[2]):
                used.add("spx_print_literal_v1")
        pending += [c for c in tree if type(c) in (tuple, list)]
    return sorted(used)


def shared(raw, source):
    return f"""
namespace StackFile
{LIMITS}
def file : CoreBytes.Bytes := {r.array(raw)}
def source : CoreBytes.Bytes := {r.array(source)}
end StackFile
"""


def proof(case, source, start, line, module, nodes, found, members, picked, ends, deep):
    """One group: `picked` are its exports and `members` all functions they reach."""
    dummy = dict(params=[], ret="i64", body=("done", ("i", 0)), requires=[], ensures=[])
    program = [found[i] if i in members else dummy for i in range(len(nodes))]
    labels = [
        words.label(n) if i in members else '⟨"","",[]⟩' for i, n in enumerate(nodes)
    ]
    ranks = [found[i]["rank"] if i in members else 0 for i in range(len(nodes))]
    pieces, at = [], start + line
    for (first, last), i in sorted((found[i]["place"], i) for i in members):
        need(at <= first, "overlapping declarations")
        pieces += [
            f".other {r.array(source[at:first])}",
            f".quoted {i} {r.array(source[first:last])}",
        ]
        at = last
    pieces.append(f".other {r.array(source[at:])}")
    name = f"StackCase{case}"
    theorems = ["functions", "printed"]
    given = f"""
namespace {name}
open Kernel0 KernelStack StackFile
{LIMITS}
def program : List TalkFun := {r.array(map(words.function, program))}
def labels : List Label := {r.array(labels)}
"""
    # quotes checks global print bindings and the lexical boundaries
    # around this entry, even when its neighbors are outside the profile.
    asks = []
    for i in members:
        first, last = found[i]["place"]
        asks.append(
            f"quotes {FUEL} {r.spelling(module)} labels program (source.take {start}) "
            f"[.other ((source.take {first}).drop {start + line}), "
            f".quoted {i} ((source.take {last}).drop {first}), "
            f".other (source.drop {last})] == some source"
        )
    given += f"""def ranks : Option (List Nat) := {"none" if deep else f"some {ranks}"}
def tails : List Nat := {[i for i in members if found[i]["again"]]}
"""
    # Also what the theorem `functions` says: a proof of it that fails can need far more
    # memory than one that holds.
    asks.append(f"Bridge.Statements.covers file program ranks tails {members}")
    judge = f"{given}#eval {r.array(asks)}\nend {name}\n"
    text = f"""{given}def passages : List Passage := {r.array(pieces)}
theorem functions : Bridge.Statements.covers file program ranks tails
    (quotedOnes passages) = true := by
  decide +kernel
theorem printed : quotes {FUEL} {r.spelling(module)} labels program
    {r.array(source[:start])} passages = some source := by decide +kernel
"""
    if ends:
        theorems.append("steady")
        text += """theorem steady : program.all (Bridge.Statements.steady [] ·.body) = true := by
  decide +kernel
"""
    for i, (symbol, j) in enumerate(picked):
        theorems.append(f"exported{i}")
        text += f"""theorem exported{i} : Bridge.Statements.Agrees file {r.array(symbol.encode())} program {j}
    {str(deep).lower()} := Bridge.Statements.agrees (ranks := ranks) functions (by decide +kernel)
"""
        if ends:
            theorems.append(f"ends{i}")
            text += f"""theorem ends{i} : Bridge.Statements.Ends program {j} :=
  Bridge.Statements.ends functions steady (by decide +kernel)
"""
    text += "".join(f"#print axioms {t}\n" for t in theorems)
    return f"{text}end {name}\n", [f"{name}.{t}" for t in theorems], judge


def names(node):
    """The names that the source text gives to bindings of a function."""
    found, pending = [p["name"] for p in node["params"]], [node["body"]]
    while pending:
        item = pending.pop()
        if type(item) is dict:
            if item.get("kind") == "let" and "binding" in item:
                found.append(item["binding"]["name"])
            pending += item.values()
        elif type(item) is list:
            pending += item
    return [n for n in found if not re.fullmatch("_if[0-9]+", n)]
