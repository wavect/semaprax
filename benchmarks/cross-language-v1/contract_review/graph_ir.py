"""Strict loader for one function of a SEMAPRAX graph (`semaprax.graph.v10`).

Admits the direct, pure, call-free scalar subset of Bounded SMT Discharge v1
(i64/i32/u8/usize/bool, + - and literal-operand *, comparisons, lazy && ||, !,
unary -, if, immutable let) plus non-generic records whose leaves are admitted
scalars (field reads and construction only). Anything else raises
`Unsupported` with one closed reason; nothing is partially translated.
"""

import hashlib
import json

GRAPH_SCHEMAS = ("semaprax.graph.v10",)
RANGES = {
    "i64": (-(2**63), 2**63 - 1),
    "i32": (-(2**31), 2**31 - 1),
    "u8": (0, 255),
    "usize": (0, 2**64 - 1),
}
BOOL = "bool"
ARITH = ("+", "-", "*")
COMPARE = ("==", "!=", "<", "<=", ">", ">=")
LOGIC = ("&&", "||")
LITERAL_KINDS = {"int": "i64", "int32": "i32", "uint8": "u8", "usize": "usize"}
MAX_NODES = 200_000
MAX_DEPTH = 256


class Unsupported(Exception):
    def __init__(self, reason, at=""):
        super().__init__(f"{reason}: {at}" if at else reason)
        self.reason = reason
        self.at = at


class Malformed(Exception):
    pass


class Record:
    """Non-generic record type; `fields` is ((field_id, name, type), ...)."""

    __slots__ = ("id", "name", "fields")

    def __init__(self, rid, name, fields):
        self.id, self.name, self.fields = rid, name, fields

    def __eq__(self, other):
        return isinstance(other, Record) and (self.id, self.fields) == (other.id, other.fields)

    def __hash__(self):
        return hash((self.id, self.fields))

    def field(self, fid):
        for entry in self.fields:
            if entry[0] == fid:
                return entry
        return None


def type_key(ty):
    if isinstance(ty, Record):
        return {"record": ty.id, "fields": [[f, type_key(t)] for f, _, t in ty.fields]}
    return ty


class Expr:
    """kind: lit var proj un bin if let rec. `label` is display-only."""

    __slots__ = ("kind", "id", "ty", "op", "kids", "value", "name", "field", "label")

    def __init__(self, kind, eid, ty, op=None, kids=(), value=None, name=None, field=None, label=None):
        self.kind, self.id, self.ty, self.op = kind, eid, ty, op
        self.kids, self.value, self.name, self.field, self.label = tuple(kids), value, name, field, label

    def with_kids(self, kids):
        return Expr(self.kind, self.id, self.ty, self.op, kids, self.value, self.name, self.field, self.label)


class Function:
    def __init__(self, fid, name, params, ret, requires, ensures, body, body_unsupported):
        self.id, self.name, self.params, self.ret = fid, name, params, ret
        self.requires, self.ensures = requires, ensures  # [(slot, Expr)]
        self.body, self.body_unsupported = body, body_unsupported

    def names(self):
        out = {f"p{i}": n for i, (n, _) in enumerate(self.params)}
        out["r"] = "result"
        return out


def _parse_int(text):
    if not isinstance(text, str) or not text or len(text) > 24:
        raise Malformed("integer literal")
    body = text[1:] if text[0] == "-" else text
    if not body.isdigit() or not body.isascii():
        raise Malformed("integer literal")
    return int(text)


class _Loader:
    def __init__(self, graph):
        if not isinstance(graph, dict):
            raise Malformed("graph root is not an object")
        if graph.get("schema") not in GRAPH_SCHEMAS:
            raise Unsupported("graph_schema", str(graph.get("schema")))
        nodes = graph.get("nodes")
        if not isinstance(nodes, list):
            raise Malformed("graph nodes")
        self.by_id, self.records = {}, {}
        for node in nodes:
            if not isinstance(node, dict) or not isinstance(node.get("id"), str):
                raise Malformed("graph node id")
            if node["id"] in self.by_id:
                raise Malformed(f"duplicate graph node {node['id']}")
            self.by_id[node["id"]] = node
            if node.get("kind") == "record" and isinstance(node.get("type_id"), str):
                self.records[node["type_id"]] = node
        self.count = 0

    def type_of(self, tid, depth=0):
        if not isinstance(tid, str):
            raise Malformed("type id")
        if tid in RANGES or tid == BOOL:
            return tid
        node = self.records.get(tid)
        if node is None:
            raise Unsupported("type", str(tid))
        if node.get("type_parameters") or depth > 16:
            raise Unsupported("generic_or_deep_record", node["id"])
        fields = []
        for fid in node.get("fields") or []:
            field = self.by_id.get(fid)
            if not isinstance(field, dict) or field.get("kind") != "field" or not isinstance(field.get("name"), str):
                raise Malformed(f"record field {fid}")
            fields.append((fid, field["name"], self.type_of(field.get("type_id"), depth + 1)))
        if not fields:
            raise Unsupported("empty_record", node["id"])
        return Record(node["id"], node.get("name"), tuple(fields))

    def _project(self, base, fid, eid):
        if not isinstance(base.ty, Record):
            raise Malformed(f"projection from non-record at {eid}")
        entry = base.ty.field(fid)
        if entry is None:
            raise Malformed(f"unknown field {fid} at {eid}")
        return Expr("proj", eid, entry[2], kids=(base,), field=fid, label=entry[1])

    def expr(self, n, scope, depth, result):
        if depth > MAX_DEPTH:
            raise Unsupported("depth")
        self.count += 1
        if self.count > MAX_NODES:
            raise Unsupported("node_budget")
        if not isinstance(n, dict) or not isinstance(n.get("id"), str):
            raise Malformed("expression node")
        kind, eid = n.get("kind"), n["id"]
        if kind in ("call", "call_instance", "invoke", "closure", "function_reference",
                    "native_rust_import_call", "host_command_call"):
            raise Unsupported("call", eid)
        ty = self.type_of(n.get("type_id"))
        mode = n.get("ownership_mode")
        if mode != "value" and not (isinstance(ty, Record) and mode == "own"):
            raise Unsupported("ownership_mode", eid)
        d = depth + 1
        if kind in LITERAL_KINDS:
            value = n.get("value")
            value = _parse_int(value) if isinstance(value, str) else value
            if type(value) is not int or ty != LITERAL_KINDS[kind]:
                raise Malformed(f"literal at {eid}")
            lo, hi = RANGES[ty]
            if not lo <= value <= hi:
                raise Malformed(f"literal out of range at {eid}")
            return Expr("lit", eid, ty, value=value)
        if kind == "bool":
            if type(n.get("value")) is not bool or ty != BOOL:
                raise Malformed(f"bool literal at {eid}")
            return Expr("lit", eid, ty, value=n["value"])
        if kind == "place":
            place = n.get("place") or {}
            root = place.get("root") if isinstance(place, dict) else None
            if not isinstance(root, str):
                raise Malformed(f"place root at {eid}")
            if root in scope:
                name, rty, label = scope[root]
            elif result is not None and root == result[0]:
                name, rty, label = "r", result[1], "result"
            else:
                raise Unsupported("unbound_place", str(root))
            out = Expr("var", eid, rty, name=name, label=label)
            for proj in place.get("projections") or []:
                if not isinstance(proj, dict) or proj.get("kind") != "field":
                    raise Unsupported("variant_projection", eid)
                out = self._project(out, proj.get("field"), eid)
            if out.ty != ty:
                raise Malformed(f"place type at {eid}")
            return out
        if kind == "project":
            out = self._project(self.expr(n.get("base"), scope, d, result), n.get("field"), eid)
            if out.ty != ty:
                raise Malformed(f"projection type at {eid}")
            return out
        if kind == "unary":
            value = self.expr(n.get("value"), scope, d, result)
            op = n.get("op")
            if op == "!" and value.ty == BOOL == ty:
                return Expr("un", eid, ty, op, (value,))
            if op == "-" and value.ty == ty and ty in ("i64", "i32"):
                return Expr("un", eid, ty, op, (value,))
            raise Malformed(f"unary {op} at {eid}")
        if kind == "binary":
            op = n.get("op")
            if op in ("/", "%"):
                raise Unsupported("division_or_remainder", eid)
            left = self.expr(n.get("left"), scope, d, result)
            right = self.expr(n.get("right"), scope, d, result)
            if op in ARITH:
                if not (left.ty == right.ty == ty and ty in RANGES):
                    raise Malformed(f"arithmetic types at {eid}")
                if op == "*" and left.kind != "lit" and right.kind != "lit":
                    raise Unsupported("nonlinear_multiplication", eid)
            elif op in COMPARE:
                if left.ty != right.ty or ty != BOOL:
                    raise Malformed(f"comparison types at {eid}")
                if isinstance(left.ty, Record):
                    raise Unsupported("record_comparison", eid)
                if left.ty == BOOL and op not in ("==", "!="):
                    raise Malformed(f"ordered bool comparison at {eid}")
            elif op in LOGIC:
                if not (left.ty == right.ty == ty == BOOL):
                    raise Malformed(f"logic types at {eid}")
            else:
                raise Unsupported("operator", str(op))
            return Expr("bin", eid, ty, op, (left, right))
        if kind == "if":
            parts = [self.expr(n.get(k), scope, d, result) for k in ("condition", "then", "else")]
            if parts[0].ty != BOOL or not (parts[1].ty == parts[2].ty == ty):
                raise Malformed(f"if types at {eid}")
            return Expr("if", eid, ty, kids=parts)
        if kind == "block":
            inner, lets = dict(scope), []
            for statement in n.get("statements") or []:
                if not isinstance(statement, dict) or statement.get("kind") != "let" or statement.get("mutable"):
                    raise Unsupported("statement", str(statement.get("kind") if isinstance(statement, dict) else None))
                binding = statement.get("binding") or {}
                value = self.expr(statement.get("value"), inner, d, result)
                if self.type_of(binding.get("type_id")) != value.ty or not isinstance(binding.get("id"), str):
                    raise Malformed(f"let binding at {eid}")
                name = "l:" + binding["id"]
                inner[binding["id"]] = (name, value.ty, binding.get("name"))
                lets.append((name, binding.get("name"), value))
            out = self.expr(n.get("tail"), inner, d, result)
            if out.ty != ty:
                raise Malformed(f"block type at {eid}")
            for name, label, value in reversed(lets):
                out = Expr("let", eid, ty, kids=(value, out), name=name, label=label)
            return out
        if kind == "construct_record":
            if not isinstance(ty, Record) or n.get("record") != ty.id:
                raise Malformed(f"record construction at {eid}")
            ids, kids = [], []
            for init in n.get("fields") or []:
                entry = ty.field(init.get("field")) if isinstance(init, dict) else None
                if entry is None or entry[0] in ids:
                    raise Malformed(f"record field initializer at {eid}")
                value = self.expr(init.get("value"), scope, d, result)
                if value.ty != entry[2]:
                    raise Malformed(f"record field type at {eid}")
                ids.append(entry[0])
                kids.append(value)
            if len(ids) != len(ty.fields):
                raise Malformed(f"incomplete record at {eid}")
            return Expr("rec", eid, ty, kids=kids, field=tuple(ids))
        raise Unsupported("expression_kind", str(kind))


def load_function(graph, stable_id):
    """Return the admitted Function for `stable_id`, or raise Unsupported/Malformed."""
    loader = _Loader(graph)
    node = loader.by_id.get(stable_id)
    if not isinstance(node, dict) or node.get("kind") != "function":
        raise Unsupported("function_not_found", stable_id)
    if node.get("identity_origin") != "explicit" or node.get("persistent") is not True:
        raise Unsupported("unstable_function_identity", stable_id)
    if node.get("effects") != []:
        raise Unsupported("effects", stable_id)
    params, scope = [], {}
    for index, param in enumerate(node.get("params") or []):
        ty = loader.type_of(param.get("type_id"))
        if param.get("ownership_mode") != "value" and not (isinstance(ty, Record) and param.get("ownership_mode") == "own"):
            raise Unsupported("ownership_mode", str(param.get("id")))
        params.append((param.get("name"), ty))
        scope[param.get("id")] = (f"p{index}", ty, param.get("name"))
    ensures_graph = node.get("ensures_graph") or []
    try:
        ret = loader.type_of(node.get("return_type_id"))
    except Unsupported:
        if ensures_graph:
            raise
        ret = None
    clauses = {}
    for phase, items, result in (("requires", node.get("requires_graph") or [], None),
                                 ("ensures", ensures_graph, (node.get("result_id"), ret))):
        clauses[phase] = []
        for k, item in enumerate(items):
            expr = loader.expr(item, scope, 0, result)
            if expr.ty != BOOL:
                raise Malformed(f"{phase}.{k} is not bool")
            clauses[phase].append((f"{phase}.{k}", expr))
    body, body_unsupported = None, None
    try:
        body = loader.expr(node.get("body"), scope, 0, None)
        if ret is None or body.ty != ret:
            body, body_unsupported = None, "body_type"
    except Unsupported as exc:
        body_unsupported = exc.reason
    return Function(stable_id, node.get("name"), params, ret, clauses["requires"], clauses["ensures"], body, body_unsupported)


def load_graph_bytes(data):
    try:
        return json.loads(data.decode("utf-8"))
    except (UnicodeDecodeError, ValueError) as exc:
        raise Malformed(f"graph is not JSON: {type(exc).__name__}") from exc


def shape(e, lets=None):
    """Identity-free structural projection; let names are renamed by position."""
    lets = lets or {}
    k = e.kind
    if k == "lit":
        return ["lit", e.ty, e.value if isinstance(e.value, bool) else str(e.value)]
    if k == "var":
        return ["var", lets.get(e.name, e.name)]
    if k == "proj":
        return ["proj", e.field, shape(e.kids[0], lets)]
    if k in ("un", "bin"):
        return [k, e.op] + [shape(x, lets) for x in e.kids]
    if k == "if":
        return ["if"] + [shape(x, lets) for x in e.kids]
    if k == "let":
        inner = dict(lets)
        inner[e.name] = f"let{len(lets)}"
        return ["let", inner[e.name], shape(e.kids[0], lets), shape(e.kids[1], inner)]
    if k == "rec":
        return ["rec", e.ty.id, [[f, shape(x, lets)] for f, x in zip(e.field, e.kids)]]
    raise ValueError(k)


def shape_digest(e):
    data = json.dumps(shape(e), sort_keys=True, separators=(",", ":")).encode()
    return "sha256:" + hashlib.sha256(b"semaprax.contract-review.shape.v1\0" + data).hexdigest()


def render(e, names, top=True):
    """Human-readable rendering of the checked expression for reviewers."""
    k = e.kind
    if k == "lit":
        return ("true" if e.value else "false") if isinstance(e.value, bool) else str(e.value)
    if k == "var":
        return names.get(e.name) or e.label or e.name
    if k == "proj":
        return f"{render(e.kids[0], names, False)}.{e.label}"
    if k == "un":
        return f"{e.op}{render(e.kids[0], names, False)}"
    if k == "bin":
        text = f"{render(e.kids[0], names, False)} {e.op} {render(e.kids[1], names, False)}"
        return text if top else f"({text})"
    if k == "if":
        c, t, f = (render(x, names, True) for x in e.kids)
        return f"if {c} {{ {t} }} else {{ {f} }}"
    if k == "let":
        return f"{{ let {e.label} = {render(e.kids[0], names)}; {render(e.kids[1], names)} }}"
    if k == "rec":
        labels = {fid: label for fid, label, _ in e.ty.fields}
        inner = ", ".join(f"{labels[f]}: {render(x, names)}" for f, x in zip(e.field, e.kids))
        return f"{e.ty.name} {{ {inner} }}"
    raise ValueError(k)
