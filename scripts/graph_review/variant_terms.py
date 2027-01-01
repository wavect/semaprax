"""Lower local Copy variants in a freshly checked module to immutable scalar lets."""

from regression import require

SCALARS = ("bool", "i64")
PREFIX = "$checked-variant."


def expression(kind, t, **fields):
    return dict(kind=kind, type_id=t, ownership_mode="value", **fields)


def literal(n):
    return expression("int", "i64", value=str(n))


def default(t):
    return literal(0) if t == "i64" else expression("bool", "bool", value=False)


def binary(op, left, right):
    return expression("binary", "bool", op=op, left=left, right=right)


def choose(condition, yes, no):
    require(yes["type_id"] == no["type_id"], "inconsistent branch types")
    return expression(
        "if", yes["type_id"], condition=condition, then=yes, **{"else": no}
    )


def layouts(graph):
    index = {n["id"]: n for n in graph["nodes"]}

    def children(parent, key, kind):
        ids = parent[key]
        require(
            type(ids) is list and len(ids) <= 16 and len(set(ids)) == len(ids),
            "invalid variant layout",
        )
        for i, k in enumerate(ids):
            child = index[k]
            require(
                child["kind"] == kind
                and child["owner"] == parent["id"]
                and type(child["index"]) is int
                and child["index"] == i,
                "invalid variant member",
            )
            yield child

    result = {}
    for node in graph["nodes"]:
        if node["kind"] != "variant" or node.get("identity_origin") == "compiler_owned":
            continue
        t = node["type_id"]
        require(
            type(t) is str
            and t
            and t not in result
            and t not in SCALARS
            and node["type_parameters"] == [],
            "expected monomorphic variant",
        )
        cases = {}
        for case in children(node, "cases", "variant_case"):
            fields = {
                f["id"]: f["type_id"] for f in children(case, "fields", "case_field")
            }
            require(
                all(v in SCALARS for v in fields.values()),
                "expected Copy scalar payloads",
            )
            cases[case["id"]] = fields
        require(cases, "empty variant")
        result[t] = (node["id"], cases)
    return result


def pattern_cases(pattern, layout):
    """Return accepted case IDs in source order. Only a single case can bind."""
    owner, cases = layout
    kind = pattern["kind"]
    if kind == "wildcard_pattern":
        require(set(pattern) == {"id", "kind"}, "invalid variant wildcard")
        return tuple(cases)
    if kind == "variant_pattern":
        require(
            pattern["variant"] == owner and pattern["case"] in cases,
            "wrong variant case",
        )
        return (pattern["case"],)

    require(
        kind == "or_pattern" and set(pattern) == {"id", "kind", "alternatives"},
        "unsupported variant pattern",
    )
    items = pattern["alternatives"]
    require(
        type(items) is list and 2 <= len(items) <= len(cases),
        "invalid case count",
    )
    accepted = []
    ids = {pattern["id"]}
    for item in items:
        require(
            type(item) is dict
            and set(item) == {"id", "kind", "variant", "case", "fields"}
            and type(item["id"]) is str
            and item["id"]
            and item["id"] not in ids
            and item["kind"] == "variant_pattern"
            and item["variant"] == owner
            and item["case"] in cases
            and item["case"] not in accepted
            and not cases[item["case"]]
            and item["fields"] == [],
            "invalid payload-free case alternative",
        )
        ids.add(item["id"])
        accepted.append(item["case"])
    return tuple(accepted)


class Lower:
    def __init__(self, types):
        self.types = types
        self.serial = 0
        self.steps = 0

    def check(self, e, t):
        self.steps += 1
        require(
            self.steps <= 512 and e["type_id"] == t and e["ownership_mode"] == "value",
            "invalid or excessive variant expression",
        )

    def bind(self, value, out):
        self.serial += 1
        require(self.serial <= 64, "variant expansion limit")
        key = PREFIX + str(self.serial)
        t = value["type_id"]
        binding = dict(id=key, type_id=t, ownership_mode="value")
        out.append(dict(kind="let", binding=binding, value=value))
        return expression("place", t, place=dict(root=key, projections=[]))

    def construct(self, e, t, env, out):
        # Store a leaf ordinal once. Repeating a case in two branches may select
        # different payloads. Each selected field runs once in source order,
        # even when every arm discards it. No off-path computation is forced.
        owner, cases = self.types[t]
        leaves = []

        def select(node):
            self.check(node, t)
            k = node["kind"]
            if k == "if":
                return choose(
                    self.scalar(node["condition"], env, "bool"),
                    select(node["then"]),
                    select(node["else"]),
                )
            if k == "block":
                require(node["statements"] == [], "expected a constructor branch")
                return select(node["tail"])
            require(
                k == "construct_variant"
                and node["variant"] == owner
                and node["case"] in cases
                and len(leaves) < 16,
                "unsupported constructor",
            )
            leaves.append(node)
            return literal(len(leaves) - 1)

        if e["kind"] == "place":
            self.check(e, t)
            p = e["place"]
            require(
                p["projections"] == [] and env[p["root"]][0] == t,
                "invalid variant place",
            )
            return env[p["root"]][1]
        selected = self.bind(select(e), out)
        # Declarative defaults fill inactive slots only. A payload read is
        # reachable only within a matching arm below.
        tags = {k: default("bool") for k in cases}
        fields = {f: default(kind) for fs in cases.values() for f, kind in fs.items()}
        for i, leaf in enumerate(leaves):
            case = leaf["case"]
            active = binary("==", selected, literal(i))
            tags[case] = binary("||", tags[case], active)
            pending = dict(cases[case])
            for pair in leaf["fields"]:
                field = pair["field"]
                require(field in pending, "unknown or duplicate payload field")
                value = self.scalar(pair["value"], env, pending.pop(field))
                fields[field] = self.bind(choose(active, value, fields[field]), out)
            require(not pending, "missing constructor fields")
        return tags, fields

    def match(self, e, t, env):
        out = []
        scrutinee = e["scrutinee"]
        ty = scrutinee["type_id"]
        require(ty in self.types, "expected a local Copy variant")
        owner, cases = self.types[ty]
        tags, fields = self.construct(scrutinee, ty, env, out)
        covered = set()
        arms = []
        require(1 <= len(e["arms"]) <= 32, "invalid arm count")
        for arm in e["arms"]:
            require(arm["kind"] == "match_arm", "invalid arm")
            pattern = arm["pattern"]
            local = dict(env)
            accepted = pattern_cases(pattern, (owner, cases))
            if pattern["kind"] == "wildcard_pattern":
                test = expression("bool", "bool", value=True)
            else:
                test = tags[accepted[0]]
                for case in accepted[1:]:
                    test = binary("||", test, tags[case])
            if pattern["kind"] == "variant_pattern":
                case = accepted[0]
                pending = dict(cases[case])
                for pair in pattern["fields"]:
                    f, b = pair["field"], pair["binding"]
                    require(
                        f in pending
                        and b["type_id"] == pending.pop(f)
                        and b["ownership_mode"] == "value"
                        and b["id"] not in local,
                        "invalid field binding",
                    )
                    local[b["id"]] = (b["type_id"], fields[f])
                require(not pending, "unsupported partial pattern")
            if "guard" in arm:
                guard = arm["guard"]
                require(guard["kind"] == "guard", "invalid guard")
                test = binary(
                    "&&", test, self.scalar(guard["condition"], local, "bool")
                )
            else:
                covered.update(accepted)
            arms.append((test, self.scalar(arm["value"], local, t)))
        require(covered == set(cases), "missing unguarded case")
        # No default arm is reachable after the coverage check. Preserve all
        # pattern/guard tests, including any unreachable syntactic calls.
        tail = default(t)
        for test, value in reversed(arms):
            tail = choose(test, value, tail)
        return expression("block", t, statements=out, tail=tail)

    def scalar(self, e, env, t):
        self.check(e, t)
        require(t in SCALARS, "expected scalar result")
        k = e["kind"]
        if k == "match":
            return self.match(e, t, env)
        if k == "place":
            p = e["place"]
            if p["root"] in env:
                kind, value = env[p["root"]]
                require(p["projections"] == [] and kind == t, "invalid payload read")
                return value
            return e
        if k == "block":
            local = dict(env)
            out = []
            for stmt in e["statements"]:
                require(
                    stmt["kind"] == "let" and stmt.get("mutable", False) is False,
                    "expected immutable let",
                )
                b = stmt["binding"]
                ty = b["type_id"]
                require(
                    b["ownership_mode"] == "value" and b["id"] not in local,
                    "invalid binding",
                )
                if ty in self.types:
                    local[b["id"]] = (ty, self.construct(stmt["value"], ty, local, out))
                else:
                    out.append(dict(stmt, value=self.scalar(stmt["value"], local, ty)))
            return dict(e, statements=out, tail=self.scalar(e["tail"], local, t))
        if k == "if":
            return dict(
                e,
                condition=self.scalar(e["condition"], env, "bool"),
                then=self.scalar(e["then"], env, t),
                **{"else": self.scalar(e["else"], env, t)},
            )
        if k == "unary":
            return dict(e, value=self.scalar(e["value"], env, t))
        if k == "binary":
            return dict(
                e,
                **{
                    side: self.scalar(e[side], env, e[side]["type_id"])
                    for side in ("left", "right")
                },
            )
        if k == "call":
            return dict(e, args=[self.scalar(a, env, a["type_id"]) for a in e["args"]])
        require(k in ("int", "bool"), "unsupported variant subexpression")
        return e


def expand(graph, nodes):
    types = layouts(graph)
    require(types, "no ordinary variant declaration")
    for node in nodes.values():
        lower = Lower(types)
        for key in ("requires_graph", "ensures_graph"):
            # Preserve clause identity even if the entire clause is a match.
            node[key] = [
                dict(lower.scalar(c, {}, "bool"), id=c["id"]) for c in node[key]
            ]
        node["body"] = lower.scalar(node["body"], {}, node["return_type_id"])
