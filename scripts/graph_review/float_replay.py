"""Reproduce an IEEE contract or conversion failure through the interpreter."""

import math
from pathlib import Path
import re
import struct
import tempfile

import body_replay
import list_replay
import regression
import review
from regression import require


def spelling(value, ty="f64"):
    if ty == "i64":
        require(
            type(value) is str and re.fullmatch(r"0|-?[1-9][0-9]*", value) is not None,
            "invalid integer witness",
        )
        number = int(value)
        require(-(1 << 63) <= number < (1 << 63), "integer witness out of range")
        return value
    width = 8 if ty == "f32" else 16
    require(
        ty in ("f32", "f64")
        and type(value) is str
        and (value == "nan" or re.fullmatch(rf"[0-9a-f]{{{width}}}", value)),
        "invalid floating witness",
    )
    suffix = "f32" if ty == "f32" else ""
    if value == "nan":
        return f"(0.0{suffix} / 0.0{suffix})"
    number = struct.unpack(">f" if ty == "f32" else ">d", bytes.fromhex(value))[0]
    require(not math.isnan(number), "NaN witness must use class marker")
    if math.isinf(number):
        sign = "-" if number < 0 else ""
        return f"({sign}1.0{suffix} / 0.0{suffix})"
    text = repr(number)
    if "e" in text:
        mantissa, exponent = text.split("e")
        if "." not in mantissa:
            mantissa += ".0"
        text = mantissa + "e" + exponent
    elif "." not in text:
        text += ".0"
    return text + suffix


def checked(expr, kind, ty):
    require(
        type(expr) is dict
        and type(expr.get("id")) is str
        and bool(expr["id"])
        and expr.get("kind") == kind
        and expr.get("type_id") == ty
        and expr.get("ownership_mode") == "value",
        "invalid floating argument graph",
    )


def finite(expr, bits, ty):
    width = 32 if ty == "f32" else 64
    if int(bits, 16) >> (width - 1):
        checked(expr, "unary", ty)
        require(expr.get("op") == "-", "wrong floating sign")
        expr = expr["value"]
        bits = f"{int(bits, 16) ^ (1 << (width - 1)):0{width // 4}x}"
    checked(expr, "float32" if ty == "f32" else "float64", ty)
    require(expr.get("bits") == bits, "floating literal bits changed")


def argument(expr, value, width=64):
    require(width in (32, 64), "invalid floating width")
    ty = "f32" if width == 32 else "f64"
    spelling(value, ty)
    positive = "7f800000" if ty == "f32" else "7ff0000000000000"
    negative = "ff800000" if ty == "f32" else "fff0000000000000"
    zero = "00000000" if ty == "f32" else "0000000000000000"
    one = "3f800000" if ty == "f32" else "3ff0000000000000"
    minus_one = "bf800000" if ty == "f32" else "bff0000000000000"
    if value == "nan" or value in (positive, negative):
        checked(expr, "binary", ty)
        require(expr.get("op") == "/", "invalid nonfinite constructor")
        finite(
            expr["left"],
            zero if value == "nan" else minus_one if value == negative else one,
            ty,
        )
        finite(expr["right"], zero, ty)
    else:
        finite(expr, value, ty)


def replay(
    compiler, binary, data, nodes, target, args, index, *, phase="ensures", code=None
):
    require(
        isinstance(compiler, Path)
        and compiler.is_absolute()
        and type(data) is bytes
        and len(data) <= review.MAX_SOURCE
        and type(nodes) is dict
        and type(target) is str
        and target in nodes
        and type(args) is list
        and 1 <= len(args) <= 4
        and type(index) is int
        and phase in ("requires", "body", "ensures")
        and (
            (code is None and phase == "ensures")
            or (type(code) is int and code in (1, 2))
        )
        and (phase != "body" or index == 0),
        "invalid floating replay input",
    )
    require(regression.file_digest(compiler) == binary, "compiler changed")
    node = nodes[target]
    name = node["name"]
    require(
        node["kind"] == "function"
        and node["persistent"] is True
        and node["identity_origin"] == "explicit"
        and node["effects"] == []
        and name.isascii()
        and name.isidentifier()
        and node["return_type_id"] in ("f64", "f32", "i64", "bool")
        and len(node["params"]) == len(args)
        and all(
            p["type_id"] in ("f64", "f32", "i64") and p["ownership_mode"] == "value"
            for p in node["params"]
        )
        and (phase == "body" or 0 <= index < len(node[phase + "_graph"])),
        "unsupported floating replay target",
    )
    inputs = [
        spelling(value, param["type_id"])
        for value, param in zip(args, node["params"], strict=True)
    ]
    suffix = review.digest(data + review.encode([target, args, phase, index, code]))[
        7:23
    ]
    selector = "proof.float.replay." + suffix
    wrapper = (
        data
        + (
            f'\n@id("{selector}") fn spxFloatReplay{suffix}() -> i64 '
            f"{{ let ignored = {name}({', '.join(inputs)}); 0 }}\n"
        ).encode()
    )
    require(len(wrapper) <= review.MAX_SOURCE, "wrapper too large")
    graph_bytes, found = review.compile_snapshot(
        compiler, wrapper, expected_compiler=binary
    )
    graph = review.decode(graph_bytes)
    indexed = {n["id"]: n for n in graph["nodes"]}
    require(
        found == binary
        and selector not in nodes
        and len(indexed) == len(graph["nodes"])
        and all(
            review.encode(indexed.get(key)) == review.encode(original)
            for key, original in nodes.items()
        ),
        "floating wrapper changed proof input",
    )
    helper = indexed[selector]
    body = helper["body"]
    require(
        helper["kind"] == "function"
        and helper["params"] == []
        and helper["return_type_id"] == "i64"
        and helper["effects"] == []
        and helper["requires_graph"] == []
        and helper["ensures_graph"] == []
        and body["kind"] == "block"
        and len(body["statements"]) == 1,
        "invalid floating wrapper",
    )
    statement = body["statements"][0]
    call = statement["value"]
    require(
        statement["kind"] == "let"
        and call["kind"] == "call"
        and call["callee"] == target
        and call["type_id"] == node["return_type_id"]
        and len(call["args"]) == len(args)
        and body["tail"]["kind"] == "int"
        and body["tail"]["type_id"] == "i64"
        and body["tail"]["ownership_mode"] == "value"
        and body["tail"]["value"] == "0",
        "invalid floating wrapper call",
    )
    for expression, value, param in zip(
        call["args"], args, node["params"], strict=True
    ):
        if param["type_id"] == "i64":
            list_replay.integer(expression, int(value))
        else:
            argument(expression, value, width=32 if param["type_id"] == "f32" else 64)
    with tempfile.TemporaryDirectory(prefix="float-witness-") as directory:
        work = Path(directory)
        probe = work / "probe.spx"
        probe.write_bytes(wrapper)
        exit_code, raw = regression.run(
            work,
            [
                compiler,
                "interpret",
                "probe.spx",
                "--function",
                selector,
                "--contract-trace",
            ],
        )
        require(
            exit_code == 1
            and probe.read_bytes() == wrapper
            and regression.file_digest(compiler) == binary,
            "floating trace refused or changed",
        )
    trace = review.decode(raw, regression.LIMIT)
    outcome = (
        regression.POST
        if code is None
        else dict(
            kind="failed",
            status={
                "schema": "semaprax.status.v1",
                "domain_id": "semaprax.convert.v1",
                "code": code,
                "class": "adapter",
                "retryable": False,
            },
        )
    )
    clause = body_replay.check_trace(
        trace,
        wrapper,
        graph["revision"],
        selector,
        node,
        {
            "phase": phase,
            "index": index,
            "reason": "postcondition" if code is None else "conversion",
        },
        outcome,
    )
    return dict(
        mode="interpreter_trace",
        args=args,
        phase=phase,
        clause=clause,
        status=trace["outcome"]["status"],
        trace=review.digest(raw),
        wrapper=review.digest(wrapper),
    )
