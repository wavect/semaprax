"""Independently check a tuple exercise against its authenticated graph."""

import math
import re
import struct
from backends import require, review

FLOATS = {
    "f32": (32, ">f", "float32", "f32", "3f800000"),
    "f64": (64, ">d", "float64", "", "3ff0000000000000"),
}


def float_value(ty, text):
    """Decode tagged bits without the verifier's spelling or solver code."""
    require(ty in FLOATS and type(text) is str, "invalid float")
    width, code, _, suffix, _ = FLOATS[ty]
    match = re.fullmatch(ty + r":(nan|[0-9a-f]{%d})" % (width // 4), text)
    require(match is not None, "invalid float")
    bits = match.group(1)
    if bits == "nan":
        return bits, f"(0.0{suffix} / 0.0{suffix})"
    number = struct.unpack(code, bytes.fromhex(bits))[0]
    require(not math.isnan(number), "NaN payload is not portable")
    if math.isinf(number):
        return bits, f"({'-' if number < 0 else ''}1.0{suffix} / 0.0{suffix})"
    source = repr(number)
    if "." not in source:
        mantissa, mark, exponent = source.partition("e")
        source = mantissa + ".0" + mark + exponent
    require(struct.pack(code, float(source)).hex() == bits, "float spelling changed")
    return bits, source + suffix


def float_guard(place, ty, text):
    bits, source = float_value(ty, text)
    if bits == "nan":
        return f"({place} != {place})"
    if float(struct.unpack(FLOATS[ty][1], bytes.fromhex(bits))[0]) == 0.0:
        suffix = FLOATS[ty][3]
        sign = "<" if bits[0] == "8" else ">"
        return f"{place} == 0.0{suffix} && 1.0{suffix} / {place} {sign} 0.0{suffix}"
    return f"{place} == {source}"


def width_value(ty, text):
    require(ty in ("i32", "u8", "usize") and type(text) is str, "invalid integer width")
    match = re.fullmatch(r"(0|-?[1-9][0-9]*)" + ty, text)
    require(match is not None, "invalid integer width")
    number = int(match.group(1))
    lo, hi = {"i32": (-(2**31), 2**31 - 1), "u8": (0, 255), "usize": (0, 2**64 - 1)}[ty]
    require(lo <= number <= hi, "integer width out of range")
    return number


def char_value(text):
    require(type(text) is str, "invalid character")
    match = re.fullmatch(r"'\\u\{([0-9a-f]{1,6})\}'", text)
    require(match is not None, "invalid character")
    code = int(match.group(1), 16)
    require(
        0 <= code <= 0x10FFFF
        and not 0xD800 <= code <= 0xDFFF
        and format(code, "x") == match.group(1),
        "invalid Unicode scalar",
    )
    return code


def validate(graph, node, helper, case, source):
    try:
        return _validate(graph, node, helper, case, source)
    except (KeyError, IndexError, TypeError, AttributeError, UnicodeError) as error:
        raise ValueError("invalid tuple exercise wrapper") from error


def _validate(graph, node, helper, case, source):
    require(
        type(source) is bytes and type(graph) is dict and type(graph["nodes"]) is list,
        "invalid tuple exercise",
    )
    nodes = {n["id"]: n for n in graph["nodes"]}
    require(
        len(nodes) == len(graph["nodes"])
        and node["id"] in nodes
        and review.encode(nodes[node["id"]]) == review.encode(node)
        and node["kind"] == "function"
        and node["persistent"] is True
        and node["identity_origin"] == "explicit"
        and node["effects"] == []
        and len(node["params"]) == 1,
        "invalid tuple target",
    )

    def layout(ty):
        matches = [
            n
            for n in nodes.values()
            if n.get("kind") == "record" and n.get("type_id") == ty
        ]
        require(len(matches) == 1, "invalid tuple record")
        record = matches[0]
        require(
            record.get("persistent") is True
            and record.get("identity_origin") == "explicit"
            and not record.get("invariants")
            and type(record["fields"]) is list
            and 2 <= len(record["fields"]) <= 4
            and len(set(record["fields"])) == len(record["fields"]),
            "invalid tuple layout",
        )
        fields = []
        for i, key in enumerate(record["fields"]):
            field = nodes[key]
            require(
                field["kind"] == "field"
                and field["owner"] == record["id"]
                and type(field["index"]) is int
                and field["index"] == i
                and field["type_id"]
                in ("i64", "bool", "char", "i32", "u8", "usize", "f32", "f64")
                and field["persistent"] is True
                and field["identity_origin"] == "explicit"
                and field["name"] == ("first", "second", "third", "fourth")[i]
                and field["id"] == record["id"] + "." + field["name"],
                "invalid tuple field",
            )
            fields.append(field)
        kinds = [field["type_id"] for field in fields]
        require(
            record["name"] == "Tuple" + "".join(k.capitalize() for k in kinds)
            and record["id"].endswith(".tuple_" + "_".join(kinds))
            and ty == f"nominal:{len(record['id'].encode())}:{record['id']}:0:",
            "invalid tuple name",
        )
        return record, fields

    def literal(ty, text):
        require(type(text) is str, "invalid scalar")
        if ty in FLOATS:
            return float_value(ty, text)[1]
        if ty == "bool":
            require(text in ("true", "false"), "invalid boolean")
        elif ty == "char":
            char_value(text)
        elif ty in ("i32", "u8", "usize"):
            width_value(ty, text)
        else:
            require(
                ty == "i64"
                and re.fullmatch(r"0|-?[1-9][0-9]{0,18}", text)
                and -(1 << 63) <= int(text) < (1 << 63),
                "invalid integer",
            )
        return text

    def fields_for(fields, values):
        require(
            type(values) is list and len(values) == len(fields), "invalid field values"
        )
        spelled = []
        for field, value in zip(fields, values, strict=True):
            require(
                type(value) is dict
                and set(value) == {"id", "value"}
                and value["id"] == field["id"],
                "invalid field identity",
            )
            spelled.append(literal(field["type_id"], value["value"]))
        return spelled

    def guard_for(field, text):
        place = f"spxTuple.{field['name']}"
        if field["type_id"] in FLOATS:
            return float_guard(place, field["type_id"], text)
        return f"{place} == {text}"

    _, output = layout(node["return_type_id"])
    expected = case["expected"]
    require(
        type(expected) is dict
        and set(expected) == {"tuple", "fields"}
        and expected["tuple"] == node["return_type_id"],
        "invalid tuple expectation",
    )
    fields_for(output, expected["fields"])
    require(type(case["args"]) is list and len(case["args"]) == 1, "invalid input")
    param = node["params"][0]
    require(param["ownership_mode"] == "value", "invalid input ownership")
    if param["type_id"] in ("i64", "bool"):
        source_arg = literal(param["type_id"], case["args"][0])
        input_record, input_fields = None, None
    else:
        input_record, input_fields = layout(param["type_id"])
        spelled = fields_for(input_fields, case["fields"])
        source_arg = (
            input_record["name"]
            + " { "
            + ", ".join(
                f"{f['name']}: {text}"
                for f, text in zip(input_fields, spelled, strict=True)
            )
            + " }"
        )
        require(
            case["args"][0] == source_arg and len(source_arg.encode()) <= 4096,
            "tuple literal mismatch",
        )
    require(
        node["name"].isascii() and node["name"].isidentifier(),
        "invalid target spelling",
    )
    guards = " && ".join(
        guard_for(f, v["value"])
        for f, v in zip(output, expected["fields"], strict=True)
    )
    seed_case = {k: case[k] for k in ("args", "expected", "origin")}
    if "fields" in case:
        seed_case["fields"] = case["fields"]
    suffix_id = review.digest(source + review.encode(seed_case))[7:23]
    selector = f"proof.tuple.exercise.{suffix_id}"
    suffix = (
        f'\n@id("{selector}") fn spxTupleExercise{suffix_id}() -> i64 '
        f"{{ let spxTuple = {node['name']}({source_arg}); if {guards} {{ 1 }} else {{ 0 }} }}\n"
    )
    require(
        case["selector"] == selector
        and case["wrapper_suffix"] == suffix
        and case["wrapper"] == review.digest(source + suffix.encode()),
        "tuple suffix drift",
    )
    require(
        helper["id"] == selector
        and helper["name"] == f"spxTupleExercise{suffix_id}"
        and helper["kind"] == "function"
        and helper["persistent"] is True
        and helper["identity_origin"] == "explicit"
        and helper["params"] == []
        and helper["return_type_id"] == "i64"
        and helper["effects"] == []
        and helper["requires_graph"] == []
        and helper["ensures_graph"] == []
        and helper["calls"] == [node["id"]],
        "invalid tuple helper",
    )

    def expr(value, kind, ty):
        require(
            type(value) is dict
            and value.get("kind") == kind
            and value.get("type_id") == ty
            and value.get("ownership_mode") == "value"
            and type(value.get("id")) is str,
            "invalid helper expression",
        )
        return value

    def float_bits(value, ty, bits):
        width, _, kind, _, _ = FLOATS[ty]
        number = int(bits, 16)
        if number >> (width - 1):
            value = expr(value, "unary", ty)
            require(value["op"] == "-", "invalid float sign")
            value, number = value["value"], number ^ (1 << (width - 1))
        value = expr(value, kind, ty)
        require(value.get("bits") == f"{number:0{width // 4}x}", "float bits drift")

    def float_expr(value, ty, text):
        bits, _ = float_value(ty, text)
        width, code, _, _, one = FLOATS[ty]
        zero = "0" * (width // 4)
        finite = bits != "nan" and math.isfinite(
            struct.unpack(code, bytes.fromhex(bits))[0]
        )
        if finite:
            float_bits(value, ty, bits)
            return
        value = expr(value, "binary", ty)
        require(value["op"] == "/", "invalid nonfinite constructor")
        top = zero if bits == "nan" else one
        if bits != "nan" and int(bits, 16) >> (width - 1):
            top = f"{int(one, 16) | (1 << (width - 1)):x}"
        float_bits(value["left"], ty, top)
        float_bits(value["right"], ty, zero)

    def scalar_expr(value, ty, text):
        if ty in FLOATS:
            float_expr(value, ty, text)
        elif ty == "bool":
            value = expr(value, "bool", ty)
            require(
                type(value["value"]) is bool and value["value"] == (text == "true"),
                "boolean drift",
            )
        elif ty == "char":
            value = expr(value, "char", ty)
            require(
                type(value.get("value")) is int and value["value"] == char_value(text),
                "character drift",
            )
        elif ty == "usize":
            value = expr(value, "usize", ty)
            raw = value.get("value")
            require(
                type(raw) is str and raw == str(width_value(ty, text)), "usize drift"
            )
        elif ty in ("i32", "u8"):
            sign = 1
            if value.get("kind") == "unary":
                value = expr(value, "unary", ty)
                require(ty == "i32" and value["op"] == "-", "invalid sign")
                value, sign = value["value"], -1
            value = expr(value, "int32" if ty == "i32" else "uint8", ty)
            require(
                type(value.get("value")) is int
                and sign * value["value"] == width_value(ty, text),
                "integer width drift",
            )
        else:
            if value.get("kind") == "unary":
                value = expr(value, "unary", ty)
                require(value["op"] == "-", "invalid sign")
                value = expr(value["value"], "int", ty)
                actual = "-" + str(value["value"])
            else:
                value = expr(value, "int", ty)
                actual = value["value"]
            require(type(value["value"]) is str and actual == text, "integer drift")

    body = expr(helper["body"], "block", "i64")
    require(len(body["statements"]) == 1, "invalid staging")
    statement = body["statements"][0]
    require(
        statement["kind"] == "let"
        and not statement.get("mutable", False)
        and statement["binding"]["name"] == "spxTuple"
        and statement["binding"]["type_id"] == node["return_type_id"],
        "invalid binding",
    )
    binding = statement["binding"]["id"]
    call = expr(statement["value"], "call", node["return_type_id"])
    require(call["callee"] == node["id"] and len(call["args"]) == 1, "wrong call")
    argument = call["args"][0]
    if input_fields is None:
        scalar_expr(argument, param["type_id"], source_arg)
    else:
        argument = expr(argument, "construct_record", param["type_id"])
        require(
            argument["record"] == input_record["id"]
            and len(argument["fields"]) == len(input_fields),
            "wrong input record",
        )
        for item, field, value in zip(
            argument["fields"], input_fields, case["fields"], strict=True
        ):
            require(item["field"] == field["id"], "wrong input field")
            scalar_expr(item["value"], field["type_id"], value["value"])
    choice = expr(body["tail"], "if", "i64")
    for branch, text in ((choice["then"], "1"), (choice["else"], "0")):
        branch = expr(branch, "block", "i64")
        require(branch["statements"] == [], "unexpected branch statements")
        scalar_expr(branch["tail"], "i64", text)
    pending, comparisons = [choice["condition"]], []
    while pending:
        item = pending.pop()
        if item.get("kind") == "binary" and item.get("op") == "&&":
            expr(item, "binary", "bool")
            pending.extend((item["right"], item["left"]))
        else:
            comparisons.append(item)

    def guarded_place(value, field):
        place = expr(value, "place", field["type_id"])
        require(
            place["place"]
            == {
                "root": binding,
                "projections": [{"kind": "field", "field": field["id"]}],
            },
            "wrong guarded field",
        )

    remaining = iter(comparisons)

    def comparison(op):
        item = next(remaining, None)
        require(item is not None, "wrong guard count")
        item = expr(item, "binary", "bool")
        require(item["op"] == op, "wrong guard")
        return item

    for field, value in zip(output, expected["fields"], strict=True):
        ty, text = field["type_id"], value["value"]
        bits = float_value(ty, text)[0] if ty in FLOATS else None
        if bits == "nan":
            # NaN is the only value that differs from itself.
            item = comparison("!=")
            guarded_place(item["left"], field)
            guarded_place(item["right"], field)
            continue
        item = comparison("==")
        guarded_place(item["left"], field)
        if bits is None or int(bits, 16) & ((1 << (FLOATS[ty][0] - 1)) - 1):
            scalar_expr(item["right"], ty, text)
            continue
        # Equality conflates the zeros. The reciprocal's sign separates them.
        zero = "0" * len(bits)
        float_bits(item["right"], ty, zero)
        item = comparison("<" if int(bits, 16) else ">")
        reciprocal = expr(item["left"], "binary", ty)
        require(reciprocal["op"] == "/", "wrong zero sign guard")
        float_bits(reciprocal["left"], ty, FLOATS[ty][4])
        guarded_place(reciprocal["right"], field)
        float_bits(item["right"], ty, zero)
    require(next(remaining, None) is None, "wrong guard count")
