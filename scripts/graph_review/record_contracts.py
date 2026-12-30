"""Symbolic proofs for checked expressions over typed, flat record inputs."""

from dataclasses import dataclass
from pathlib import Path
import operator

import prove_body
import record_replay
import regression
import review
from regression import require


# Imported only after prove_body.tool_ids has selected the installed Z3 library.
import body_proof
import z3

OPTION = {
    f"nominal:11:core.option:1:{len(t)}:{t}": t for t in ("bool", "i64", "string")
}
SCALARS = ("bool", "i64")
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


def solve(conditions, symbols, faults=()):
    """Reason over integers with explicit machine bounds at each operation."""
    solver = z3.Tactic("smt").solver()
    solver.set(
        timeout=body_proof.TIMEOUT_MS, rlimit=body_proof.RESOURCE_LIMIT, random_seed=0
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
        value = model.eval(symbol, model_completion=True)
        if z3.is_true(value) or z3.is_false(value):
            values.append("true" if z3.is_true(value) else "false")
        elif z3.is_int_value(value) and LO <= value.as_long() <= HI:
            values.append(str(value.as_long()))
        else:
            return "unknown", None, None
    # Children precede their parents and the left operand precedes the
    # right. Once a fault is selected later symbolic values have no force.
    for condition, code in faults:
        hit = model.eval(condition, model_completion=True)
        if z3.is_true(hit):
            return "sat", values, code
        if not z3.is_false(hit):
            return "unknown", None, None
    require(not faults, "overflow model missing fault")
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
            if item.get("kind") == "string":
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


def quoted(choices, index, length):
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
    value = prefix + pad * extra

    def escape(c):
        return c if c.isprintable() and c not in ('"', "\\") else f"\\u{{{ord(c):x}}}"

    return '"' + "".join(map(escape, value)) + '"'


class Input:
    """Each field has its own payload. An absent option hides that payload."""

    def __init__(self, nodes, param, choices):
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
            require(primitive in (*SCALARS, "string"), "unsupported record field")
            present = z3.Bool(f"present_{i}") if ty in OPTION else None
            if present is not None:
                self.symbols.append(present)
            name = f"field_{i}"
            value = z3.Bool(name) if primitive == "bool" else z3.Int(name)
            if primitive != "bool":
                self.constraints.extend((value >= LO, value <= HI))
            self.symbols.append(value)
            if primitive == "string":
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
            rank = int(next(values)) if kind == "string" else None
            if not present:
                value = "None"
            else:
                if kind == "string":
                    if not 0 <= int(payload) <= MAX_TEXT:
                        return None
                    payload = quoted(self.choices, rank, int(payload))
                value = f"Some({payload})" if optional else payload
            parts.append(f"{name}: {value}")
        return self.row["name"] + " { " + ", ".join(parts) + " }"


def bind(env, binding, term):
    key = binding["id"]
    require(key not in env and term.kind == binding["type_id"], "invalid value binding")
    env[key] = term


class Lower:
    """Accumulate arithmetic faults only on paths evaluated by the interpreter."""

    def __init__(self, inputs):
        self.inputs = inputs
        self.remaining = 512
        self.path = z3.BoolVal(True)
        self.faults = []

    def branch(self, condition, node, env, ty):
        previous = self.path
        self.path = z3.And(previous, condition)
        try:
            return self.scalar(node, env, ty)
        finally:
            self.path = previous

    def segment(self, node, env, ty):
        self.faults = []
        value = self.scalar(node, env, ty)
        return value, self.faults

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

    def lower(self, n, env):
        k, ty = n["kind"], n["type_id"]
        if k == "place":
            item = env[n["place"]["root"]]
            for part in n["place"]["projections"]:
                require(
                    part["kind"] == "field" and item.kind == self.inputs.term.kind,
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
        if k == "string":
            return Term("string", n["value"])
        if k == "bool":
            require(type(n["value"]) is bool, "invalid boolean")
            return Term("bool", z3.BoolVal(n["value"]))
        if k == "int" or (
            k == "unary" and n["op"] == "-" and n["value"]["kind"] == "int"
        ):
            value = int(n["value"]) if k == "int" else -int(n["value"]["value"])
            require(-(2**63) <= value < 2**63, "signed literal out of range")
            return Term("i64", z3.IntVal(value))
        if k == "unary" and n["op"] == "!":
            return Term("bool", z3.Not(self.scalar(n["value"], env, "bool")))
        if k == "call":
            args = n["args"]
            if n["callee"] == "core.string.starts_with" and len(args) == 2:
                text, prefix = (self.scalar(arg, env, "string") for arg in args)
                require(isinstance(text, Text), "expected a record string")
                return Term("bool", text.starts(prefix))
            require(
                n["callee"] == "core.string.len" and len(args) == 1, "unsupported call"
            )
            text = self.scalar(args[0], env, "string")
            size = (
                text.length if isinstance(text, Text) else z3.IntVal(len(text.encode()))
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
            if a.kind == b.kind == "string" and op in ("==", "!="):
                text, literal = (
                    (a.value, b.value)
                    if isinstance(a.value, Text)
                    else (b.value, a.value)
                )
                require(
                    isinstance(text, Text) and isinstance(literal, str),
                    "compare one field with a text literal",
                )
                equal = z3.And(
                    text.starts(literal), text.length == len(literal.encode())
                )
                return Term("bool", equal if op == "==" else z3.Not(equal))
            require(a.kind == b.kind and a.kind in SCALARS, "non-scalar operands")
            if op in OPS:
                require(a.kind == "i64", "signed arithmetic required")
                operation, code = OPS[op]
                result = operation(a.value, b.value)
                overflow = z3.And(self.path, z3.Or(result < LO, result > HI))
                self.faults.append((overflow, code))
                return Term("i64", result)
            require(
                op in COMPARE and (a.kind == "i64" or op in ("==", "!=")),
                "unsupported binary operation",
            )
            return Term("bool", COMPARE[op](a.value, b.value))
        if k == "if" and ty in SCALARS:
            test = self.scalar(n["condition"], env, "bool")
            return Term(
                ty,
                z3.If(
                    test,
                    self.branch(test, n["then"], env, ty),
                    self.branch(z3.Not(test), n["else"], env, ty),
                ),
            )
        if k == "match" and ty in SCALARS:
            return self.match(n, env)
        raise ValueError(f"unsupported record expression {k}")

    def match(self, n, env):
        item = self.expr(n["scrutinee"], env)
        arms, ty = n["arms"], n["type_id"]
        require(
            n["exhaustive"] is True and all("guard" not in a for a in arms),
            "unguarded exhaustive match required",
        )
        if item.kind == self.inputs.term.kind:
            require(len(arms) == 1, "one record pattern required")
            p = arms[0]["pattern"]
            require(
                p["kind"] == "record_pattern"
                and p["record"] == self.inputs.row["id"]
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
        return Term(
            ty, z3.If(tag, branches["core.option.some"], branches["core.option.none"])
        )


def prove(compiler, binary, data, nodes, node):
    params, pre, post = node["params"], node["requires_graph"], node["ensures_graph"]
    require(
        node["persistent"]
        and node["identity_origin"] == "explicit"
        and len(params) == 1
        and node["return_type_id"] in SCALARS
        and not node["effects"]
        and set(node["calls"]) <= {"core.string.len", "core.string.starts_with"}
        and len(pre) <= body_proof.MAX_CLAUSES
        and 0 < len(post) <= body_proof.MAX_CLAUSES,
        f"unsupported record signature or calls in {node['id']}",
    )
    inputs = Input(nodes, params[0], literals(node))
    lower = Lower(inputs)
    env = {params[0]["id"]: inputs.term}
    guards = [lower.segment(x, env, "bool") for x in pre]
    body, body_faults = lower.segment(node["body"], env, node["return_type_id"])
    bind(env, node["result"], Term(node["return_type_id"], body))
    clauses = [lower.segment(x, env, "bool") for x in post]
    row = dict(
        id=node["id"],
        status="incomplete",
        proved=0,
        clauses=len(clauses),
        arithmetic_checks=0,
    )
    domain = list(inputs.constraints)

    def witness(values, phase, clause, code):
        argument = inputs.literal(values)
        if argument is None or len(argument.encode()) > 4096:
            return dict(row, reason="witness_limit")
        evidence = record_replay.replay(
            compiler,
            binary,
            data,
            node,
            argument,
            phase=phase,
            clause=clause,
            overflow=code,
        )
        return dict(
            row, status="refuted", witness=dict(argument=argument, replay=evidence)
        )

    def check_arithmetic(faults, phase, clause=None):
        if not faults:
            return None
        row["arithmetic_checks"] += 1
        state, values, code = solve(domain, inputs.symbols, faults)
        if state == "unknown":
            return dict(row, reason="solver_unknown")
        if state == "sat":
            return witness(values, phase, clause, code)
        return None

    for clause, (guard, faults) in zip(pre, guards, strict=True):
        failure = check_arithmetic(faults, "requires", clause["id"])
        if failure:
            return failure
        domain.append(guard)
    state, _, _ = solve(domain, inputs.symbols)
    if state != "sat":
        return dict(
            row, reason="empty_domain" if state == "unsat" else "solver_unknown"
        )
    failure = check_arithmetic(body_faults, "body")
    if failure:
        return failure
    for clause, (predicate, faults) in zip(post, clauses, strict=True):
        failure = check_arithmetic(faults, "ensures", clause["id"])
        if failure:
            return failure
        state, values, _ = solve([*domain, z3.Not(predicate)], inputs.symbols)
        if state == "unknown":
            return dict(row, reason="solver_unknown")
        if state == "sat":
            return witness(values, "ensures", clause["id"], None)
        row["proved"] += 1
    return dict(row, status="proved")


def generate(compiler, source, tool_ids):
    def tools():
        ids = tool_ids()
        for filename in (__file__, record_replay.__file__):
            path = Path(filename).resolve()
            ids["review"][path.name] = regression.file_digest(path)
        return ids

    before = tools()
    data = review.read(source, review.MAX_SOURCE)
    raw, binary = review.compile_snapshot(compiler, data)
    graph = review.decode(raw)
    require(
        graph["schema"]
        in ("semaprax.graph.v10", "semaprax.graph.v21", "semaprax.graph.v22")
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
    functions = [n for n in nodes.values() if n["kind"] == "function"]
    targets = [n for n in functions if n["ensures_graph"] or n["requires_graph"]]
    require(
        0 < len(targets) <= len(functions) <= prove_body.MAX_FUNCTIONS
        and sum(1 + len(n["ensures_graph"]) for n in targets)
        <= prove_body.MAX_OBLIGATIONS,
        "invalid record obligation count",
    )
    try:
        rows = [prove(compiler, binary, data, nodes, n) for n in targets]
    except (z3.Z3Exception, IndexError, StopIteration) as error:
        raise ValueError("record proof refused") from error
    require(
        tools() == before
        and regression.file_digest(compiler) == binary
        and review.read(source, review.MAX_SOURCE) == data,
        "source or tool drift",
    )
    statuses = {row["status"] for row in rows}
    return dict(
        schema="semaprax.record-contracts.v1",
        engine="record_contracts",
        authority="none",
        scope=dict(
            checked="functions_with_contracts",
            excluded=[
                n["id"]
                for n in functions
                if not n["ensures_graph"] and not n["requires_graph"]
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
        ),
    )
