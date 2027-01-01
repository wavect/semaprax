"""Translate v16 Copy scalar matches before call expansion or induction."""

from regression import require
import variant_terms as terms


def literal(pattern, ty):
    require(
        set(pattern) == {"kind", "id", "type", "value"}
        and pattern["kind"] == "literal_pattern"
        and pattern["type"] == {"kind": "primitive", "name": ty}
        and type(pattern["value"]) is str,
        "invalid scalar pattern literal",
    )
    text = pattern["value"]
    if ty == "bool":
        require(text in ("true", "false"), "invalid bool pattern")
        return terms.expression("bool", ty, value=text == "true")
    require(0 < len(text) <= 20, "invalid integer pattern")
    number = int(text)
    require(
        str(number) == text and -(1 << 63) <= number < 1 << 63, "invalid i64 pattern"
    )
    return terms.literal(number)


class Lower(terms.Lower):
    def __init__(self):
        super().__init__({})
        self.matches = 0

    def scalar(self, e, env, t):
        # Count source scopes against the input budget, but a block without
        # statements has no bindings or evaluation steps of its own. Avoid
        # charging callers for it again at every expansion site.
        if e["kind"] == "block" and e["statements"] == []:
            self.check(e, t)
            return self.scalar(e["tail"], env, t)
        return super().scalar(e, env, t)

    def match(self, e, t, env):
        self.matches += 1
        subject = e["scrutinee"]
        ty = subject["type_id"]
        arms = e["arms"]
        require(
            e.get("exhaustive") is False
            and ty in terms.SCALARS
            and type(arms) is list
            and 1 <= len(arms) <= 32,
            "invalid scalar match",
        )
        # Even a wildcard must evaluate a failing selector. All literal tests
        # and whole-value bindings below read one immutable temporary.
        statements = []
        selected = self.bind(self.scalar(subject, env, ty), statements)
        alternatives = []
        for i, arm in enumerate(arms):
            require(
                arm["kind"] == "match_arm"
                and set(arm) - {"guard"} == {"id", "kind", "pattern", "value"},
                "invalid scalar arm",
            )
            p = arm["pattern"]
            kind = p["kind"]
            local = dict(env)
            catch_all = kind in ("wildcard_pattern", "binding_pattern")
            if catch_all:
                test = terms.expression("bool", "bool", value=True)
                if kind == "binding_pattern":
                    b = p["binding"]
                    require(
                        set(p) == {"id", "kind", "binding"}
                        and b["type_id"] == ty
                        and b["ownership_mode"] == "value"
                        and type(b["id"]) is str
                        and b["id"]
                        and b["id"] not in local,
                        "invalid scalar binding",
                    )
                    local[b["id"]] = (ty, selected)
                else:
                    require(set(p) == {"id", "kind"}, "invalid wildcard")
            else:
                if kind == "or_pattern":
                    items = p["alternatives"]
                    require(
                        set(p) == {"id", "kind", "alternatives"}
                        and type(items) is list
                        and 2 <= len(items) <= 32,
                        "invalid scalar alternatives",
                    )
                else:
                    items = [p]
                test = terms.binary("==", selected, literal(items[0], ty))
                for item in items[1:]:
                    test = terms.binary(
                        "||", test, terms.binary("==", selected, literal(item, ty))
                    )
            if "guard" in arm:
                guard = arm["guard"]
                require(
                    set(guard) == {"id", "kind", "condition"}
                    and guard["kind"] == "guard",
                    "invalid guard",
                )
                condition = self.scalar(guard["condition"], local, "bool")
                test = condition if catch_all else terms.binary("&&", test, condition)
            value = self.scalar(arm["value"], local, t)
            if i + 1 == len(arms):
                require(
                    catch_all and "guard" not in arm, "missing final scalar catch-all"
                )
                tail = value
            else:
                alternatives.append((test, value))
        for test, value in reversed(alternatives):
            tail = terms.choose(test, value, tail)
        return terms.expression("block", t, statements=statements, tail=tail)


def check_bindings(node):
    # Substitution removes pattern declarations. Check for collisions before
    # a duplicate ID could disappear or capture an outer place. The original
    # graph cannot refer to a temporary created by the translation.
    declared = set()

    def register(binding):
        key = binding["id"]
        require(
            type(key) is str
            and key
            and key not in declared
            and not key.startswith(terms.PREFIX),
            "ambiguous scalar binding",
        )
        declared.add(key)

    for param in node["params"]:
        register(param)
    register(node["result"])
    todo = [node["body"], node["requires_graph"], node["ensures_graph"]]
    while todo:
        item = todo.pop()
        if type(item) is list:
            todo.extend(item)
        elif type(item) is dict:
            if item.get("kind") in ("let", "binding_pattern"):
                register(item["binding"])
            if item.get("kind") == "place":
                root = item["place"]["root"]
                require(
                    type(root) is str and not root.startswith(terms.PREFIX),
                    "reserved match temporary",
                )
            todo.extend(item.values())


def expand(nodes):
    total = 0
    for node in nodes.values():
        check_bindings(node)
        lower = Lower()
        for key in ("requires_graph", "ensures_graph"):
            node[key] = [
                dict(lower.scalar(c, {}, "bool"), id=c["id"]) for c in node[key]
            ]
        node["body"] = lower.scalar(node["body"], {}, node["return_type_id"])
        total += lower.matches
    require(total, "expected scalar match")
