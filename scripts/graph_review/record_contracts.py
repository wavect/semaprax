"""Symbolic proofs for checked expressions over typed, flat record inputs."""

from dataclasses import dataclass
from pathlib import Path
import operator
import re

import prove_body
import record_replay
import record_suffix
import range_contracts
import regression
import review
from regression import require


# Imported only after prove_body.tool_ids has selected the installed Z3 library.
import body_proof
import z3
import float_replay
import record_utf8
import tuple_float
import record_results
from record_results import OPTION

SCALARS = ("bool", "i64")
# These fields are admitted in canonical tuples only, outside the text model.
TUPLE_ONLY = ("char", "i32", "u8", "usize", *tuple_float.KINDS)
TUPLE_SCALARS = (*SCALARS, *TUPLE_ONLY)
WIDTH_BOUNDS = {
    "i64": (-(2**63), 2**63 - 1),
    "i32": (-(2**31), 2**31 - 1),
    "u8": (0, 255),
    "usize": (0, 2**64 - 1),
}


def constant(kind, value):
    """Build a concrete field value from its receipt or solver representation."""
    if kind in tuple_float.KINDS:
        return tuple_float.constant(kind, value)
    return z3.BoolVal(value == "true") if kind == "bool" else z3.IntVal(value)


def width_literal(kind, value):
    require(
        kind in WIDTH_BOUNDS
        and type(value) is int
        and WIDTH_BOUNDS[kind][0] <= value <= WIDTH_BOUNDS[kind][1],
        "invalid integer width",
    )
    return str(value) + (kind if kind != "i64" else "")


def char_literal(value):
    require(
        type(value) is int and 0 <= value <= 0x10FFFF and not 0xD800 <= value <= 0xDFFF,
        "invalid Unicode scalar",
    )
    return "'\\u{" + format(value, "x") + "}'"


def char_value(text):
    import re

    match = (
        re.fullmatch(r"'\\u\{([0-9a-f]{1,6})\}'", text) if type(text) is str else None
    )
    require(match is not None, "invalid character literal")
    value = int(match.group(1), 16)
    require(char_literal(value) == text, "invalid character literal")
    return value


COMPARE = {
    "==": operator.eq,
    "!=": operator.ne,
    "<": operator.lt,
    "<=": operator.le,
    ">": operator.gt,
    ">=": operator.ge,
}
MAX_TEXT = 256
LO, HI = -(2**63), 2**63 - 1
OPS = {"+": (operator.add, 1), "-": (operator.sub, 2), "*": (operator.mul, 3)}


def solve(conditions, symbols, faults=(), *, concrete_text=False):
    """Reason over integers with explicit machine bounds at each operation."""
    solver = z3.Tactic("smt").solver()
    floating = any(z3.is_fp(symbol) for symbol in symbols)
    solver.set(
        timeout=body_proof.TIMEOUT_MS,
        rlimit=tuple_float.RESOURCE_LIMIT if floating else body_proof.RESOURCE_LIMIT,
        random_seed=0,
    )
    solver.add(*conditions)
    if faults:
        solver.add(z3.Or(*[condition for condition, _ in faults]))
    state = solver.check()
    if state == z3.unsat:
        return "unsat", None, None
    if state != z3.sat:
        return "unknown", None, None
    model = solver.model()
    values = []
    for symbol in symbols:
        if z3.is_fp(symbol):
            values.append(
                tuple_float.read(
                    symbol, lambda term: model.eval(term, model_completion=True)
                )
            )
            continue
        value = model.eval(symbol, model_completion=True)
        if z3.is_true(value) or z3.is_false(value):
            values.append("true" if z3.is_true(value) else "false")
        elif z3.is_int_value(value) and LO <= value.as_long() < 2**64:
            values.append(str(value.as_long()))
        elif z3.is_string_value(value):
            # Keep oversized witnesses incomplete. Domain satisfiability
            # alone requires no concrete reconstruction.
            values.append(
                record_utf8.decode(value, MAX_TEXT) if faults or concrete_text else None
            )
        else:
            return "unknown", None, None
    # Children precede their parents and the left operand precedes the
    # right. Once a fault is selected later symbolic values have no force.
    for condition, fault in faults:
        hit = model.eval(condition, model_completion=True)
        if z3.is_true(hit):
            return "sat", values, fault.trace(model)
        if not z3.is_false(hit):
            return "unknown", None, None
    require(not faults, "model missing execution failure")
    return "sat", values, None


@dataclass(frozen=True)
class Term:
    kind: str
    value: object


def literals(function):
    """The empty prefix covers all strings unrelated to a tested literal."""
    found = {""}
    pending = [function["body"], function["requires_graph"], function["ensures_graph"]]
    while pending:
        item = pending.pop()
        if isinstance(item, list):
            pending.extend(item)
        elif isinstance(item, dict):
            if item.get("kind") in ("string", "borrowed_utf8_literal"):
                literal = item["value"]
                require(
                    isinstance(literal, str) and len(literal.encode()) <= MAX_TEXT,
                    "oversized text literal",
                )
                found.add(literal)
                require(len(found) <= 33, "too many text literals")
            pending.extend(item.values())
    return sorted(found)


@dataclass(frozen=True)
class Text:
    length: object
    prefix: object
    choices: list

    def starts(self, literal):
        require(
            isinstance(literal, str) and literal in self.choices,
            "literal prefix required",
        )
        return z3.Or(
            *[
                self.prefix == i
                for i, p in enumerate(self.choices)
                if p.startswith(literal)
            ]
        )


def witness_text(choices, index, length):
    require(
        0 <= index < len(choices) and 0 <= length <= MAX_TEXT, "unsupported solver text"
    )
    prefix = choices[index]
    extra = length - len(prefix.encode())
    require(extra >= 0, "impossible prefix length")
    # At most 32 nonempty prefixes compete for a continuation. A printable
    # ASCII byte that cannot extend any longer tested prefix always exists.
    pad = next(
        c
        for c in map(chr, range(65, 123))
        if not any(p.startswith(prefix + c) for p in choices)
    )
    return prefix + pad * extra


def quote_text(value):
    def escape(c):
        return c if c.isprintable() and c not in ('"', "\\") else f"\\u{{{ord(c):x}}}"

    return '"' + "".join(map(escape, value)) + '"'


def quoted(choices, index, length):
    return quote_text(witness_text(choices, index, length))


TEXT_TYPES = (Text, record_utf8.Field)


class Input:
    """Each field has its own payload. An absent option hides that payload."""

    def __init__(self, nodes, param, choices, *, exact=False):
        self.exact = exact
        self.choices = choices
        records = [
            n
            for n in nodes.values()
            if n["kind"] == "record" and n["type_id"] == param["type_id"]
        ]
        require(len(records) == 1, "expected one flat record parameter")
        row = self.row = records[0]
        require(
            row["persistent"]
            and row["identity_origin"] == "explicit"
            and 1 <= len(row["fields"]) <= 8
            and not row.get("invariants"),
            "expected explicit flat record without invariants",
        )
        tuple_input = tuple_layout(nodes, param["type_id"]) is not None
        self.symbols, self.constraints, self.fields = [], [], []
        env = {}
        for i, key in enumerate(row["fields"]):
            f = nodes[key]
            require(
                key not in env
                and f["owner"] == row["id"]
                and f["kind"] == "field"
                and f["index"] == i,
                "inconsistent record layout",
            )
            ty = f["type_id"]
            primitive = OPTION.get(ty, ty)
            require(
                primitive in (*SCALARS, "string")
                or (tuple_input and primitive in TUPLE_ONLY and not exact),
                "unsupported record field",
            )
            present = z3.Bool(f"present_{i}") if ty in OPTION else None
            if present is not None:
                self.symbols.append(present)
            name = f"field_{i}"
            value = z3.Bool(name) if primitive == "bool" else z3.Int(name)
            if primitive in tuple_float.KINDS:
                # Every bit pattern is an input. NaN payloads form one class.
                value = tuple_float.symbol(name, primitive)
            elif primitive == "char":
                self.constraints.extend(
                    (
                        value >= 0,
                        value <= 0x10FFFF,
                        z3.Or(value < 0xD800, value > 0xDFFF),
                    )
                )
            elif primitive in WIDTH_BOUNDS:
                lo, hi = WIDTH_BOUNDS[primitive]
                self.constraints.extend((value >= lo, value <= hi))
            elif primitive != "bool":
                self.constraints.extend((value >= LO, value <= HI))
            self.symbols.append(value)
            if primitive == "string" and exact:
                data = z3.String(f"utf8_{i}")
                self.symbols.append(data)
                self.constraints.extend(
                    (value == z3.Length(data), z3.InRe(data, record_utf8.valid_utf8()))
                )
                value = record_utf8.Field(value, data, choices)
            elif primitive == "string":
                # Select the longest tested prefix that actually matches.
                # All longer suffixes are indistinguishable except by length.
                rank = z3.Int(f"prefix_{i}")
                self.symbols.append(rank)
                self.constraints.append(
                    z3.Or(
                        *[
                            z3.And(rank == j, value >= len(prefix.encode()))
                            for j, prefix in enumerate(choices)
                        ]
                    )
                )
                value = Text(value, rank, choices)
            item = Term(primitive, value)
            env[key] = Term(ty, (present, item)) if present is not None else item
            self.fields.append((f["name"], primitive, present is not None))
        self.term = Term(row["type_id"], env)

    def literal(self, values):
        parts = []
        values = iter(values)
        for name, kind, optional in self.fields:
            present = not optional or next(values) == "true"
            payload = next(values)
            extra = next(values) if kind == "string" else None
            if not present:
                value = "None"
            else:
                if kind == "string":
                    if not 0 <= int(payload) <= MAX_TEXT:
                        return None
                    if self.exact:
                        if extra is None or len(extra.encode()) != int(payload):
                            return None
                        payload = quote_text(extra)
                    else:
                        payload = quoted(self.choices, int(extra), int(payload))
                if kind == "char":
                    payload = char_literal(int(payload))
                elif kind in ("i32", "u8", "usize"):
                    payload = width_literal(kind, int(payload))
                elif kind in tuple_float.KINDS:
                    payload = tuple_float.spelling(kind, payload)
                value = f"Some({payload})" if optional else payload
            parts.append(f"{name}: {value}")
        return self.row["name"] + " { " + ", ".join(parts) + " }"


def bind(env, binding, term):
    key = binding["id"]
    require(key not in env and term.kind == binding["type_id"], "invalid value binding")
    env[key] = term


@dataclass(frozen=True)
class Fault:
    stack: tuple
    phase: str
    clause: str | None
    overflow: int | None
    prior: tuple
    step: range_contracts.Step | None
    adapter: tuple | None = None

    def trace(self, model):
        events = []
        for path, event in self.prior:
            active = model.eval(path, model_completion=True)
            require(
                z3.is_true(active) or z3.is_false(active), "unresolved execution path"
            )
            if z3.is_true(active):
                events.append(event)
        stack = list(self.stack)
        extra = {}
        if self.step is not None:
            stack.extend((self.step.loop, self.step.predicate))
            if self.step.clause is not None:
                events.append(
                    self.step.event(
                        self.phase, "aborted" if self.overflow else "failed"
                    )
                )
                index = model.eval(self.step.index, model_completion=True)
                require(
                    z3.is_int_value(index) and LO <= index.as_long() <= HI,
                    "invalid failing index",
                )
                extra["index"] = index.as_long()
        if self.adapter:
            extra["adapter"] = self.adapter
        if self.clause is not None:
            events.append(
                dict(
                    function=self.stack[-1],
                    phase=self.phase,
                    clause=self.clause,
                    outcome="aborted"
                    if self.overflow or self.adapter or self.step
                    else "failed",
                )
            )
        return dict(
            **extra,
            stack=stack,
            phase=self.phase,
            clause=self.step.clause if self.step else self.clause,
            overflow=self.overflow,
            events=events,
        )


class ScalarInput:
    def __init__(self, ty):
        value = z3.Int("param") if ty == "i64" else z3.Bool("param")
        self.symbols = [value]
        self.constraints = [value >= LO, value <= HI] if ty == "i64" else []
        self.term = Term(ty, value)

    def literal(self, values):
        return values[0]


class Lower:
    """Accumulate arithmetic faults only on paths evaluated by the interpreter."""

    def __init__(self, nodes, root):
        self.nodes = nodes
        self.stack = (root["id"],)
        self.phase, self.clause = "body", None
        self.events = []
        self.expanded = set()
        self.remaining = 512
        self.step = None
        self.range_facts = []
        self.text_choices = None
        self.path = z3.BoolVal(True)
        self.faults = []

    def branch(self, condition, node, env, ty):
        previous = self.path
        self.path = z3.And(previous, condition)
        try:
            return self.scalar(node, env, ty)
        finally:
            self.path = previous

    def fail_if(self, condition, overflow=None, *, adapter=None):
        fault = Fault(
            self.stack,
            self.phase,
            self.clause,
            overflow,
            tuple(self.events),
            self.step,
            adapter,
        )
        self.faults.append((condition, fault))

    def evaluate(self, node, env, phase):
        old = self.phase, self.clause
        self.phase = phase
        self.clause = None if phase == "body" else node["id"]
        result = self.expr(node, env)
        if phase != "body":
            require(
                result.kind == "bool" and len(self.events) < 64,
                "invalid or excessive contract events",
            )
            if phase == "ensures" or len(self.stack) > 1:
                self.fail_if(z3.And(self.path, z3.Not(result.value)))
            self.events.append(
                (
                    self.path,
                    dict(
                        function=self.stack[-1],
                        phase=phase,
                        clause=node["id"],
                        outcome="passed",
                    ),
                )
            )
        self.phase, self.clause = old
        return result

    def segment(self, node, env, phase):
        self.faults = []
        result = self.evaluate(node, env, phase)
        return result, self.faults

    def call(self, callee, args, env):
        require(
            self.phase == "body" and callee not in self.stack and len(self.stack) < 8,
            "recursive, deep or contract expression call",
        )
        return self.expand_call(callee, args, env)

    def expand_call(self, callee, args, env):
        target = self.nodes[callee]
        require(
            target["kind"] == "function"
            and target["ensures_graph"]
            and not target["effects"]
            and len(target["params"]) == len(args) == 1,
            "expected contracted unary helper",
        )
        local = {}
        # The argument executes in the caller, before the callee's requires.
        bind(local, target["params"][0], self.expr(args[0], env))
        self.expanded.add(callee)
        self.stack += (callee,)
        for pre in target["requires_graph"]:
            self.evaluate(pre, local, "requires")
        result = self.evaluate(target["body"], local, "body")
        bind(local, target["result"], result)
        for post in target["ensures_graph"]:
            self.evaluate(post, local, "ensures")
        self.stack = self.stack[:-1]
        return result

    def expr(self, node, env):
        self.remaining -= 1
        require(self.remaining >= 0, "record expression budget")
        item = self.lower(node, env)
        require(item.kind == node["type_id"], "record term type mismatch")
        return item

    def scalar(self, node, env, ty):
        item = self.expr(node, env)
        require(item.kind == ty, "unexpected scalar type")
        return item.value

    def byte_string(self, value):
        require(
            self.text_choices is not None
            and len(self.stack) == 1
            and self.step is None,
            "unsupported nested text operation",
        )
        return record_utf8.under_guard(
            record_utf8.field(value, self.text_choices), self.path
        )

    def text_operation(self, key, args, env):
        def read(index):
            return self.byte_string(self.scalar(args[index], env, "string"))

        def refuse(condition, domain, code):
            self.fail_if(
                z3.simplify(z3.And(self.path, condition)), adapter=(domain, code)
            )

        if key == "core.str.char-at" and len(args) == 2:
            view, offset = args
            require(
                view["kind"] == "byte_view"
                and view["operation"] == "core.string.as-str"
                and not view["place"]["projections"],
                "unsupported character access",
            )
            value = self.byte_string(env[view["place"]["root"]].value)
            index = self.scalar(offset, env, "usize")
            value = record_utf8.covered(value, self.path, end=index + 1)
            refuse(
                z3.Or(
                    index < 0,
                    index >= value.length,
                    z3.Not(record_utf8.boundary(value, index)),
                ),
                "semaprax.convert.v1",
                1,
            )
            return Term("char", record_utf8.character(value, index))

        require(args, "unsupported text operation")
        text = read(0)
        if key == "core.string.concat" and len(args) == 2:
            return Term(
                "string", record_utf8.join(text, read(1), self.path, self.range_facts)
            )
        if key == "core.string.find" and len(args) == 3:
            needle = read(1)
            start = self.scalar(args[2], env, "i64")
            text = record_utf8.covered(text, self.path, search=(needle.data, start))
            refuse(z3.Or(start < 0, start > text.length), "semaprax.text.v1", 1)
            return Term("i64", z3.IndexOf(text.data, needle.data, start))
        if key == "core.string.slice" and len(args) == 3:
            start = self.scalar(args[1], env, "i64")
            end = self.scalar(args[2], env, "i64")
            text = record_utf8.covered(text, self.path, end=end)
            refuse(
                z3.Or(start < 0, start > end, end > text.length), "semaprax.text.v1", 1
            )
            refuse(
                z3.Not(
                    z3.And(
                        record_utf8.boundary(text, start),
                        record_utf8.boundary(text, end),
                    )
                ),
                "semaprax.text.v1",
                2,
            )
            return Term(
                "string",
                record_utf8.Field(
                    end - start,
                    z3.SubString(text.data, start, end - start),
                    self.text_choices,
                ),
            )
        raise ValueError("unsupported text operation")

    def lower(self, n, env):
        k, ty = n["kind"], n["type_id"]
        if k == "place":
            item = env[n["place"]["root"]]
            for part in n["place"]["projections"]:
                require(
                    part["kind"] == "field" and isinstance(item.value, dict),
                    "unsupported projection",
                )
                item = item.value[part["field"]]
            return item
        if k == "block":
            local = dict(env)
            for statement in n["statements"]:
                require(statement["kind"] == "let", "only immutable bindings admitted")
                bind(local, statement["binding"], self.expr(statement["value"], local))
            return self.expr(n["tail"], local)
        if k == "usize":
            value = int(n["value"])
            require(0 <= value < 2**64, "unsupported usize literal")
            return Term("usize", z3.IntVal(value))
        if k == "char":
            value = n["value"]
            require(
                type(value) is int
                and 0 <= value <= 0x10FFFF
                and not 0xD800 <= value <= 0xDFFF,
                "invalid Unicode scalar",
            )
            return Term(
                "char",
                record_utf8.encode(chr(value))
                if self.text_choices is not None
                else z3.IntVal(value),
            )
        if k == "string":
            return Term("string", n["value"])
        if k in ("int32", "uint8"):
            kind = "i32" if k == "int32" else "u8"
            value = n["value"]
            require(
                type(value) is int
                and WIDTH_BOUNDS[kind][0] <= value <= WIDTH_BOUNDS[kind][1]
                and ty == kind,
                "invalid integer width literal",
            )
            return Term(kind, z3.IntVal(value))
        if k == "bool":
            require(type(n["value"]) is bool, "invalid boolean")
            return Term("bool", z3.BoolVal(n["value"]))
        if k == "int" or (
            k == "unary" and n["op"] == "-" and n["value"]["kind"] == "int"
        ):
            value = int(n["value"]) if k == "int" else -int(n["value"]["value"])
            require(-(2**63) <= value < 2**63, "signed literal out of range")
            return Term("i64", z3.IntVal(value))
        if k == "unary" and n["op"] == "-" and n["value"]["kind"] == "int32":
            value = n["value"]["value"]
            require(
                type(value) is int and 0 <= value < 2**31 and ty == "i32",
                "invalid i32 literal",
            )
            return Term("i32", z3.IntVal(-value))
        if k in ("float32", "float64"):
            return Term(ty, tuple_float.literal(n, ty))
        if k == "unary" and n["op"] == "-" and ty in tuple_float.KINDS:
            return Term(ty, z3.fpNeg(self.scalar(n["value"], env, ty)))
        if k == "unary" and n["op"] == "!":
            return Term("bool", z3.Not(self.scalar(n["value"], env, "bool")))
        if k == "construct_variant" and ty in OPTION:
            return Term(ty, record_results.construct(self, n, env, Term))
        if k == "construct_record":
            record = self.nodes[n["record"]]
            require(
                record["kind"] == "record"
                and record["type_id"] == ty
                and 1 <= len(record["fields"]) <= 8
                and not record.get("invariants"),
                "unsupported record constructor",
            )
            fields = {}
            for field in n["fields"]:
                name = field["field"]
                decl = self.nodes[name]
                require(
                    name not in fields
                    and decl["owner"] == record["id"]
                    and (
                        decl["type_id"] in SCALARS
                        or (
                            decl["type_id"] in TUPLE_ONLY
                            and tuple_layout(self.nodes, ty) is not None
                            and self.text_choices is None
                        )
                    ),
                    "expected unique scalar field",
                )
                value = self.expr(field["value"], env)
                require(value.kind == decl["type_id"], "field type mismatch")
                fields[name] = value
            require(sorted(fields) == sorted(record["fields"]), "missing record field")
            return Term(ty, fields)
        if k == "call":
            args = n["args"]
            if n["callee"] == "core.num.usize_from_i64":
                require(
                    len(args) == 1 and self.text_choices is not None,
                    "unsupported conversion",
                )
                value = self.scalar(args[0], env, "i64")
                self.fail_if(
                    z3.And(self.path, value < 0), adapter=("semaprax.convert.v1", 1)
                )
                return Term("usize", value)
            if n["callee"].startswith("quantifier:"):
                return range_contracts.expand(self, n, env)
            if n["callee"] in getattr(self.nodes, "ordinal_helpers", frozenset()):
                require(
                    len(args) == 2 and len(self.stack) == 1 and self.step is None,
                    "unsupported ordinal call",
                )
                view = args[0]
                require(
                    view["kind"] == "byte_view"
                    and view["operation"] == "core.string.as-str"
                    and not view["place"]["projections"],
                    "unsupported ordinal input",
                )
                text = self.byte_string(env[view["place"]["root"]].value)
                ordinal = self.scalar(args[1], env, "i64")
                decoded = record_utf8.decode(text.data, MAX_TEXT)
                require(decoded is not None, "unsupported symbolic ordinal text")
                result = z3.IntVal(-1)
                for index, character in reversed(list(enumerate(decoded))):
                    result = z3.If(ordinal == index, ord(character), result)
                self.expanded.add(n["callee"])
                return Term("i64", result)
            if n["callee"] in self.nodes:
                if len(args) == 2 and n["callee"].endswith(".string_ends_with"):
                    require(
                        len(self.stack) == 1
                        and not any(
                            op in self.nodes
                            for op in (
                                "core.string.from_str",
                                "core.string.find",
                                "core.string.len",
                            )
                        )
                        and record_suffix.is_suffix_helper(self.nodes[n["callee"]]),
                        "unsupported suffix helper",
                    )
                    view, pattern = args
                    require(
                        view["kind"] == "byte_view"
                        and view["operation"] == "core.string.as-str"
                        and not view["place"]["projections"]
                        and pattern["kind"] == "borrowed_utf8_literal",
                        "unsupported suffix arguments",
                    )
                    text = env[view["place"]["root"]].value
                    require(
                        isinstance(text, record_utf8.Field), "unsupported suffix input"
                    )
                    self.expanded.add(n["callee"])
                    return Term("bool", text.ends(pattern["value"]))
                return self.call(n["callee"], args, env)
            if n["callee"] == "core.string.contains" and len(args) == 2:
                text, needle = (self.scalar(arg, env, "string") for arg in args)
                require(
                    len(self.stack) == 1 and isinstance(text, record_utf8.Field),
                    "unsupported text search",
                )
                return Term("bool", text.contains(needle))
            if n["callee"] in record_utf8.OPERATIONS:
                return self.text_operation(n["callee"], args, env)
            if n["callee"] == "core.string.starts_with" and len(args) == 2:
                text, prefix = (self.scalar(arg, env, "string") for arg in args)
                require(isinstance(text, TEXT_TYPES), "expected a record string")
                return Term("bool", text.starts(prefix))
            require(
                n["callee"] == "core.string.len" and len(args) == 1, "unsupported call"
            )
            text = self.scalar(args[0], env, "string")
            size = (
                text.length
                if isinstance(text, TEXT_TYPES)
                else z3.IntVal(len(text.encode()))
            )
            return Term("i64", size)
        if k == "binary":
            op = n["op"]
            a = self.expr(n["left"], env)
            if op in ("&&", "||"):
                require(a.kind == "bool", "boolean operand required")
                take = a.value if op == "&&" else z3.Not(a.value)
                right = self.branch(take, n["right"], env, "bool")
                return Term("bool", (z3.And if op == "&&" else z3.Or)(a.value, right))
            b = self.expr(n["right"], env)
            if a.kind == b.kind and a.kind in tuple_float.KINDS:
                return Term(*tuple_float.binary(op, a.kind, a.value, b.value))
            if a.kind == b.kind == "char":
                require(
                    a.value.sort() == b.value.sort() and op in COMPARE,
                    "unsupported character comparison",
                )
                require(
                    z3.is_int(a.value) or op in ("==", "!="),
                    "unsupported character ordering",
                )
                return Term("bool", COMPARE[op](a.value, b.value))
            if a.kind == b.kind == "string" and op in ("==", "!="):
                if self.text_choices is not None and len(self.stack) == 1:
                    left, right = self.byte_string(a.value), self.byte_string(b.value)
                    return Term("bool", COMPARE[op](left.data, right.data))
                text, literal = (
                    (a.value, b.value)
                    if isinstance(a.value, TEXT_TYPES)
                    else (b.value, a.value)
                )
                require(
                    isinstance(text, TEXT_TYPES) and isinstance(literal, str),
                    "compare one field with a text literal",
                )
                equal = z3.And(
                    text.starts(literal), text.length == len(literal.encode())
                )
                return Term("bool", equal if op == "==" else z3.Not(equal))
            require(
                a.kind == b.kind and a.kind in (*SCALARS, "i32", "u8", "usize"),
                "non-scalar operands",
            )
            if op in OPS:
                require(a.kind in WIDTH_BOUNDS, "integer arithmetic required")
                operation, code = OPS[op]
                result = operation(a.value, b.value)
                lo, hi = WIDTH_BOUNDS[a.kind]
                overflow = z3.And(self.path, z3.Or(result < lo, result > hi))
                self.fail_if(overflow, code)
                return Term(a.kind, result)
            require(
                op in COMPARE and (a.kind in WIDTH_BOUNDS or op in ("==", "!=")),
                "unsupported binary operation",
            )
            return Term("bool", COMPARE[op](a.value, b.value))
        if k == "if" and (layout := tuple_layout(self.nodes, ty)):
            # Lower each arm as a whole once. The path guard controls all of
            # its faults and contract events before merging individual fields.
            test = self.scalar(n["condition"], env, "bool")
            decision = z3.simplify(test)
            if z3.is_true(decision) or z3.is_false(decision):
                return self.expr(n["then" if z3.is_true(decision) else "else"], env)
            left = self.branch(test, n["then"], env, ty)
            right = self.branch(z3.Not(test), n["else"], env, ty)
            result = {}
            for field in layout:
                key = field["id"]
                require(
                    left[key].kind == right[key].kind == field["type_id"],
                    "tuple branch mismatch",
                )
                result[key] = Term(
                    field["type_id"], z3.If(test, left[key].value, right[key].value)
                )
            return Term(ty, result)
        owned = record_results.joinable(ty, self.text_choices)
        if k == "if" and owned:
            test = self.scalar(n["condition"], env, "bool")
            left = self.branch(test, n["then"], env, ty)
            right = self.branch(z3.Not(test), n["else"], env, ty)
            return Term(
                ty, record_results.join(ty, test, left, right, self.text_choices)
            )
        if k == "if" and (
            ty in SCALARS or (ty in TUPLE_ONLY and self.text_choices is None)
        ):
            test = self.scalar(n["condition"], env, "bool")
            return Term(
                ty,
                z3.If(
                    test,
                    self.branch(test, n["then"], env, ty),
                    self.branch(z3.Not(test), n["else"], env, ty),
                ),
            )
        if k == "match" and (
            owned or ty in SCALARS or (ty in TUPLE_ONLY and self.text_choices is None)
        ):
            return self.match(n, env)
        raise ValueError(f"unsupported record expression {k}")

    def match(self, n, env):
        item = self.expr(n["scrutinee"], env)
        arms, ty = n["arms"], n["type_id"]
        require(
            n["exhaustive"] is True and all("guard" not in a for a in arms),
            "unguarded exhaustive match required",
        )
        if isinstance(item.value, dict):
            require(len(arms) == 1, "one record pattern required")
            p = arms[0]["pattern"]
            require(
                p["kind"] == "record_pattern"
                and self.nodes[p["record"]]["type_id"] == item.kind
                and p["record_type_id"] == item.kind
                and sorted(f["field"] for f in p["fields"]) == sorted(item.value),
                "record pattern mismatch",
            )
            local = dict(env)
            for f in p["fields"]:
                pat = f["pattern"]
                require(
                    pat["kind"] == "binding_pattern", "direct field binding required"
                )
                bind(local, pat["binding"], item.value[f["field"]])
            return self.expr(arms[0]["value"], local)
        require(item.kind in OPTION and len(arms) == 2, "Option match required")
        tag, payload = item.value
        branches = {}
        for arm in arms:
            p, local = arm["pattern"], dict(env)
            case = p["case"]
            require(
                p["kind"] == "variant_pattern"
                and p["variant"] == "core.option"
                and case not in branches,
                "invalid Option pattern",
            )
            if case == "core.option.some":
                require(
                    len(p["fields"]) == 1
                    and p["fields"][0]["field"] == "core.option.some.value",
                    "Some payload required",
                )
                bind(local, p["fields"][0]["binding"], payload)
            else:
                require(
                    case == "core.option.none" and not p["fields"], "None case required"
                )
            branches[case] = self.branch(
                tag if case == "core.option.some" else z3.Not(tag),
                arm["value"],
                local,
                ty,
            )
        some, none = branches["core.option.some"], branches["core.option.none"]
        return Term(ty, record_results.join(ty, tag, some, none, self.text_choices))


def tuple_layout(nodes, ty):
    """Recognize the canonical Tuple v1 record, including the ordinal field IDs."""
    if ty in SCALARS:
        return None
    rows = [r for r in nodes.values() if r["kind"] == "record" and r["type_id"] == ty]
    if len(rows) != 1:
        return None
    row = rows[0]
    if (
        not row["persistent"]
        or row["identity_origin"] != "explicit"
        or row.get("invariants")
        or not 2 <= len(row["fields"]) <= 4
    ):
        return None
    fields = [nodes[f] for f in row["fields"]]
    for i, (field, name) in enumerate(
        zip(fields, ("first", "second", "third", "fourth"))
    ):
        if (
            field["kind"] != "field"
            or field["type_id"] not in TUPLE_SCALARS
            or field["owner"] != row["id"]
            or type(field["index"]) is not int
            or field["index"] != i
            or field["name"] != name
            or field["id"] != row["id"] + "." + name
            or not field["persistent"]
            or field["identity_origin"] != "explicit"
        ):
            return None
    kinds = [f["type_id"] for f in fields]
    if (
        row["name"] != "Tuple" + "".join(k.capitalize() for k in kinds)
        or not row["id"].endswith(".tuple_" + "_".join(kinds))
        or ty != f"nominal:{len(row['id'].encode())}:{row['id']}:0:"
    ):
        return None
    return fields


def supported_signature(nodes, node):
    if len(node["params"]) != 1:
        return False
    if node["return_type_id"] in SCALARS or record_results.supported(nodes, node):
        return True
    param = node["params"][0]
    return (
        node["result"]["ownership_mode"] == param["ownership_mode"] == "value"
        and tuple_layout(nodes, node["return_type_id"]) is not None
        and (
            param["type_id"] in SCALARS
            or tuple_layout(nodes, param["type_id"]) is not None
        )
    )


def tuple_prediction(nodes, result, evaluate):
    layout = tuple_layout(nodes, result.kind)
    require(
        layout and set(result.value) == {f["id"] for f in layout},
        "tuple result layout changed",
    )
    fields = []
    for field in layout:
        item = result.value[field["id"]]
        require(item.kind == field["type_id"], "tuple element type changed")
        value = evaluate(item.value)
        if item.kind == "bool":
            require(
                z3.is_true(value) or z3.is_false(value), "nonconcrete tuple boolean"
            )
            text = "true" if z3.is_true(value) else "false"
        elif item.kind == "char":
            require(z3.is_int_value(value), "nonconcrete tuple character")
            text = char_literal(value.as_long())
        elif item.kind in ("i32", "u8", "usize"):
            require(z3.is_int_value(value), "nonconcrete tuple integer")
            text = width_literal(item.kind, value.as_long())
        elif item.kind in tuple_float.KINDS:
            text = tuple_float.read(item.value, evaluate, item.kind)
        else:
            require(
                z3.is_int_value(value) and LO <= value.as_long() <= HI,
                "nonconcrete tuple integer",
            )
            text = str(value.as_long())
        fields.append(dict(id=field["id"], value=text))
    return dict(tuple=result.kind, fields=fields)


def proof_input(nodes, node, *, exact=False):
    params, pre, post = node["params"], node["requires_graph"], node["ensures_graph"]
    require(
        node["persistent"]
        and node["identity_origin"] == "explicit"
        and supported_signature(nodes, node)
        and not node["effects"]
        and len(pre) <= body_proof.MAX_CLAUSES
        and 0 < len(post) <= body_proof.MAX_CLAUSES,
        f"unsupported record signature or calls in {node['id']}",
    )
    param = params[0]
    layout = tuple_layout(nodes, node["return_type_id"])
    require(
        not exact
        or layout is None
        or all(field["type_id"] not in TUPLE_ONLY for field in layout),
        "unsupported tuple/text model combination",
    )
    if param["type_id"] in SCALARS:
        inputs = ScalarInput(param["type_id"])
    else:
        inputs = Input(nodes, param, literals(node), exact=exact)
    return inputs


def prove(compiler, binary, data, nodes, node, group=None):
    params, pre, post = node["params"], node["requires_graph"], node["ensures_graph"]
    param = params[0]
    owned = record_results.admitted(node["return_type_id"])
    # A length and prefix never identify a returned string. Keep all its bytes.
    exact = record_utf8.needs_bytes(node, nodes) or (
        owned and record_results.textual(node["return_type_id"])
    )
    inputs = proof_input(nodes, node, exact=exact)
    if isinstance(inputs, Input):
        import record_induction

        sites = list(record_induction.calls(node["body"]))
        if group or any(site.get("callee") == node["id"] for site in sites):
            require(not owned, "unsupported recursive Option or text result")
            require(not exact, "unsupported recursive text search")
            return record_induction.prove(
                compiler, binary, data, nodes, node, inputs, sites, group
            )
    lower = Lower(nodes, node)
    if exact:
        require(isinstance(inputs, Input), "unsupported scalar text operation")
        lower.text_choices = inputs.choices
    env = {param["id"]: inputs.term}
    lower.range_facts.extend(inputs.constraints)
    guards = []
    for condition in pre:
        guard, faults = lower.segment(condition, env, "requires")
        guards.append((guard, faults))
        # A later precondition can use facts established on entry to it.
        # It cannot justify a range that already ran in an earlier clause.
        lower.range_facts.extend(z3.Not(f) for f, _ in faults)
        lower.range_facts.append(guard.value)
    body, body_faults = lower.segment(node["body"], env, "body")
    bind(env, node["result"], body)
    clauses = [lower.segment(x, env, "ensures") for x in post]
    row = dict(
        id=node["id"],
        status="incomplete",
        proved=0,
        clauses=len(clauses),
        arithmetic_checks=0,
        expanded=sorted(lower.expanded),
    )
    if exact:
        row["text_model"] = "utf8_bytes"
    if owned:
        ty = node["return_type_id"]
        row["owned_result"] = dict(
            type_id=ty, tag=ty in OPTION, payload=OPTION.get(ty, ty)
        )
    tuple_fields = tuple_layout(nodes, node["return_type_id"])
    if tuple_fields:
        row["tuple_result"] = dict(
            type_id=node["return_type_id"],
            fields=[dict(id=f["id"], type_id=f["type_id"]) for f in tuple_fields],
        )
    layouts = (tuple_fields, tuple_layout(nodes, param["type_id"]))
    if any(f["type_id"] in tuple_float.KINDS for fs in layouts for f in fs or ()):
        row["float_model"] = tuple_float.MODEL
    domain = list(inputs.constraints)

    def check(faults):
        if not faults:
            return None
        if any(fault.overflow is not None for _, fault in faults):
            row["arithmetic_checks"] += 1
        state, values, failure = solve(domain, inputs.symbols, faults)
        if state == "unknown":
            return dict(row, reason="solver_unknown")
        if state == "unsat":
            return None
        require(state == "sat" and failure, "missing failure evidence")
        argument = inputs.literal(values)
        if argument is None or len(argument.encode()) > 4096:
            return dict(row, reason="witness_limit")
        evidence = record_replay.replay(
            compiler,
            binary,
            data,
            node,
            argument,
            dependencies=[nodes[key] for key in row["expanded"]],
            **(dict(tuple_fields=tuple_fields) if tuple_fields else {}),
            **failure,
        )
        return dict(
            row, status="refuted", witness=dict(argument=argument, replay=evidence)
        )

    for guard, faults in guards:
        failure = check(faults)
        if failure:
            return failure
        domain.append(guard.value)
    state, _, _ = solve(domain, inputs.symbols)
    if state != "sat":
        return dict(
            row, reason="empty_domain" if state == "unsat" else "solver_unknown"
        )
    failure = check(body_faults)
    if failure:
        return failure
    for _, faults in clauses:
        failure = check(faults)
        if failure:
            return failure
        row["proved"] += 1
    return dict(row, status="proved")


def generate(compiler, source, tool_ids, unique_result=None, record_ranks=None):
    import record_induction

    files = [
        __file__,
        record_induction.__file__,
        record_replay.__file__,
        record_results.__file__,
        record_suffix.__file__,
        record_utf8.__file__,
        tuple_float.__file__,
        float_replay.__file__,
        range_contracts.__file__,
        range_contracts.range_shape.__file__,
    ]
    if unique_result is not None:
        import record_unique

        files.append(record_unique.__file__)

    def tools():
        ids = tool_ids()
        for filename in files:
            path = Path(filename).resolve()
            ids["review"][path.name] = regression.file_digest(path)
        return ids

    before = tools()
    data = review.read(source, review.MAX_SOURCE)
    raw, binary = review.compile_snapshot(compiler, data)
    report = analyze(compiler, data, raw, binary, before, unique_result, record_ranks)
    require(
        tools() == before
        and regression.file_digest(compiler) == binary
        and review.read(source, review.MAX_SOURCE) == data,
        "source or tool drift",
    )
    return report


class OrdinalNodes(dict):
    ordinal_helpers = frozenset()


def authenticate_ordinals(compiler, binary, data, nodes):
    helpers = [
        node
        for node in nodes.values()
        if node.get("kind") == "function" and node.get("name") == "string_scalar_at"
    ]
    if not helpers:
        return nodes
    match = re.match(rb"\s*module\s+([A-Za-z_][A-Za-z0-9_.]*)\s*;", data)
    require(match is not None and len(helpers) == 1, "unsupported ordinal helper")
    module = match.group(1).decode("ascii")
    # Include the owned match and borrowed view to request the same
    # compiler loan-plan schema. Compare the entire helper including its plan.
    reference = (
        f"module {module};\n"
        '@id("proof.ordinal.doc") record Doc { @id("proof.ordinal.text") text: string, }\n'
        '@id("proof.ordinal.reference") fn probe(d: own Doc)->i64 '
        "{ match own d { Doc { text } => string_scalar_at(string_as_str(text), 0), } }\n"
        '@id("app.main") fn main()->i64 { 0 }\n'
    ).encode()
    wire, found = review.compile_snapshot(compiler, reference, expected_compiler=binary)
    graph = review.decode(wire)
    expected = [
        n
        for n in graph["nodes"]
        if n.get("kind") == "function" and n.get("name") == "string_scalar_at"
    ]
    require(
        found == binary
        and len(expected) == 1
        and review.encode(expected[0]) == review.encode(helpers[0]),
        "unsupported ordinal helper identity or body",
    )
    result = OrdinalNodes(nodes)
    result.ordinal_helpers = frozenset([helpers[0]["id"]])
    return result


def analyze(compiler, data, raw, binary, before, unique_result=None, record_ranks=None):
    """Use one checked snapshot for both profile selection and verification."""
    if unique_result is not None:
        import record_unique

    graph = review.decode(raw)
    require(
        graph["schema"]
        in (
            "semaprax.graph.v10",
            "semaprax.graph.v15",
            "semaprax.graph.v17",
            "semaprax.graph.v21",
            "semaprax.graph.v22",
            "semaprax.graph.v69",
            "semaprax.graph.v77",
        )
        and graph["view"] == {"kind": "module"}
        and not graph["permits"],
        "pure record module required",
    )
    nodes = {n["id"]: n for n in graph["nodes"]}
    require(
        len(nodes) == len(graph["nodes"])
        and all(
            n["kind"]
            in ("record", "field", "function", "variant", "variant_case", "case_field")
            for n in nodes.values()
        ),
        "unsupported declaration",
    )
    nodes = authenticate_ordinals(compiler, binary, data, nodes)
    functions = [n for n in nodes.values() if n["kind"] == "function"]
    if graph["schema"] == "semaprax.graph.v69":
        require(
            any("core.str.char-at" in n["calls"] for n in functions)
            or any(
                len(n["params"]) == 1
                and record_results.textual(n["return_type_id"])
                and record_results.supported(nodes, n)
                for n in functions
            ),
            "unsupported owned-text loan graph",
        )
    if graph["schema"] == "semaprax.graph.v77":
        require(
            any(
                n["id"].endswith(".string_ends_with")
                and record_suffix.is_suffix_helper(n)
                for n in functions
            ),
            "unsupported record text graph",
        )
    helpers = {n["id"] for n in functions if n["id"].startswith("quantifier:")}
    require(
        graph["schema"] != "semaprax.graph.v15" or helpers, "expected quantified graph"
    )
    targets = [
        n
        for n in functions
        if n["id"] not in helpers and (n["ensures_graph"] or n["requires_graph"])
    ]
    require(
        0 < len(targets) <= len(functions) <= prove_body.MAX_FUNCTIONS
        and sum(1 + len(n["ensures_graph"]) for n in targets)
        <= prove_body.MAX_OBLIGATIONS,
        "invalid record obligation count",
    )
    require(
        unique_result is None or any(n["id"] == unique_result for n in targets),
        "expected one contracted root for uniqueness",
    )
    extra = {}
    try:
        import record_induction

        groups = record_induction.groups(nodes, targets, record_ranks)
        rows = [
            prove(compiler, binary, data, nodes, n, groups.get(n["id"]))
            for n in targets
        ]
        record_induction.discharge(rows, groups)
        # Only helper pairs actually validated and expanded by a proved
        # or refuted root can be omitted from the top-level inventory.
        used = {key for row in rows for key in row["expanded"]}
        require(helpers <= used, "unverified quantifier helper")
        if unique_result is not None:
            require(
                nodes[unique_result]["return_type_id"] in SCALARS
                or tuple_layout(nodes, nodes[unique_result]["return_type_id"])
                is not None,
                "unsupported tuple uniqueness",
            )
            extra["uniqueness"] = record_unique.check(
                nodes, nodes[unique_result], all(r["status"] == "proved" for r in rows)
            )
    except (z3.Z3Exception, IndexError, StopIteration) as error:
        raise ValueError("record proof refused") from error
    statuses = {row["status"] for row in rows}
    if unique_result is not None and statuses == {"proved"}:
        statuses = {
            {"ambiguous": "refuted", "unique": "proved", "unknown": "incomplete"}[
                extra["uniqueness"]["status"]
            ]
        }
    return dict(
        **extra,
        schema="semaprax.record-contracts.v1",
        engine="record_contracts",
        authority="none",
        scope=dict(
            checked="functions_with_contracts",
            excluded=[
                n["id"]
                for n in functions
                if n["id"] not in helpers
                and not n["ensures_graph"]
                and not n["requires_graph"]
            ],
        ),
        status="refuted"
        if "refuted" in statuses
        else "incomplete"
        if "incomplete" in statuses
        else "proved",
        runtime_limits_proved=False,
        functions=rows,
        templates=[],
        tools=before,
        compiler=binary,
        source=review.digest(data),
        graph=review.digest(raw),
        revision=graph["revision"],
        limits=dict(
            timeout_ms=body_proof.TIMEOUT_MS,
            rlimit=body_proof.RESOURCE_LIMIT,
            witness_text_bytes=MAX_TEXT,
            **(
                {"float_rlimit": tuple_float.RESOURCE_LIMIT}
                if any("float_model" in row for row in rows)
                else {}
            ),
        ),
    )
