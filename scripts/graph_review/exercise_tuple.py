"""Replay one tuple result with a checked, single-call equality wrapper."""

from pathlib import Path
import re

import record_contracts as records
import regression
import review
import tuple_float

require = regression.require


def _scalar(ty, value):
    """Validate one receipt value and return its source spelling."""
    require(type(value) is str, "invalid scalar literal")
    if ty in tuple_float.KINDS:
        return tuple_float.spelling(ty, value)
    if ty == "bool":
        require(value in ("true", "false"), "invalid boolean")
    elif ty == "char":
        match = re.fullmatch(r"'\\u\{([0-9a-f]{1,6})\}'", value)
        require(match is not None, "invalid character")
        require(
            records.char_literal(int(match.group(1), 16)) == value, "invalid character"
        )
    elif ty in ("i32", "u8", "usize"):
        match = re.fullmatch(r"(0|-?[1-9][0-9]*)" + ty, value)
        require(match is not None, "invalid integer width")
        require(
            records.width_literal(ty, int(match.group(1))) == value,
            "invalid integer width",
        )
    else:
        require(
            ty == "i64"
            and re.fullmatch(r"0|-?[1-9][0-9]{0,18}", value)
            and -(1 << 63) <= int(value) < (1 << 63),
            "invalid integer",
        )
    return value


def _guard(field, value):
    place = f"spxTuple.{field['name']}"
    if field["type_id"] in tuple_float.KINDS:
        return tuple_float.guard(place, field["type_id"], value)
    return f"{place} == {value}"


def run(compiler, work, data, binary, graph, node, case):
    require(
        isinstance(compiler, Path)
        and compiler.is_absolute()
        and isinstance(work, Path)
        and work.is_absolute()
        and work.is_dir()
        and type(data) is bytes
        and len(data) <= review.MAX_SOURCE,
        "invalid exercise inputs",
    )
    require(regression.file_digest(compiler) == binary, "compiler changed")
    original = graph["nodes"]
    nodes = {item["id"]: item for item in original}
    require(
        len(nodes) == len(original)
        and node["id"] in nodes
        and review.encode(nodes[node["id"]]) == review.encode(node)
        and node["kind"] == "function"
        and node["persistent"] is True
        and node["identity_origin"] == "explicit"
        and node["effects"] == []
        and len(node["params"]) == 1,
        "invalid target",
    )
    name = node["name"]
    require(name.isascii() and name.isidentifier(), "invalid target name")
    output = records.tuple_layout(nodes, node["return_type_id"])
    require(
        output is not None
        and type(case["expected"]) is dict
        and set(case["expected"]) == {"tuple", "fields"}
        and case["expected"]["tuple"] == node["return_type_id"]
        and type(case["expected"]["fields"]) is list
        and len(case["expected"]["fields"]) == len(output),
        "invalid expected tuple",
    )
    expected = case["expected"]["fields"]
    for field, value in zip(output, expected, strict=True):
        require(
            type(value) is dict
            and set(value) == {"id", "value"}
            and value["id"] == field["id"],
            "invalid expected field",
        )
        _scalar(field["type_id"], value["value"])
    require(
        type(case["args"]) is list
        and len(case["args"]) == 1
        and type(case["args"][0]) is str,
        "invalid arguments",
    )
    parameter = node["params"][0]
    input_layout = records.tuple_layout(nodes, parameter["type_id"])
    literal = case["args"][0]
    if input_layout is None:
        _scalar(parameter["type_id"], literal)
    else:
        fields = case["fields"]
        require(
            type(fields) is list and len(fields) == len(input_layout),
            "invalid tuple input",
        )
        spelled = []
        for field, value in zip(input_layout, fields, strict=True):
            require(
                type(value) is dict
                and set(value) == {"id", "value"}
                and value["id"] == field["id"],
                "invalid input field",
            )
            spelled.append(_scalar(field["type_id"], value["value"]))
        owners = [
            n
            for n in nodes.values()
            if n.get("kind") == "record" and n.get("type_id") == parameter["type_id"]
        ]
        require(len(owners) == 1, "invalid input tuple")
        owner = owners[0]["name"]
        require(owner.isascii() and owner.isidentifier(), "invalid tuple name")
        expected_literal = (
            owner
            + " { "
            + ", ".join(
                f"{f['name']}: {text}"
                for f, text in zip(input_layout, spelled, strict=True)
            )
            + " }"
        )
        require(
            literal == expected_literal and len(literal.encode()) <= 4096,
            "tuple input differs",
        )
    conditions = " && ".join(
        _guard(field, value["value"])
        for field, value in zip(output, expected, strict=True)
    )
    require(
        bool(conditions)
        and all(f["name"].isascii() and f["name"].isidentifier() for f in output),
        "invalid tuple layout",
    )
    suffix_id = review.digest(data + review.encode(case))[7:23]
    selector = f"proof.tuple.exercise.{suffix_id}"
    suffix = (
        f'\n@id("{selector}") fn spxTupleExercise{suffix_id}() -> i64 '
        f"{{ let spxTuple = {name}({literal}); if {conditions} {{ 1 }} else {{ 0 }} }}\n"
    )
    wrapped = data + suffix.encode()
    require(
        len(wrapped) <= review.MAX_SOURCE and selector not in nodes, "invalid wrapper"
    )
    raw, found = review.compile_snapshot(compiler, wrapped, binary)
    checked = review.decode(raw)
    current = {item["id"]: item for item in checked["nodes"]}
    require(
        found == binary
        and len(current) == len(checked["nodes"])
        and set(current) == set(nodes) | {selector}
        and all(
            review.encode(current[k]) == review.encode(v) for k, v in nodes.items()
        ),
        "wrapper changed original graph",
    )
    helper = current[selector]
    body = helper["body"]
    require(
        helper["calls"] == [node["id"]]
        and helper["params"] == []
        and helper["return_type_id"] == "i64"
        and helper["effects"] == []
        and helper["requires_graph"] == []
        and helper["ensures_graph"] == []
        and body["kind"] == "block"
        and len(body["statements"]) == 1,
        "invalid tuple helper",
    )
    stmt = body["statements"][0]
    require(
        stmt["kind"] == "let"
        and stmt["value"]["kind"] == "call"
        and stmt["value"]["callee"] == node["id"]
        and len(stmt["value"]["args"]) == 1
        and body["tail"]["kind"] == "if",
        "tuple call not staged once",
    )
    (work / "probe.spx").write_bytes(wrapped)
    observed = regression.evaluate(
        compiler, work, wrapped, {"revision": checked["revision"]}, helper, []
    )
    if observed["outcome"]["kind"] == "returned":
        require(observed["outcome"]["value"] in ("0", "1"), "invalid tuple comparison")
        observed["exact_tuple_match"] = observed["outcome"]["value"] == "1"
    observed.update(
        selector=selector, wrapper_suffix=suffix, wrapper=review.digest(wrapped)
    )
    return observed
