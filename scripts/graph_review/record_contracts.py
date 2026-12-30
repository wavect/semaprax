"""Symbolic proofs for total expressions over typed, flat record inputs."""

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


@dataclass(frozen=True)
class Term:
    kind: str
    value: object


class Input:
    """Each field has its own payload. An absent option hides that payload."""

    def __init__(self, nodes, param):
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
            value = z3.Bool(name) if primitive == "bool" else z3.BitVec(name, 64)
            if primitive == "string":
                # Only byte length is observable. Every such length can
                # be represented by an ASCII string in the value model.
                self.constraints.append(value >= 0)
            self.symbols.append(value)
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
            if not present:
                value = "None"
            else:
                if kind == "string":
                    if not 0 <= int(payload) <= MAX_TEXT:
                        return None
                    payload = '"' + "x" * int(payload) + '"'
                value = f"Some({payload})" if optional else payload
            parts.append(f"{name}: {value}")
        return self.row["name"] + " { " + ", ".join(parts) + " }"


def bind(env, binding, term):
    key = binding["id"]
    require(key not in env and term.kind == binding["type_id"], "invalid value binding")
    env[key] = term


class Lower:
    """Total nodes only, so no eager symbolic branch can hide a runtime trap."""

    def __init__(self, inputs):
        self.inputs = inputs
        self.remaining = 512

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
        if k == "bool":
            require(type(n["value"]) is bool, "invalid boolean")
            return Term("bool", z3.BoolVal(n["value"]))
        if k == "int" or (
            k == "unary" and n["op"] == "-" and n["value"]["kind"] == "int"
        ):
            value = int(n["value"]) if k == "int" else -int(n["value"]["value"])
            require(-(2**63) <= value < 2**63, "signed literal out of range")
            return Term("i64", z3.BitVecVal(value, 64))
        if k == "unary" and n["op"] == "!":
            return Term("bool", z3.Not(self.scalar(n["value"], env, "bool")))
        if k == "call":
            require(
                n["callee"] == "core.string.len" and len(n["args"]) == 1,
                "unsupported call",
            )
            return Term("i64", self.scalar(n["args"][0], env, "string"))
        if k == "binary":
            a, b = self.expr(n["left"], env), self.expr(n["right"], env)
            op = n["op"]
            require(a.kind == b.kind and a.kind in SCALARS, "non-scalar comparison")
            if op in ("&&", "||") and a.kind == "bool":
                return Term("bool", (z3.And if op == "&&" else z3.Or)(a.value, b.value))
            require(
                op in COMPARE and (a.kind == "i64" or op in ("==", "!=")),
                "unsupported binary operation",
            )
            return Term("bool", COMPARE[op](a.value, b.value))
        if k == "if" and ty in SCALARS:
            return Term(
                ty,
                z3.If(
                    self.scalar(n["condition"], env, "bool"),
                    self.scalar(n["then"], env, ty),
                    self.scalar(n["else"], env, ty),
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
            branches[case] = self.scalar(arm["value"], local, ty)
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
        and set(node["calls"]) <= {"core.string.len"}
        and len(pre) <= body_proof.MAX_CLAUSES
        and 0 < len(post) <= body_proof.MAX_CLAUSES,
        f"unsupported record signature or calls in {node['id']}",
    )
    inputs = Input(nodes, params[0])
    lower = Lower(inputs)
    env = {params[0]["id"]: inputs.term}
    domain = inputs.constraints + [lower.scalar(x, env, "bool") for x in pre]
    bind(env, node["result"], lower.expr(node["body"], env))
    clauses = [lower.scalar(x, env, "bool") for x in post]
    row = dict(id=node["id"], status="incomplete", proved=0, clauses=len(clauses))
    state, _ = body_proof._check(domain, inputs.symbols)
    if state != "sat":
        return dict(
            row, reason="empty_domain" if state == "unsat" else "solver_unknown"
        )
    for clause, predicate in zip(post, clauses, strict=True):
        state, values = body_proof._check([*domain, z3.Not(predicate)], inputs.symbols)
        if state == "unknown":
            return dict(row, reason="solver_unknown")
        if state == "sat":
            argument = inputs.literal(values)
            if argument is None or len(argument.encode()) > 4096:
                return dict(row, reason="witness_limit")
            evidence = record_replay.replay(compiler, binary, data, node, argument)
            require(evidence["clause"] == clause["id"], "witness clause mismatch")
            return dict(
                row, status="refuted", witness=dict(argument=argument, replay=evidence)
            )
        require(state == "unsat", "unexpected solver verdict")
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
        graph["schema"] in ("semaprax.graph.v10", "semaprax.graph.v22")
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
