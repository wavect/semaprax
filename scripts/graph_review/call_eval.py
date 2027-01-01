"""Bounded concrete execution of scalar graph witnesses; no solver is involved."""

import re

LO, HI = -(1 << 63), (1 << 63) - 1


class Fault(Exception):
    def __init__(self, status, failure):
        self.status, self.failure = status, failure


class RecursionLimit(Exception):
    """Concrete replay reached the end of a bounded expansion."""


class Evaluator:
    max_active = 1

    def __init__(self, nodes):
        self.nodes, self.events, self.stack = nodes, [], []
        self.root_events = []
        self.steps = 0
        self.sites = []
        self.phase, self.index = "body", 0

    def tick(self):
        self.steps += 1
        if self.steps > 10000:
            raise ValueError("execution limit")

    def record(self, event):
        self.events.append(event)
        if len(self.stack) == 1:
            self.root_events.append(event)

    def fault(self, category, code):
        raise Fault(
            {
                "schema": "semaprax.status.v1",
                "domain_id": "semaprax." + category + ".v1",
                "class": "adapter" if category == "convert" else category,
                "code": code,
                "retryable": False,
            },
            {
                "function": self.stack[-1],
                "phase": self.phase,
                "index": self.index,
                "stack": list(self.stack),
                "sites": list(self.sites),
            },
        )

    def call(self, key, args):
        self.tick()
        if len(self.stack) >= 80 or key not in self.nodes:
            raise ValueError("invalid call graph")
        if self.stack.count(key) >= self.max_active:
            if self.max_active == 1:
                raise ValueError("invalid call graph")
            raise RecursionLimit()
        node = self.nodes[key]
        if (
            node.get("kind") != "function"
            or node.get("effects") != []
            or len(node["params"]) != len(args)
            or len(args) > 4
        ):
            raise ValueError("invalid function")
        self.stack.append(key)
        old = self.phase, self.index
        try:
            env = {}
            for binding, value in zip(node["params"], args):
                self.bind(env, binding, value)
            for phase in ("requires", "body", "ensures"):
                self.phase = phase
                if phase == "body":
                    self.index = 0
                    result = self.expr(node["body"], env, node["return_type_id"])
                    binding = node["result"]
                    if (
                        binding["id"] != node["result_id"]
                        or binding["type_id"] != node["return_type_id"]
                    ):
                        raise ValueError("invalid result")
                    self.bind(env, binding, result)
                    continue
                clauses = node[phase + "_graph"]
                if type(clauses) is not list or len(clauses) > 32:
                    raise ValueError("invalid clauses")
                for i, clause in enumerate(clauses):
                    self.index = i
                    if type(clause.get("id")) is not str or not clause["id"]:
                        raise ValueError("invalid clause")
                    try:
                        value = self.expr(clause, env, "bool")
                    except Fault:
                        self.record(
                            {
                                "function": key,
                                "clause": clause["id"],
                                "phase": phase,
                                "outcome": "aborted",
                            }
                        )
                        raise
                    self.record(
                        {
                            "function": key,
                            "clause": clause["id"],
                            "phase": phase,
                            "outcome": "passed" if value else "failed",
                        }
                    )
                    if not value:
                        self.fault("contract", 1 if phase == "requires" else 2)
            return result
        finally:
            self.stack.pop()
            self.phase, self.index = old

    def bind(self, env, binding, value):
        t = binding.get("type_id")
        if (
            binding.get("ownership_mode") != "value"
            or type(binding.get("id")) is not str
            or not binding["id"]
            or binding["id"] in env
            or not self.typed(value, t)
            or len(env) >= 64
        ):
            raise ValueError("invalid binding")
        env[binding["id"]] = (t, value)

    @staticmethod
    def typed(value, t):
        limits = {
            "i64": (LO, HI),
            "i32": (-(1 << 31), (1 << 31) - 1),
            "u8": (0, 255),
            "usize": (0, (1 << 64) - 1),
        }
        return (t == "bool" and type(value) is bool) or (
            t in limits and type(value) is int and limits[t][0] <= value <= limits[t][1]
        )

    def expr(self, e, env, expected, depth=0):
        self.tick()
        if (
            depth > 80
            or type(e) is not dict
            or e.get("type_id") != expected
            or e.get("ownership_mode") != "value"
        ):
            raise ValueError("invalid expression")

        def sub(x, t, scope=env):
            return self.expr(x, scope, t, depth + 1)

        k = e.get("kind")
        if k == "int":
            v = e.get("value")
            if (
                expected != "i64"
                or type(v) is not str
                or len(v) > 20
                or not re.fullmatch(r"0|-?[1-9][0-9]*", v)
            ):
                raise ValueError("invalid integer")
            n = int(v)
            if not LO <= n <= HI:
                raise ValueError("integer range")
            return n
        if k in ("uint8", "usize"):
            value = e.get("value")
            if (
                k == "usize"
                and type(value) is str
                and re.fullmatch(r"0|[1-9][0-9]*", value)
            ):
                value = int(value)
            if expected != ("u8" if k == "uint8" else "usize") or not self.typed(
                value, expected
            ):
                raise ValueError("invalid unsigned integer")
            return value
        if k == "int32":
            value = e.get("value")
            if (
                expected != "i32"
                or type(value) is not int
                or not -(1 << 31) <= value < (1 << 31)
            ):
                raise ValueError("invalid i32")
            return value
        if k == "bool":
            if expected != "bool" or type(e.get("value")) is not bool:
                raise ValueError("invalid boolean")
            return e["value"]
        if k == "place":
            p = e["place"]
            if (
                p.get("projections") != []
                or p.get("root") not in env
                or env[p["root"]][0] != expected
            ):
                raise ValueError("invalid place")
            return env[p["root"]][1]
        if k == "call":
            from body_terms import INTEGER_CASTS

            callee = e["callee"]
            if callee in INTEGER_CASTS:
                source, result = INTEGER_CASTS[callee]
                if callee in self.nodes or expected != result or len(e["args"]) != 1:
                    raise ValueError("invalid integer conversion")
                value = sub(e["args"][0], source)
                if not self.typed(value, result):
                    self.fault("convert", 1)
                return value
            node = self.nodes[callee]
            if (
                node["return_type_id"] != expected
                or type(e["args"]) is not list
                or len(e["args"]) != len(node["params"])
            ):
                raise ValueError("invalid call")
            values = [
                sub(arg, param["type_id"])
                for arg, param in zip(e["args"], node["params"])
            ]
            # An argument fault happens before this edge is entered.
            if type(e.get("id")) is not str or not e["id"]:
                raise ValueError("missing call identity")
            self.sites.append(e["id"])
            try:
                return self.call(callee, values)
            finally:
                self.sites.pop()
        if k == "unary":
            op = e["op"]
            if (op, expected) not in (("-", "i64"), ("-", "i32"), ("!", "bool")):
                raise ValueError("invalid unary")
            a = sub(e["value"], expected)
            if op == "!":
                return not a
            if a == (LO if expected == "i64" else -(1 << 31)):
                self.fault("arithmetic", 8)
            return -a
        if k == "if":
            return sub(
                e["then"] if sub(e["condition"], "bool") else e["else"], expected
            )
        if k == "block":
            statements = e["statements"]
            if type(statements) is not list or len(statements) > 64:
                raise ValueError("invalid block")
            scope = dict(env)
            for stmt in statements:
                if stmt.get("kind") != "let" or stmt.get("mutable", False) is not False:
                    raise ValueError("invalid statement")
                b = stmt["binding"]
                self.bind(scope, b, sub(stmt["value"], b["type_id"], scope))
            return sub(e["tail"], expected, scope)
        if k != "binary":
            raise ValueError("unsupported expression")
        op = e["op"]
        if op in ("+", "-", "*", "/", "%") and expected in (
            "i64",
            "i32",
            "u8",
            "usize",
        ):
            t = expected
        elif op in ("&&", "||") and expected == "bool":
            t = "bool"
        elif op in ("<", "<=", ">", ">=", "==", "!=") and expected == "bool":
            t = e["left"]["type_id"]
            if t not in ("i64", "i32", "u8", "usize", "bool") or (
                t == "bool" and op not in ("==", "!=")
            ):
                raise ValueError("invalid comparison")
        else:
            raise ValueError("invalid operator")
        a = sub(e["left"], t)
        if op == "&&" and not a:
            return False
        if op == "||" and a:
            return True
        b = sub(e["right"], t)
        if op in ("&&", "||"):
            return b
        if op in ("+", "-", "*"):
            n = {"+": lambda: a + b, "-": lambda: a - b, "*": lambda: a * b}[op]()
            lo, hi = {
                "i64": (LO, HI),
                "i32": (-(1 << 31), (1 << 31) - 1),
                "u8": (0, 255),
                "usize": (0, (1 << 64) - 1),
            }[t]
            if not lo <= n <= hi:
                self.fault("arithmetic", {"+": 1, "-": 2, "*": 3}[op])
            return n
        if op in ("/", "%"):
            if b == 0:
                self.fault("arithmetic", 4 if op == "/" else 6)
            if (
                t in ("i64", "i32")
                and a == (LO if t == "i64" else -(1 << 31))
                and b == -1
            ):
                self.fault("arithmetic", 5 if op == "/" else 7)
            q = abs(a) // abs(b) * (-1 if (a < 0) != (b < 0) else 1)
            return q if op == "/" else a - q * b
        return {
            "<": lambda: a < b,
            "<=": lambda: a <= b,
            ">": lambda: a > b,
            ">=": lambda: a >= b,
            "==": lambda: a == b,
            "!=": lambda: a != b,
        }[op]()

    def argument(self, t, arg):
        if type(arg) is str:
            if t == "bool" and arg in ("true", "false"):
                return arg == "true"
            if len(arg) <= 20 and re.fullmatch(r"0|-?[1-9][0-9]*", arg):
                value = int(arg)
                if self.typed(value, t):
                    return value
        raise ValueError("invalid argument")


# Keep the existing opt-in profile name. Only these exact compiler IDs
# are primitives, even when an ordinary function shares a source spelling.
BITWISE_ARITY = {
    "core.num.i64_min": 2,
    "core.num.i64_max": 2,
    "core.num.i64_abs": 1,
    "core.num.i64_bit_and": 2,
    "core.num.i64_bit_or": 2,
    "core.num.i64_bit_xor": 2,
    "core.num.i64_bit_not": 1,
    "core.num.i64_shl": 2,
    "core.num.i64_shr": 2,
    "core.num.i64_ushr": 2,
}
BITWISE = frozenset(BITWISE_ARITY)


class BitwiseEvaluator(Evaluator):
    """Concrete replay of signed word builtins, without Z3."""

    @staticmethod
    def _require(condition, message):
        if not condition:
            raise ValueError(message)

    def __init__(self, nodes):
        self._require(
            type(nodes) is dict and not (BITWISE & nodes.keys()),
            "ambiguous builtin identity",
        )
        super().__init__(nodes)

    def expr(self, e, env, expected, depth=0):
        if (
            type(e) is not dict
            or e.get("kind") != "call"
            or type(e.get("callee")) is not str
            or e["callee"] not in BITWISE
        ):
            return super().expr(e, env, expected, depth)
        self.tick()
        key = e["callee"]
        self._require(
            depth <= 80
            and expected == "i64"
            and e.get("type_id") == "i64"
            and e.get("ownership_mode") == "value"
            and type(e.get("args")) is list
            and len(e["args"]) == BITWISE_ARITY[key],
            "invalid builtin call",
        )
        args = [self.expr(arg, env, "i64", depth + 1) for arg in e["args"]]
        self._require(type(e.get("id")) is str and e["id"], "missing call identity")
        self.tick()
        self._require(len(self.stack) < 80, "invalid call graph")
        if key == "core.num.i64_bit_not":
            return ~args[0]
        if key == "core.num.i64_abs":
            if args[0] == LO:
                self.fault("arithmetic", 8)
            return abs(args[0])
        a, b = args
        if key == "core.num.i64_min":
            return min(a, b)
        if key == "core.num.i64_max":
            return max(a, b)
        if key == "core.num.i64_bit_and":
            value = a & b
        elif key == "core.num.i64_bit_or":
            value = a | b
        elif key == "core.num.i64_bit_xor":
            value = a ^ b
        elif not 0 <= b < 64:
            self.fault("convert", 1)
        elif key == "core.num.i64_shl":
            # Keep the low 64 bits, then interpret bit 63 as the sign.
            value = ((a << b) - LO) % (1 << 64) + LO
        elif key == "core.num.i64_shr":
            value = a >> b
        elif key == "core.num.i64_ushr":
            value = (a % (1 << 64)) >> b if b else a
        else:
            raise ValueError("invalid builtin call")
        self._require(LO <= value <= HI, "invalid builtin result")
        return value


def evaluate(nodes, root, args, *, worker=None):
    try:
        if type(nodes) is not dict or type(root) is not str or type(args) is not list:
            raise ValueError("invalid input")
        params = nodes[root]["params"]
        if len(params) != len(args):
            raise ValueError("invalid arguments")
        if worker is None:
            worker = Evaluator(nodes)
        values = [worker.argument(p["type_id"], arg) for p, arg in zip(params, args)]
        try:
            result = worker.call(root, values)
            return {
                "events": worker.events,
                "outcome": {"kind": "returned", "value": result},
                "failure": None,
            }
        except Fault as fault:
            return {
                "events": worker.events,
                "outcome": {"kind": "failed", "status": fault.status},
                "failure": fault.failure,
            }
    except (KeyError, TypeError, RecursionError, AttributeError) as exc:
        raise ValueError("invalid function graph") from exc
