"""Finite equality-partition proof for a pure parametric template fragment."""

import itertools


def require(ok, message):
    if not ok:
        raise ValueError(message)


def partitions(n):
    if n == 0:
        yield ()
    else:

        def visit(prefix):
            if len(prefix) == n:
                yield tuple(prefix)
            else:
                for value in range(max(prefix) + 2):
                    yield from visit(prefix + [value])

        yield from visit([0])


class Evaluator:
    def __init__(self, types):
        self.types = types
        self.count = 0
        self.bindings = set()

    def binding(self, b, env, typ, value):
        require(
            type(b) is dict
            and type(b.get("id")) is str
            and b["id"]
            and b["id"] not in self.bindings
            and b.get("ownership_mode") == "value",
            "invalid binding",
        )
        require(len(self.bindings) < 64, "binding limit")
        self.bindings.add(b["id"])
        env[b["id"]] = (typ, value)

    def expr(self, e, env, expected, depth=0):
        self.count += 1
        require(
            self.count <= 512
            and depth <= 80
            and type(e) is dict
            and e.get("type_id") == expected
            and expected in self.types
            and e.get("ownership_mode") == "value",
            "invalid expression",
        )

        def sub(x, t, scope=env):
            return self.expr(x, scope, t, depth + 1)

        kind = e.get("kind")
        if kind == "bool":
            require(expected == "bool" and type(e.get("value")) is bool, "invalid bool")
            return e["value"]
        if kind == "place":
            p = e.get("place")
            require(
                type(p) is dict
                and p.get("projections") == []
                and type(p.get("root")) is str
                and p["root"] in env
                and env[p["root"]][0] == expected,
                "invalid place",
            )
            return env[p["root"]][1]
        if kind == "if":
            c = sub(e["condition"], "bool")
            a = sub(e["then"], expected)
            b = sub(e["else"], expected)
            return a if c else b
        if kind == "block":
            statements = e.get("statements")
            require(type(statements) is list and len(statements) <= 64, "invalid block")
            scope = dict(env)
            for stmt in statements:
                require(
                    type(stmt) is dict
                    and stmt.get("kind") == "let"
                    and stmt.get("mutable", False) is False
                    and type(stmt.get("binding")) is dict,
                    "invalid statement",
                )
                b = stmt["binding"]
                typ = b.get("type_id")
                require(typ in self.types, "invalid local type")
                value = sub(stmt["value"], typ, scope)
                self.binding(b, scope, typ, value)
            return sub(e["tail"], expected, scope)
        if kind == "unary":
            require(expected == "bool" and e.get("op") == "!", "invalid unary")
            return not sub(e["value"], "bool")
        require(kind == "binary" and expected == "bool", "unsupported expression")
        op = e.get("op")
        require(op in ("==", "!=", "&&", "||"), "unsupported operator")
        require(type(e.get("left")) is dict, "invalid operand")
        typ = "bool" if op in ("&&", "||") else e["left"].get("type_id")
        require(typ in self.types, "unsupported comparison")
        a, b = sub(e["left"], typ), sub(e["right"], typ)
        return {
            "==": lambda: a == b,
            "!=": lambda: a != b,
            "&&": lambda: a and b,
            "||": lambda: a or b,
        }[op]()


def prove(node):
    identity = node.get("id") if type(node) is dict else None
    try:
        require(
            type(identity) is str
            and identity
            and node.get("kind") == "function_template"
            and node.get("effects") == [],
            "invalid template",
        )
        parameters = node["type_parameters"]
        require(
            type(parameters) is list and 1 <= len(parameters) <= 4,
            "type parameter limit",
        )
        ids = []
        for i, p in enumerate(parameters):
            require(
                type(p) is dict
                and p.get("owner") == identity
                and type(p.get("index")) is int
                and p.get("index") == i
                and p.get("id") == f"parameter:{len(identity.encode())}:{identity}:{i}"
                and p["id"] not in ids,
                "invalid type parameter",
            )
            ids.append(p["id"])

        def typ(t):
            require(type(t) is dict, "invalid type")
            if t == {"kind": "primitive", "name": "bool"}:
                return "bool"
            require(
                t.get("kind") == "type_parameter"
                and t.get("owner") == identity
                and type(t.get("index")) is int
                and 0 <= t["index"] < len(ids)
                and set(t) == {"kind", "owner", "index"},
                "unsupported type",
            )
            return ids[t["index"]]

        params = node["params"]
        require(type(params) is list and len(params) <= 4, "parameter limit")
        types = [typ(p["type"]) for p in params]
        result_type = typ(node["return_type"])
        requires, ensures = node["requires_graph"], node["ensures_graph"]
        require(
            type(requires) is list
            and len(requires) <= 8
            and type(ensures) is list
            and 1 <= len(ensures) <= 8
            and type(node["result_id"]) is str
            and node["result_id"],
            "invalid clauses",
        )
        choices = []
        for type_id in ids:
            choices.append(list(partitions(types.count(type_id))))
        choices.append(
            list(itertools.product((False, True), repeat=types.count("bool")))
        )
        admitted = 0
        witnesses = [None] * len(ensures)
        total = 0
        for groups in itertools.product(*choices):
            total += 1
            require(total <= 4096, "partition limit")
            cursors = [iter(group) for group in groups]
            args = [
                next(cursors[ids.index(t) if t != "bool" else len(ids)]) for t in types
            ]
            worker = Evaluator(set(ids) | {"bool"})
            env = {}
            for p, t, value in zip(params, types, args):
                worker.binding(p, env, t, value)
            pre = [worker.expr(item, env, "bool") for item in requires]
            value = worker.expr(node["body"], env, result_type)
            worker.binding(
                dict(id=node["result_id"], ownership_mode="value"),
                env,
                result_type,
                value,
            )
            post = [worker.expr(item, env, "bool") for item in ensures]
            if all(pre):
                admitted += 1
                for i, ok in enumerate(post):
                    if not ok and witnesses[i] is None:
                        witnesses[i] = [
                            dict(type=t, value=v) for t, v in zip(types, args)
                        ]
        obligations = [
            dict(
                phase="ensures",
                index=i,
                status="refuted"
                if witness is not None
                else "proved"
                if admitted
                else "incomplete",
                countermodel=witness,
            )
            for i, witness in enumerate(witnesses)
        ]
        status = (
            "refuted"
            if any(w is not None for w in witnesses)
            else "proved"
            if admitted
            else "incomplete"
        )
        return dict(
            id=identity,
            status=status,
            domain="nonempty" if admitted else "empty",
            partitions=total,
            obligations=obligations,
        )
    except (ValueError, KeyError, TypeError, IndexError, RecursionError):
        return dict(
            id=identity,
            status="incomplete",
            reason="unsupported_template",
            obligations=[],
        )
