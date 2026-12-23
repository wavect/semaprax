"""Bounded scalar dependency analysis over the local checked HIR adapter."""

from dataclasses import dataclass

MAX_WORK = 20_000
MAX_CALLS = 1024
MAX_SLOTS = 16
MAX_DEPTH = 96
MAX_STEPS = 100_000
# The fields read here have the same place and meaning in all of these: a later
# version only appends members and changes the nonclaims.
PROJECT_GRAPHS = tuple(f"semaprax.project-semantic-graph.v{n}" for n in range(1, 9))


def require(ok, message):
    if not ok:
        raise ValueError(message)


@dataclass(frozen=True)
class Value:
    # One deterministic witness per (source slot, mode). Targets are values
    # actually carried by the expression, never the whole signature class.
    paths: dict
    targets: tuple = ()


def join(*values):
    paths = {}
    targets = set()
    for value in values:
        require(isinstance(value, Value), "unsupported aggregate operation")
        targets.update(value.targets)
        for key, path in value.paths.items():
            paths.setdefault(key, path)
    require(len(targets) <= 64, "callback target limit")
    return Value(paths, tuple(sorted(targets)))


def control(value):
    require(isinstance(value, Value), "unsupported aggregate control")
    return Value({(slot, "control"): path for (slot, _), path in value.paths.items()})


def slot(index, types):
    require(
        type(index) is int and 0 <= index < len(types) and types[index] == "scalar",
        "expected scalar parameter index",
    )


def identifier(text):
    require(type(text) is str and 0 < len(text.encode()) <= 1024, "invalid identity")
    return text


class Analysis:
    schema = "semaprax.linked-hir.v1"

    def __init__(self, doc):
        require(doc["schema"] == self.schema, "unexpected adapter schema")
        rows = doc["functions"]
        require(type(rows) is list and 0 < len(rows) <= 4096, "function limit")
        self.functions = {identifier(f["id"]): f for f in rows}
        require(len(self.functions) == len(rows), "duplicate function")
        self.modules = {}
        if doc["project"] is not None:
            graph = doc["project"]
            require(
                graph["schema"] in PROJECT_GRAPHS,
                f"unexpected project graph {graph['schema']!r}",
            )
            for d in graph["declarations"]:
                if d["kind"] == "function" and d["identity_origin"] == "explicit":
                    require(
                        d["id"] not in self.modules, "duplicate project declaration"
                    )
                    self.modules[d["id"]] = identifier(d["module"])
            require(
                self.functions.keys() <= self.modules.keys(),
                "unresolved project provenance",
            )
        self.calls = []
        self.findings = []
        self.boundaries = 0
        self.work = 0
        self.steps = 0
        self.stack = []
        self.parents = []
        self.referenced = set()

    def function(self, name):
        require(identifier(name) in self.functions, "unknown or unsupported function")
        return self.functions[name]

    def step(self, value, site):
        self.steps += len(value.paths)
        require(self.steps <= MAX_STEPS, "path work limit")
        return Value(
            {key: path + (site,) for key, path in value.paths.items()}, value.targets
        )

    def record(self, value, call):
        self.boundaries += 1
        for (slot, mode), path in sorted(value.paths.items()):
            self.steps += len(path)
            require(self.steps <= MAX_STEPS, "path work limit")
            self.findings.append(
                dict(source=slot, mode=mode, call=call, path=list(path))
            )

    def prepare(self, policy):
        require(
            type(policy) is dict
            and set(policy) == {"schema", "root", "sources", "sink"}
            and policy["schema"] == "semaprax.linked-policy.v1",
            "invalid policy",
        )
        root = self.function(policy["root"])
        types = root["param_types"]
        require(
            root["result"] == "scalar" and all(t == "scalar" for t in types),
            "expected scalar root",
        )
        sources = policy["sources"]
        require(
            type(sources) is list and 0 < len(sources) <= MAX_SLOTS, "invalid sources"
        )
        for index in sources:
            slot(index, types)
        require(sources == sorted(set(sources)), "sources must be sorted and unique")
        self.sink = policy["sink"]
        if self.sink != "return":
            require(
                type(self.sink) is dict and set(self.sink) == {"function", "index"},
                "invalid sink",
            )
            slot(
                self.sink["index"], self.function(self.sink["function"])["param_types"]
            )
        args = [
            Value({(i, "data"): ()} if i in sources else {}) for i in range(len(types))
        ]
        return root, args

    def boundary(self, value, call, guard, site):
        if call is not None:
            value = self.step(join(value, guard), site)
        self.record(value, call)

    def run(self, policy):
        root, args = self.prepare(policy)
        result = self.enter(root, args, Value({}), 0)
        if self.sink == "return":
            self.boundary(result, None, None, None)
        used = {root["id"]} | self.referenced | {c["target"] for c in self.calls}
        return dict(
            decision="deny" if self.findings else "no_violation",
            boundaries=self.boundaries,
            findings=self.findings,
            calls=self.calls,
            referenced=sorted(self.referenced),
            modules={k: v for k, v in self.modules.items() if k in used},
            work=self.work,
        )

    def type_of(self, value):
        return "function" if value.targets else "scalar"

    def combine(self, selector, *values):
        return join(selector, *values)

    def enter(self, f, args, pc, depth):
        require(f["id"] not in self.stack, "recursive call")
        require(
            len(args) == len(f["params"]) == len(f["param_types"])
            and len(set(f["params"])) == len(args),
            "bad parameter binding",
        )
        for value, t in zip(args, f["param_types"], strict=True):
            require(t == self.type_of(value), "bad argument type")
        self.stack.append(f["id"])
        result = self.expr(
            f["body"], dict(zip(f["params"], args, strict=True)), pc, depth + 1
        )
        self.stack.pop()
        require(
            f["result"] == self.type_of(result),
            "bad result type",
        )
        return result

    def visit_budget(self, depth):
        self.work += 1
        require(
            self.work <= MAX_WORK and depth < MAX_DEPTH,
            "expression work or depth limit",
        )

    def expr(self, e, env, pc, depth):
        self.visit_budget(depth)
        site = identifier(e["id"])
        kind = e["kind"]

        def visit(child, guard=pc):
            return self.expr(child, env, guard, depth + 1)

        if kind == "literal":
            return Value({})
        if kind == "place":
            require(e["root"] in env, "unresolved value")
            return env[e["root"]]
        if kind == "function":
            target = self.function(e["target"])["id"]
            self.referenced.add(target)
            return Value({}, (target,))
        if kind == "block":
            env = env.copy()
            for statement in e["statements"]:
                binding = identifier(statement["binding"])
                require(binding not in env, "duplicate binding")
                env[binding] = visit(statement["value"])
            return visit(e["tail"])
        if kind == "unary":
            return self.step(visit(e["value"]), site)
        if kind == "binary":
            left = visit(e["left"])
            require(type(e["lazy"]) is bool, "unknown evaluation order")
            if e["lazy"]:
                left = control(left)
                right = visit(e["right"], join(pc, self.step(left, site)))
            else:
                right = visit(e["right"])
            return self.step(join(left, right), site)
        if kind == "if":
            selector = control(visit(e["condition"]))
            guard = join(pc, self.step(selector, site))
            return self.step(
                self.combine(
                    selector, visit(e["then"], guard), visit(e["else"], guard)
                ),
                site,
            )
        require(kind in ("call", "invoke"), "unsupported expression")
        callee = visit(e["callable"]) if kind == "invoke" else Value({}, (e["callee"],))
        require(callee.targets, "unresolved callback")
        args = [visit(a) for a in e["args"]]
        # The choice of callee controls entry, not evaluation of the arguments.
        selector = control(callee)
        guard = join(pc, self.step(selector, site))
        results = []
        for target in callee.targets:
            f = self.function(target)
            index = len(self.calls)
            require(index < MAX_CALLS, "call expansion limit")
            self.calls.append(
                dict(
                    caller=self.stack[-1],
                    site=site,
                    kind=kind,
                    target=target,
                    parent=self.parents[-1] if self.parents else None,
                )
            )
            if self.sink != "return" and self.sink["function"] == target:
                self.boundary(args[self.sink["index"]], index, guard, site)
            bound = [self.step(arg, site) for arg in args]
            self.parents.append(index)
            result = self.enter(f, bound, guard, depth + 1)
            self.parents.pop()
            results.append(result)
        return self.step(self.combine(selector, *results), site)
