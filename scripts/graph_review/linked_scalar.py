"""Bounded dependency flow for scalar pattern matches."""

from linked_flow import Value, control, identifier, join, require


def scalar(value):
    require(isinstance(value, Value) and not value.targets, "expected scalar leaf")
    return value


def match(analysis, e, env, pc, depth):
    site = identifier(e["id"])
    subject = scalar(analysis.expr(e["scrutinee"], env, pc, depth + 1))
    arms = e["arms"]
    require(type(arms) is list and 0 < len(arms) <= 64, "invalid match arms")
    fallthrough = Value({})
    results = []
    covered = set()
    complete = False
    for arm in arms:
        require(
            not complete
            and type(arm) is dict
            and set(arm) == {"pattern", "guard", "value"},
            "invalid match arm",
        )
        pattern = arm["pattern"]
        require(type(pattern) is dict and "kind" in pattern, "invalid scalar pattern")
        kind = pattern["kind"]
        local = env.copy()
        if kind in ("literal", "or"):
            require(
                set(pattern)
                == ({"kind", "value"} if kind == "literal" else {"kind", "values"}),
                "invalid literal pattern",
            )
            values = [pattern["value"]] if kind == "literal" else pattern["values"]
            require(
                type(values) is list
                and 0 < len(values) <= 64
                and all(type(v) in (bool, int, str) for v in values),
                "invalid literals",
            )
            decision = analysis.step(control(subject), site)
            entry = join(fallthrough, decision)
            if arm["guard"] is None:
                covered.update((type(v), v) for v in values)
        else:
            require(kind in ("wildcard", "binding"), "unsupported scalar pattern")
            require(
                set(pattern)
                == ({"kind"} if kind == "wildcard" else {"kind", "binding"}),
                "invalid irrefutable pattern",
            )
            if kind == "binding":
                binding = identifier(pattern["binding"])
                require(binding not in local, "duplicate binding")
                local[binding] = analysis.step(subject, site)
            decision = Value({})
            entry = fallthrough
        if arm["guard"] is not None:
            test = scalar(
                analysis.expr(arm["guard"], local, join(pc, entry), depth + 1)
            )
            guard = analysis.step(control(test), site)
            entry = join(entry, guard)
            fallthrough = join(fallthrough, decision, guard)
        else:
            fallthrough = join(fallthrough, decision)
            complete = (
                kind in ("wildcard", "binding")
                or {(bool, True), (bool, False)} <= covered
            )
        value = analysis.expr(arm["value"], local, join(pc, entry), depth + 1)
        results.append((entry, value))
    require(complete, "incomplete scalar match")
    return analysis.alternatives(results)
