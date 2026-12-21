"""Field-sensitive flow over flat Copy records and guarded variant matches."""

from dataclasses import dataclass

import linked_flow as flow
from linked_flow import Value, control, identifier, join, require

MAX_WIDTH = 64
MAX_SHAPE_WORK = 50_000


@dataclass(frozen=True)
class Aggregate:
    name: str
    fields: dict
    # Records have no cases. A variant stores the reachable case set and
    # dependencies of its discriminant separately from the payload slots.
    cases: frozenset
    tag: Value


def inventory(types):
    require(type(types) is dict and len(types) <= 4096, "invalid type inventory")
    ids = set()

    def claim(name):
        require(
            identifier(name) not in ids and name not in ("scalar", "function"),
            "ambiguous identity",
        )
        ids.add(name)

    for name, row in types.items():
        claim(name)
        if row["kind"] == "record":
            groups = [row["fields"]]
        else:
            require(
                row["kind"] == "variant"
                and type(row["cases"]) is dict
                and 0 < len(row["cases"]) <= MAX_WIDTH,
                "invalid variant shape",
            )
            for case in row["cases"]:
                claim(case)
            groups = row["cases"].values()
        count = 0
        for fields in groups:
            require(type(fields) is list, "invalid fields")
            count += len(fields)
            require(count <= MAX_WIDTH, "field width limit")
            for field in fields:
                claim(field)
    return types


def param(row, fn):
    idx = row["index"]
    require(
        type(idx) is int and 0 <= idx < len(fn["param_types"]),
        "invalid parameter index",
    )
    return fn["param_types"][idx]


def scalar(value):
    require(isinstance(value, Value) and not value.targets, "expected scalar leaf")
    return value


class Analysis(flow.Analysis):
    schema = "semaprax.linked-hir.v2"

    def __init__(self, doc):
        super().__init__(doc)
        self.types = inventory(doc["types"])
        self.shape_work = 0

    def charge(self, amount):
        self.shape_work += amount
        require(self.shape_work <= MAX_SHAPE_WORK, "shape work limit")

    def type_of(self, value):
        if isinstance(value, Aggregate):
            return value.name
        return super().type_of(value)

    def selector(self, typ, row):
        if typ == "scalar":
            require(not row, "unexpected scalar selector")
            return None
        require(typ in self.types, "unavailable nominal type")
        shape = self.types[typ]
        if shape["kind"] == "record":
            require(
                set(row) == {"field"} and row["field"] in shape["fields"],
                "invalid record selector",
            )
        elif set(row) == {"tag"} and row["tag"] is True:
            return None
        else:
            require(
                set(row) == {"case", "field"}
                and identifier(row["case"]) in shape["cases"]
                and row["field"] in shape["cases"][row["case"]],
                "invalid payload selector",
            )
        return row["field"]

    def input(self, name, labels):
        if name == "scalar":
            return labels.get(None, Value({}))
        require(name in self.types, "unsupported root parameter")
        shape = self.types[name]
        cases = shape.get("cases", {})
        names = (
            shape["fields"]
            if not cases
            else [f for group in cases.values() for f in group]
        )
        self.charge(len(names) + len(cases))
        return Aggregate(
            name,
            {f: labels.get(f, Value({})) for f in names},
            frozenset(cases),
            labels.get(None, Value({})),
        )

    def prepare(self, policy):
        require(
            type(policy) is dict
            and set(policy) == {"schema", "root", "sources", "sink"}
            and policy["schema"] == "semaprax.linked-policy.v2",
            "invalid structured policy",
        )
        root = self.function(policy["root"])
        sources = policy["sources"]
        require(
            type(sources) is list and 0 < len(sources) <= flow.MAX_SLOTS,
            "invalid sources",
        )
        labels = [{} for _ in root["params"]]
        for ordinal, source in enumerate(sources):
            require(type(source) is dict and "index" in source, "invalid source")
            row = dict(source)
            typ = param(row, root)
            group = labels[row.pop("index")]
            key = self.selector(typ, row)
            require(key not in group, "duplicate source")
            # In v2 the index in a finding refers to the ordered selector,
            # since a single root parameter may carry multiple labels.
            group[key] = Value({(ordinal, "data"): ()})
        require(type(policy["sink"]) is dict, "invalid sink")
        row = dict(policy["sink"])
        self.require_visit = row.pop("require_visit", False)
        require(type(self.require_visit) is bool, "invalid visit requirement")
        boundary = row.pop("kind", None)
        if boundary == "return":
            self.sink = "return"
            typ = root["result"]
        else:
            require(
                boundary == "argument" and {"function", "index"} <= row.keys(),
                "invalid sink",
            )
            typ = param(row, self.function(row["function"]))
            self.sink = dict(function=row.pop("function"), index=row.pop("index"))
        self.leaf = self.selector(typ, row)
        self.target_type = typ
        args = [
            self.input(name, group)
            for name, group in zip(root["param_types"], labels, strict=True)
        ]
        return root, args

    def run(self, policy):
        result = super().run(policy)
        require(
            not self.require_visit or self.boundaries > 0,
            "required sink was not visited",
        )
        return result

    def boundary(self, value, call, guard, site):
        require(self.type_of(value) == self.target_type, "wrong boundary type")
        if isinstance(value, Aggregate):
            if self.leaf is None:
                value = value.tag
            else:
                if self.leaf not in value.fields:
                    require(value.cases, "missing record field")
                    return  # A known different variant has no such payload.
                value = join(value.fields[self.leaf], control(value.tag))
        super().boundary(scalar(value), call, guard, site)

    def step(self, value, site):
        if not isinstance(value, Aggregate):
            return super().step(value, site)
        self.charge(1 + len(value.fields))
        return Aggregate(
            value.name,
            {f: self.step(v, site) for f, v in value.fields.items()},
            value.cases,
            self.step(value.tag, site),
        )

    def combine(self, selector, *values):
        require(
            values and len({self.type_of(v) for v in values}) == 1,
            "incompatible alternatives",
        )
        first = values[0]
        if not isinstance(first, Aggregate):
            return super().combine(selector, *values)
        self.charge(sum(len(v.fields) + len(v.cases) for v in values))
        cases = frozenset().union(*(v.cases for v in values))
        fields = {}
        for value in values:
            for field, leaf in value.fields.items():
                fields[field] = join(fields.get(field, selector), leaf)
        # Selecting two constructors of the same known case cannot change
        # the tag. Payloads can still differ in that case.
        tag = join(*(v.tag for v in values))
        if len(cases) > 1:
            tag = join(tag, selector)
        return Aggregate(first.name, fields, cases, tag)

    def construct(self, e, visit):
        name = e["type"]
        kind = e["kind"]
        shape = self.types[name]
        cases = frozenset()
        fields = {}
        if kind == "variant":
            require(
                shape["kind"] == "variant" and e["case"] in shape["cases"],
                "invalid case",
            )
            cases = frozenset([e["case"]])
            allowed = shape["cases"][e["case"]]
        else:
            require(shape["kind"] == "record", "invalid record")
            allowed = shape["fields"]
            if kind == "update":
                base = visit(e["base"])
                require(self.type_of(base) == name, "invalid update base")
                fields = base.fields.copy()
        changed = set()
        self.charge(len(allowed) + len(e["fields"]))
        for init in e["fields"]:
            f = init["field"]
            require(f in allowed and f not in changed, "invalid initializer")
            changed.add(f)
            fields[f] = scalar(visit(init["value"]))
        require(fields.keys() == set(allowed), "missing field")
        return Aggregate(name, fields, cases, Value({}))

    def match(self, e, env, pc, depth):
        site = e["id"]
        subject = self.expr(e["scrutinee"], env, pc, depth + 1)
        require(isinstance(subject, Aggregate) and subject.cases, "expected variant")
        declared = self.types[subject.name]["cases"]
        remaining = {case: Value({}) for case in subject.cases}
        results = []
        for arm in e["arms"]:
            self.charge(1 + len(remaining) + len(arm["bindings"]))
            case = arm["case"]
            require(case is None or case in declared, "unknown match case")
            allowed = declared[case] if case is not None else []
            bindings = {b["field"]: identifier(b["binding"]) for b in arm["bindings"]}
            require(
                bindings.keys() == set(allowed)
                and len(arm["bindings"]) == len(bindings)
                and len(set(bindings.values())) == len(bindings),
                "bad pattern binding",
            )
            active = (
                sorted(remaining)
                if case is None
                else [case]
                if case in remaining
                else []
            )
            if not active:
                continue
            local = env.copy()
            for field, binding in bindings.items():
                require(binding not in local, "duplicate binding")
                local[binding] = self.step(subject.fields[field], site)
            discriminator = Value({})
            if len(active) < len(subject.cases):
                discriminator = self.step(control(subject.tag), site)
            entry = join(discriminator, *(remaining[c] for c in active))
            if arm["guard"] is not None:
                test = self.expr(arm["guard"], local, join(pc, entry), depth + 1)
                decision = self.step(control(scalar(test)), site)
                entry = join(entry, decision)
                # A failed guard matters only for cases this arm tested.
                for c in active:
                    # A later wildcard can still cover all cases, yet enter
                    # conditionally because this case tested a guard first.
                    remaining[c] = join(remaining[c], discriminator, decision)
            else:
                for c in active:
                    del remaining[c]
            value = self.expr(
                arm["value"], local, join(pc, self.step(entry, site)), depth + 1
            )
            results.append(self.combine(entry, scalar(value)))
        require(not remaining and results, "incomplete match")
        return self.combine(Value({}), *results)

    def expr(self, e, env, pc, depth):
        kind = e["kind"]
        if kind not in ("record", "variant", "update", "match", "place", "project"):
            return super().expr(e, env, pc, depth)
        self.visit_budget(depth)
        site = identifier(e["id"])

        def visit(child):
            return self.expr(child, env, pc, depth + 1)

        if kind == "place":
            require(e["root"] in env, "unresolved value")
            value = env[e["root"]]
            if not e["fields"]:
                return value
            require(len(e["fields"]) == 1, "unsupported projection")
            field = e["fields"][0]
        elif kind == "project":
            value = visit(e["base"])
            field = e["field"]
        elif kind == "match":
            return self.step(self.match(e, env, pc, depth), site)
        else:
            return self.step(self.construct(e, visit), site)
        require(
            isinstance(value, Aggregate) and not value.cases and field in value.fields,
            "invalid field projection",
        )
        return self.step(value.fields[field], site)
