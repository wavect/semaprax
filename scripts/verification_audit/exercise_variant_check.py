"""Independently authenticate a variant exercise wrapper and its call."""

import re
from backends import require, review


def validate(graph, node, helper, case, source):
    """Check receipt suffix and selected checked helper; source is original bytes.

    The caller must bind helper to the graph compiled from source plus suffix.
    """
    require(type(source) is bytes and type(graph) is dict, "invalid variant source")
    nodes = graph["nodes"]
    index = {n["id"]: n for n in nodes}
    require(
        len(index) == len(nodes) and index.get(node["id"]) == node,
        "variant declaration drift",
    )

    def name(item):
        value = item["name"]
        require(
            type(value) is str and value.isascii() and value.isidentifier(),
            "invalid variant spelling",
        )
        return value

    def layout(ty):
        found = [
            n for n in nodes if n.get("kind") == "variant" and n.get("type_id") == ty
        ]
        require(
            len(found) == 1 and not found[0].get("type_parameters"), "invalid variant"
        )
        owner = found[0]
        cases = []
        for i, key in enumerate(owner["cases"]):
            c = index[key]
            require(
                c["kind"] == "variant_case"
                and c["owner"] == owner["id"]
                and c["index"] == i,
                "invalid variant case",
            )
            fields = []
            for j, field in enumerate(c["fields"]):
                f = index[field]
                require(
                    f["kind"] == "case_field"
                    and f["owner"] == key
                    and f["index"] == j
                    and f["type_id"] in ("i64", "bool"),
                    "invalid variant field",
                )
                fields.append(f)
            cases.append((c, fields))
        require(
            cases and len({c["id"] for c, _ in cases}) == len(cases), "invalid cases"
        )
        return owner, cases

    def scalar(ty, value):
        require(type(value) is str, "invalid scalar")
        if ty == "bool":
            require(value in ("true", "false"), "invalid boolean")
        else:
            require(
                ty == "i64"
                and re.fullmatch(r"0|-?[1-9][0-9]{0,18}", value)
                and -(1 << 63) <= int(value) < (1 << 63),
                "invalid integer",
            )
        return value

    def member(ty, value):
        owner, cases = layout(ty)
        require(
            type(value) is dict
            and set(value) == {"variant", "case", "fields"}
            and value["variant"] == owner["id"]
            and type(value["fields"]) is dict,
            "invalid variant value",
        )
        matches = [(c, fs) for c, fs in cases if c["id"] == value["case"]]
        require(len(matches) == 1, "invalid selected case")
        c, fields = matches[0]
        require(set(value["fields"]) == {f["id"] for f in fields}, "invalid payload")
        for f in fields:
            scalar(f["type_id"], value["fields"][f["id"]])
        return owner, c, fields, cases

    def spelling(ty, value):
        if ty in ("i64", "bool"):
            return scalar(ty, value)
        owner, c, fields, _ = member(ty, value)
        text = ", ".join(f"{name(f)}: {value['fields'][f['id']]}" for f in fields)
        return f"{name(owner)}::{name(c)} {{ {text} }}"

    require(
        type(case["args"]) is list and len(case["args"]) == len(node["params"]),
        "wrong argument count",
    )
    args = [
        spelling(p["type_id"], v)
        for p, v in zip(node["params"], case["args"], strict=True)
    ]
    call = f"{name(node)}({', '.join(args)})"
    ty = node["return_type_id"]
    expected = case["expected"]
    if ty not in ("i64", "bool"):
        owner, c, fields, cases = member(ty, expected)
        pattern = ", ".join(f"{name(f)}: spxV{i}" for i, f in enumerate(fields))
        guard = (
            " && ".join(
                f"spxV{i} == {expected['fields'][f['id']]}"
                for i, f in enumerate(fields)
            )
            or "true"
        )
        arm = f"{name(owner)}::{name(c)} {{ {pattern} }} => if {guard} {{ 1 }} else {{ 0 }},"
        fallback = " _ => 0," if len(cases) > 1 else ""
        call = f"match {call} {{ {arm}{fallback} }}"
    elif ty == "bool":
        scalar(ty, expected)
        call = f"if {call} {{ 1 }} else {{ 0 }}"
    else:
        scalar(ty, expected)
    suffix = review.digest(source)[7:23]
    identity = f"proof.replay.{suffix}"
    expected_suffix = (
        f'\n@id("{identity}") fn spxReplay{suffix}() -> i64 {{ {call} }}\n'
    )
    require(
        case["selector"] == identity
        and case["wrapper_suffix"] == expected_suffix
        and case["wrapper"] == review.digest(source + expected_suffix.encode()),
        "variant wrapper mismatch",
    )
    require(
        helper["id"] == identity
        and helper["name"] == f"spxReplay{suffix}"
        and helper["kind"] == "function"
        and helper["params"] == []
        and helper["return_type_id"] == "i64"
        and helper["calls"] == [node["id"]]
        and not helper["effects"]
        and not helper["requires_graph"]
        and not helper["ensures_graph"],
        "invalid checked variant helper",
    )
