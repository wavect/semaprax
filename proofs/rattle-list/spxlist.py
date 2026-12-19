"""Closed source profile `semaprax.rattle-list-accumulator-i64.v1`.

Authenticates the exact pure `List<i64>` declarations of the rattle-list
fixture, renders their Lean `List Int` denotation, and evaluates them in a
counting model. Nothing here edits compiler state or grants a runtime claim:
the compiler's own `semaprax check` remains the admissibility authority, and
this profile only refuses more.
"""
from __future__ import annotations

import dataclasses
import hashlib
import json
import pathlib
import re
import sys
import threading

HERE = pathlib.Path(__file__).resolve().parent
REPO = HERE.parents[1]
REFERENCE_FIXTURE = REPO / "tests" / "fixtures" / "law08-immutable-list.spx"
PROTECTED_MODULE = REPO / "proofs" / "law08" / "immutable-list-lemmas.json"
RUST_EXPORTER = REPO / "src" / "proof_export" / "list_induction.rs"
FIXTURE = HERE / "source" / "rattle-list.spx"
STATEMENTS = HERE / "proof" / "statements.json"
HAND_MODULE = HERE / "proof" / "hand-module.json"
PLAN = HERE / "bench-plan.json"
TOOLCHAIN_FILE = HERE / "lean-toolchain"
PINS = HERE / "pins.json"

PROFILE = "semaprax.rattle-list-accumulator-i64.v1"
NAMESPACE = "SemapraxRattleList"
PROFILE_IDS = ("list.append", "list.reverse", "list.reverse_onto", "list.reverse_fast")
PROTECTED_NAMES = ("append_eq", "append_empty", "reverse_eq", "reverse_length", "reverse_involution")
MAX_LENGTH = 8192
LIST = "List<i64>"

# Identifiers that would collide with Lean syntax or with the binders the
# renderer itself introduces (`item`, `rest`, `ih`).
RESERVED = frozenset({
    "at", "by", "do", "else", "end", "fun", "have", "if", "in", "let", "match", "show",
    "then", "with", "where", "from", "open", "theorem", "def", "import", "namespace",
    "section", "instance", "structure", "inductive", "mutual", "variable", "universe",
    "axiom", "example", "abbrev", "calc", "nomatch", "return", "for", "unless", "sorry",
    "item", "rest", "ih", "Type", "Prop", "Sort", "List", "Int", "Nat", "decide",
})
_IDENT = re.compile(r"[A-Za-z_][A-Za-z0-9_]*")


class Refusal(Exception):
    """A stable machine-readable refusal. Never converted into a pass."""

    def __init__(self, code: str, detail: str = "") -> None:
        super().__init__(f"{code}: {detail}" if detail else code)
        self.code = code
        self.detail = detail


def digest(data: bytes) -> str:
    return "sha256:" + hashlib.sha256(data).hexdigest()


def canonical_json(obj: object) -> bytes:
    return json.dumps(obj, sort_keys=True, separators=(",", ":"), ensure_ascii=False,
                      allow_nan=False).encode("utf-8") + b"\n"


def _unique_pairs(pairs):
    out = {}
    for key, value in pairs:
        if key in out:
            raise Refusal("duplicate_json_key", key)
        out[key] = value
    return out


def load_json(path: pathlib.Path | str) -> object:
    path = pathlib.Path(path)
    if not path.is_file() or path.is_symlink():
        raise Refusal("input_not_regular_file", str(path))
    try:
        return json.loads(path.read_bytes().decode("utf-8"), object_pairs_hook=_unique_pairs)
    except (UnicodeDecodeError, json.JSONDecodeError) as exc:
        raise Refusal("malformed_json", f"{path}: {exc}") from None


def token_count(text: str) -> int:
    """Deterministic proof-token measure: identifiers, numerals, punctuation."""
    return len(re.findall(r"[A-Za-z_][A-Za-z0-9_.']*|\d+|\S", text))


# ---------------------------------------------------------------- fixtures

HEADER = "module proofs.rattle_list;\n"
OPTIMIZED = (
    '@id("list.reverse_onto")\n'
    "fn reverse_onto(input: List<i64>, acc: List<i64>) -> List<i64> {\n"
    "    match list_uncons(input) {\n"
    "        ListStep::Nil {} => acc,\n"
    "        ListStep::Cons { head, tail } => reverse_onto(tail, list_cons(head, acc)),\n"
    "    }\n"
    "}\n"
    '@id("list.reverse_fast")\n'
    "fn reverse_fast(input: List<i64>) -> List<i64> {\n"
    "    reverse_onto(input, list_nil())\n"
    "}\n"
)
MAIN = (
    '@id("app.main")\n'
    "fn main() -> i64 {\n"
    "    let original = list_cons(1, list_cons(2, list_cons(3, list_nil())));\n"
    "    let reversed = reverse_fast(original);\n"
    "    match list_uncons(reversed) {\n"
    "        ListStep::Nil {} => -1,\n"
    "        ListStep::Cons { head, tail } => head,\n"
    "    }\n"
    "}\n"
)

# Each mutant replaces exactly one occurrence in the generated fixture.
MUTANTS = {
    "dropped_head": ("reverse_onto(tail, list_cons(head, acc))", "reverse_onto(tail, acc)"),
    "duplicated_head": ("reverse_onto(tail, list_cons(head, acc))",
                        "reverse_onto(tail, list_cons(head, list_cons(head, acc)))"),
    "wrong_order_length_preserving": ("reverse_onto(tail, list_cons(head, acc))",
                                      "list_cons(head, reverse_onto(tail, acc))"),
    "wrong_recursive_argument": ("reverse_onto(tail, list_cons(head, acc))",
                                 "reverse_onto(input, list_cons(head, acc))"),
    "nil_drops_accumulator": ("ListStep::Nil {} => acc,", "ListStep::Nil {} => list_nil(),"),
}


def declarations_slice(text: str, first: str, stop: str = '@id("app.main")') -> str:
    start, end = text.find(first), text.find(stop)
    if start < 0 or end < start or text.count(first) != 1 or text.count(stop) != 1:
        raise Refusal("fixture_shape", f"expected one {first} before one {stop}")
    return text[start:end]


def generate_fixture(reference_text: str | None = None) -> str:
    if reference_text is None:
        reference_text = REFERENCE_FIXTURE.read_text("utf-8")
    reference = declarations_slice(reference_text, '@id("list.append")')
    if reference.count('@id("list.reverse")') != 1:
        raise Refusal("fixture_shape", "reference reverse declaration absent")
    return HEADER + reference + OPTIMIZED + MAIN


def check_fixture() -> str:
    text = FIXTURE.read_text("utf-8")
    if text != generate_fixture():
        raise Refusal("fixture_drift", f"{FIXTURE} differs from its template; run `rl.py fixtures --write`")
    return text


def mutant_source(name: str, base: str) -> str:
    old, new = MUTANTS[name]
    if base.count(old) != 1:
        raise Refusal("mutant_anchor", name)
    return base.replace(old, new)


# ------------------------------------------------------------------- pins

def pin_subjects() -> dict[str, pathlib.Path]:
    return {
        "fixture": FIXTURE,
        "hand_module": HAND_MODULE,
        "lean_toolchain": TOOLCHAIN_FILE,
        "plan": PLAN,
        "protected_module": PROTECTED_MODULE,
        "reference_fixture": REFERENCE_FIXTURE,
        "statements": STATEMENTS,
    }


def compute_pins() -> dict:
    return {"schema": "semaprax.rattle-list-pins.v1",
            "files": {key: digest(path.read_bytes()) for key, path in sorted(pin_subjects().items())}}


def check_pins() -> None:
    if not PINS.is_file():
        raise Refusal("unpinned", "run `rl.py pins --write` once, then review and keep pins.json")
    pinned, current = load_json(PINS), compute_pins()
    if pinned != current:
        files = pinned.get("files", {}) if isinstance(pinned, dict) else {}
        changed = sorted(k for k in current["files"] if files.get(k) != current["files"][k])
        raise Refusal("pin_mismatch", ",".join(changed) or "pins.json shape")


# ------------------------------------------------------------- statements

_STATEMENT_TEXT = re.compile(r"^[A-Za-z0-9_ .()\[\]+]+$")


def load_statements(path: pathlib.Path = STATEMENTS) -> list[dict]:
    doc = load_json(path)
    if not isinstance(doc, dict) or set(doc) != {"schema", "namespace", "theorems"} \
            or doc["schema"] != "semaprax.rattle-list-statements.v1" or doc["namespace"] != NAMESPACE:
        raise Refusal("statements_shape")
    theorems = doc["theorems"]
    seen = set()
    for item in theorems:
        if not isinstance(item, dict) or set(item) != {"name", "law", "params", "lhs", "rhs", "protected"}:
            raise Refusal("statements_shape", repr(item)[:80])
        if not _IDENT.fullmatch(item["name"]) or item["name"] in seen or item["law"] not in PROFILE_IDS:
            raise Refusal("statements_shape", item["name"])
        if not item["params"] or any(not _IDENT.fullmatch(p) or p in RESERVED for p in item["params"]):
            raise Refusal("statements_shape", item["name"])
        if not all(_STATEMENT_TEXT.fullmatch(item[k]) for k in ("lhs", "rhs")):
            raise Refusal("statements_shape", item["name"])
        seen.add(item["name"])
    if tuple(t["name"] for t in theorems if t["protected"]) != PROTECTED_NAMES \
            or tuple(t["name"] for t in theorems[:5]) != PROTECTED_NAMES:
        raise Refusal("protected_statement_drift", "the five LAW-08 laws must lead, in order")
    check_protected_statements(theorems)
    return theorems


def statement_text(theorem: dict) -> str:
    return f"{theorem['lhs']} = {theorem['rhs']}"


def params_text(theorem: dict) -> str:
    return f"({' '.join(theorem['params'])} : List Int)"


def check_protected_statements(theorems: list[dict]) -> None:
    """Bind the five protected statements to the existing Rust exporter text."""
    rust = RUST_EXPORTER.read_text("utf-8")
    for theorem in theorems:
        if theorem["protected"] and (f'"{statement_text(theorem)}"' not in rust
                                     or f'"{theorem["name"]}"' not in rust):
            raise Refusal("protected_statement_drift", theorem["name"])


def load_protected_tactics() -> dict[str, str]:
    doc = load_json(PROTECTED_MODULE)
    if not isinstance(doc, dict) or doc.get("schema") != "semaprax.list-induction-proof-module.v1" \
            or set(doc) != {"schema", *PROTECTED_NAMES}:
        raise Refusal("protected_module_shape")
    return {name: doc[name] for name in PROTECTED_NAMES}


# ------------------------------------------------------------ source parse

_TOKEN = re.compile(
    r'\s+|//[^\n]*|(?P<tok>"[^"\\\n]*"|[A-Za-z_][A-Za-z0-9_]*|\d+|=>|->|::|[{}()<>,;:@=+\-*/%.!\[\]&|])')


def tokenize(text: str) -> list[str]:
    out, pos = [], 0
    while pos < len(text):
        match = _TOKEN.match(text, pos)
        if match is None:
            raise Refusal("lexical_refusal", f"offset {pos}")
        if match.group("tok") is not None:
            out.append(match.group("tok"))
        pos = match.end()
    return out


@dataclasses.dataclass(frozen=True)
class Function:
    stable_id: str
    name: str
    params: tuple[tuple[str, str], ...]
    result: str
    header: tuple[str, ...]
    body: tuple[str, ...]
    tokens: tuple[str, ...]


def _balanced(toks: list[str], i: int, open_: str, close: str) -> int:
    """Return the index just past the token closing the group opened at `i`."""
    depth = 0
    for j in range(i, len(toks)):
        depth += toks[j] == open_
        depth -= toks[j] == close
        if depth == 0:
            return j + 1
    raise Refusal("unbalanced_source", open_)


def _type(toks: list[str], i: int) -> tuple[str, int]:
    if i >= len(toks) or not _IDENT.fullmatch(toks[i]):
        raise Refusal("outside_profile", "type expected")
    j = i + 1
    if j < len(toks) and toks[j] == "<":
        j = _balanced(toks, j, "<", ">")
    return "".join(toks[i:j]), j


def parse_module(text: str) -> tuple[str, list[Function]]:
    toks = tokenize(text)
    if not toks or toks[0] != "module" or ";" not in toks:
        raise Refusal("outside_profile", "module header")
    semi = toks.index(";")
    module, i, functions = "".join(toks[1:semi]), semi + 1, []
    while i < len(toks):
        start = i
        if toks[i:i + 3] != ["@", "id", "("] or i + 6 >= len(toks) or not toks[i + 3].startswith('"') \
                or toks[i + 4] != ")" or toks[i + 5] != "fn":
            raise Refusal("unsupported_declaration", " ".join(toks[i:i + 6]))
        stable_id, name, i = toks[i + 3][1:-1], toks[i + 6], i + 7
        if i >= len(toks) or toks[i] != "(":
            raise Refusal("outside_profile", name)
        close = _balanced(toks, i, "(", ")") - 1
        params, j = [], i + 1
        while j < close:
            if j + 1 >= close or toks[j + 1] != ":":
                raise Refusal("outside_profile", f"{name} parameter")
            pname = toks[j]
            k = j + 2
            while k < close and toks[k] != "," and not (toks[k] == "<"):
                k += 1
            if k < close and toks[k] == "<":
                k = _balanced(toks, k, "<", ">")
            params.append((pname, "".join(toks[j + 2:k])))
            j = k + 1 if k < close and toks[k] == "," else k
        i = close + 1
        if i >= len(toks) or toks[i] != "->":
            raise Refusal("outside_profile", f"{name} result")
        result, i = _type(toks, i + 1)
        brace = toks.index("{", i) if "{" in toks[i:] else -1
        if brace < 0:
            raise Refusal("outside_profile", f"{name} body")
        header = tuple(toks[i:brace])
        end = _balanced(toks, brace, "{", "}")
        functions.append(Function(stable_id, name, tuple(params), result, header,
                                  tuple(toks[brace + 1:end - 1]), tuple(toks[start:end])))
        i = end
    return module, functions


class _Parser:
    def __init__(self, toks: tuple[str, ...]) -> None:
        self.toks, self.i = toks, 0

    def peek(self, k: int = 0) -> str | None:
        return self.toks[self.i + k] if self.i + k < len(self.toks) else None

    def take(self, expected: str | None = None) -> str:
        tok = self.peek()
        if tok is None or (expected is not None and tok != expected):
            raise Refusal("outside_profile", f"expected {expected!r}, found {tok!r}")
        self.i += 1
        return tok

    def ident(self) -> str:
        tok = self.take()
        if not _IDENT.fullmatch(tok) or tok in RESERVED:
            raise Refusal("outside_profile", f"identifier expected, found {tok!r}")
        return tok

    def field(self, name: str) -> str:
        self.take(name)
        if self.peek() == ":":
            self.take(":")
            return self.ident()
        return name

    def expr(self) -> tuple:
        if self.peek() == "match":
            self.take("match")
            self.take("list_uncons")
            self.take("(")
            scrutinee = self.ident()
            self.take(")")
            self.take("{")
            for tok in ("ListStep", "::", "Nil", "{", "}", "=>"):
                self.take(tok)
            nil = self.expr()
            self.take(",")
            for tok in ("ListStep", "::", "Cons", "{"):
                self.take(tok)
            head = self.field("head")
            self.take(",")
            tail = self.field("tail")
            if self.peek() == ",":
                self.take(",")
            self.take("}")
            self.take("=>")
            cons = self.expr()
            if self.peek() == ",":
                self.take(",")
            self.take("}")
            return ("match", scrutinee, nil, head, tail, cons)
        name = self.ident()
        if self.peek() != "(":
            return ("var", name)
        self.take("(")
        args = []
        while self.peek() != ")":
            args.append(self.expr())
            if self.peek() == ",":
                self.take(",")
            elif self.peek() != ")":
                raise Refusal("outside_profile", f"argument list of {name}")
        self.take(")")
        if name == "list_nil":
            if args:
                raise Refusal("outside_profile", "list_nil arity")
            return ("nil",)
        if name == "list_cons":
            if len(args) != 2:
                raise Refusal("outside_profile", "list_cons arity")
            return ("cons", args[0], args[1])
        if name == "list_uncons":
            raise Refusal("outside_profile", "list_uncons outside a terminal match")
        return ("call", name, tuple(args))


def parse_body(toks: tuple[str, ...]) -> tuple:
    parser = _Parser(toks)
    expr = parser.expr()
    if parser.peek() is not None:
        raise Refusal("outside_profile", f"trailing tokens {parser.peek()!r}")
    return expr


# --------------------------------------------------------------- admission

@dataclasses.dataclass(frozen=True)
class Definition:
    stable_id: str
    name: str
    params: tuple[str, ...]
    body: tuple
    recursive: bool
    callees: tuple[str, ...]


def _admit_one(fn: Function, earlier: dict[str, Definition]) -> Definition:
    if fn.name != fn.stable_id.split(".", 1)[1]:
        raise Refusal("identity_name_mismatch", fn.stable_id)
    names = [p for p, _ in fn.params]
    if not names or any(ty != LIST for _, ty in fn.params) or fn.result != LIST or fn.header:
        raise Refusal("signature_outside_profile", fn.stable_id)
    if len(set(names)) != len(names) or any(n in RESERVED or not _IDENT.fullmatch(n) for n in names):
        raise Refusal("signature_outside_profile", f"{fn.stable_id} parameter names")
    body = parse_body(fn.body)
    callees: list[str] = []
    recursive = False

    def check(expr: tuple, scope: dict[str, str], structural: tuple[int, str] | None) -> str:
        nonlocal recursive
        kind = expr[0]
        if kind == "var":
            if expr[1] not in scope:
                raise Refusal("unbound_variable", f"{fn.stable_id}: {expr[1]}")
            return scope[expr[1]]
        if kind == "nil":
            return "list"
        if kind == "cons":
            if check(expr[1], scope, structural) != "i64" or check(expr[2], scope, structural) != "list":
                raise Refusal("ill_typed", fn.stable_id)
            return "list"
        if kind == "call":
            name, args = expr[1], expr[2]
            if name == fn.name:
                if structural is None or len(args) != len(names) \
                        or args[structural[0]] != ("var", structural[1]):
                    raise Refusal("non_structural_recursion", fn.stable_id)
                recursive = True
            elif name in earlier:
                if len(args) != len(earlier[name].params):
                    raise Refusal("arity_mismatch", f"{fn.stable_id} -> {name}")
                if name not in callees:
                    callees.append(name)
            else:
                raise Refusal("unknown_callee", f"{fn.stable_id} -> {name}")
            if any(check(arg, scope, structural) != "list" for arg in args):
                raise Refusal("ill_typed", fn.stable_id)
            return "list"
        raise Refusal("nested_match", fn.stable_id)

    params = {n: "list" for n in names}
    if body[0] == "match":
        _, scrutinee, nil, head, tail, cons = body
        if scrutinee not in params or head == tail or head in params or tail in params:
            raise Refusal("binder_conflict", fn.stable_id)
        if check(nil, params, None) != "list" or \
                check(cons, {**params, head: "i64", tail: "list"}, (names.index(scrutinee), tail)) != "list":
            raise Refusal("ill_typed", fn.stable_id)
    elif check(body, params, None) != "list":
        raise Refusal("ill_typed", fn.stable_id)
    return Definition(fn.stable_id, fn.name, tuple(names), body, recursive, tuple(callees))


def admit(functions: list[Function]) -> tuple[list[Definition], list[dict]]:
    defs: list[Definition] = []
    coverage = []
    for fn in functions:
        if fn.stable_id not in PROFILE_IDS:
            coverage.append({"stable_id": fn.stable_id, "outcome": "unsupported_function"})
            continue
        if any(d.stable_id == fn.stable_id for d in defs):
            raise Refusal("duplicate_identity", fn.stable_id)
        defs.append(_admit_one(fn, {d.name: d for d in defs}))
        coverage.append({"stable_id": fn.stable_id, "outcome": "exported_accumulator_list"})
    if tuple(d.stable_id for d in defs) != PROFILE_IDS:
        raise Refusal("declaration_inventory", ",".join(d.stable_id for d in defs))
    coverage.sort(key=lambda row: row["stable_id"])
    return defs, coverage


def admitted(text: str) -> tuple[list[Definition], list[dict]]:
    return admit(parse_module(text)[1])


# ------------------------------------------------------------------- Lean

def _atomic(expr: tuple) -> bool:
    return expr[0] in ("var", "nil") or (expr[0] == "cons" and expr[2] == ("nil",))


def _render(expr: tuple, rename: dict[str, str]) -> str:
    kind = expr[0]
    if kind == "var":
        return rename.get(expr[1], expr[1])
    if kind == "nil":
        return "[]"
    if kind == "cons":
        if expr[2] == ("nil",):
            return f"[{_render(expr[1], rename)}]"
        return f"{_arg(expr[1], rename)} :: {_render(expr[2], rename)}"
    return expr[1] + "".join(" " + _arg(arg, rename) for arg in expr[2])


def _arg(expr: tuple, rename: dict[str, str]) -> str:
    text = _render(expr, rename)
    return text if _atomic(expr) else f"({text})"


def lean_definitions(defs: list[Definition]) -> str:
    out = []
    for d in defs:
        out.append(f"def {d.name} ({' '.join(d.params)} : List Int) : List Int :=\n")
        if d.body[0] == "match":
            _, scrutinee, nil, head, tail, cons = d.body
            out.append(f"  match {scrutinee} with\n  | [] => {_render(nil, {})}\n"
                       f"  | item :: rest => {_render(cons, {head: 'item', tail: 'rest'})}\n")
            if d.recursive:
                out.append(f"termination_by {scrutinee}.length\n")
        else:
            out.append(f"  {_render(d.body, {})}\n")
    return "".join(out)


def rust_reference_definitions() -> str:
    """The existing exporter's immutable-profile `append`/`reverse` text."""
    text = RUST_EXPORTER.read_text("utf-8")
    match = re.search(r'IMMUTABLE_PROFILE\}; exact immutable.*?namespace \{NAMESPACE\}\\n(.*?)"\)', text, re.S)
    if match is None:
        raise Refusal("reference_definition_drift", "exporter immutable-profile text not found")
    return match.group(1).replace("\\n", "\n")


def check_reference_binding(defs: list[Definition]) -> None:
    if lean_definitions(defs[:2]) != rust_reference_definitions():
        raise Refusal("reference_definition_drift", "append/reverse differ from the LAW-08 exporter")


# ------------------------------------------------------------------ model

def _deep(fn):
    """Run `fn` on a thread with a large stack; the model recursion is source depth."""
    box: dict = {}

    def target() -> None:
        try:
            box["value"] = fn()
        except BaseException as exc:  # re-raised on the caller's thread
            box["error"] = exc

    old_limit, old_size = sys.getrecursionlimit(), threading.stack_size()
    sys.setrecursionlimit(max(old_limit, 200_000))
    threading.stack_size(256 * 1024 * 1024)
    try:
        worker = threading.Thread(target=target)
        worker.start()
        worker.join()
    finally:
        threading.stack_size(old_size)
        sys.setrecursionlimit(old_limit)
    if "error" in box:
        raise box["error"]
    return box["value"]


class Model:
    """Counting evaluation of authenticated definitions over mathematical lists.

    Cells are `(head, tail, length)`; `None` is Nil. The 8192 spine bound is
    enforced like the runtime constructor; call depth is deliberately not.
    These are model counts, not backend counters.
    """

    def __init__(self, defs: list[Definition]) -> None:
        self.defs = {d.name: d for d in defs}
        self.cons = self.uncons = 0
        self.calls: dict[str, int] = {}

    def run(self, name: str, *lists: list[int]) -> list[int]:
        self.cons = self.uncons = 0
        self.calls = {}
        args = [to_cells(values) for values in lists]
        return from_cells(_deep(lambda: self._call(name, args)))

    def _call(self, name: str, args: list):
        d = self.defs[name]
        self.calls[name] = self.calls.get(name, 0) + 1
        return self._eval(d.body, dict(zip(d.params, args)))

    def _eval(self, expr: tuple, env: dict):
        kind = expr[0]
        if kind == "var":
            return env[expr[1]]
        if kind == "nil":
            return None
        if kind == "cons":
            head = self._eval(expr[1], env)
            tail = self._eval(expr[2], env)
            length = (tail[2] if tail else 0) + 1
            if length > MAX_LENGTH:
                raise Refusal("list_length_limit")
            self.cons += 1
            return (head, tail, length)
        if kind == "call":
            return self._call(expr[1], [self._eval(arg, env) for arg in expr[2]])
        _, scrutinee, nil, head, tail, cons = expr
        cell = env[scrutinee]
        self.uncons += 1
        if cell is None:
            return self._eval(nil, env)
        inner = dict(env)
        inner[head], inner[tail] = cell[0], cell[1]
        return self._eval(cons, inner)


def to_cells(values: list[int]):
    if len(values) > MAX_LENGTH:
        raise Refusal("list_length_limit")
    cell = None
    for length, value in enumerate(reversed(values), start=1):
        cell = (value, cell, length)
    return cell


def from_cells(cell) -> list[int]:
    out = []
    while cell is not None:
        out.append(cell[0])
        cell = cell[1]
    return out
