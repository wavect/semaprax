"""Reproduce a floating-point postcondition failure through the interpreter."""

import math
from pathlib import Path
import re
import struct
import tempfile

import body_replay
import regression
import review
from regression import require


BITS = re.compile(r"[0-9a-f]{16}\Z")


def spelling(bits):
    require(
        type(bits) is str and (bits == "nan" or BITS.fullmatch(bits)),
        "invalid f64 witness",
    )
    if bits == "nan":
        return "(0.0 / 0.0)"
    number = struct.unpack(">d", bytes.fromhex(bits))[0]
    require(not math.isnan(number), "NaN witness must use class marker")
    if math.isinf(number):
        return "(-1.0 / 0.0)" if number < 0 else "(1.0 / 0.0)"
    text = repr(number)
    if "e" in text:
        mantissa, exponent = text.split("e")
        if "." not in mantissa:
            mantissa += ".0"
        text = mantissa + "e" + exponent
    elif "." not in text:
        text += ".0"
    return text


def checked(expr, kind):
    require(
        type(expr) is dict
        and type(expr.get("id")) is str
        and bool(expr["id"])
        and expr.get("kind") == kind
        and expr.get("type_id") == "f64"
        and expr.get("ownership_mode") == "value",
        "invalid floating argument graph",
    )


def finite(expr, bits):
    # The source lexer represents a negative number as a unary operation.
    if int(bits, 16) >> 63:
        checked(expr, "unary")
        require(expr.get("op") == "-", "wrong floating sign")
        expr = expr["value"]
        bits = f"{int(bits, 16) ^ (1 << 63):016x}"
    checked(expr, "float64")
    require(expr.get("bits") == bits, "floating literal bits changed")


def argument(expr, bits):
    if bits == "nan" or bits in ("7ff0000000000000", "fff0000000000000"):
        checked(expr, "binary")
        require(expr.get("op") == "/", "invalid nonfinite constructor")
        numerator = (
            "0000000000000000"
            if bits == "nan"
            else ("bff0000000000000" if bits[0] == "f" else "3ff0000000000000")
        )
        finite(expr["left"], numerator)
        finite(expr["right"], "0000000000000000")
    else:
        finite(expr, bits)


def replay(compiler, binary, data, nodes, target, args, index):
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
        and type(index) is int,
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
        and node["return_type_id"] in ("f64", "bool")
        and len(node["params"]) == len(args)
        and all(
            p["type_id"] == "f64" and p["ownership_mode"] == "value"
            for p in node["params"]
        )
        and 0 <= index < len(node["ensures_graph"]),
        "unsupported floating replay target",
    )
    inputs = [spelling(value) for value in args]
    suffix = review.digest(data + review.encode([target, args, index]))[7:23]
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
    for expression, bits in zip(call["args"], args, strict=True):
        argument(expression, bits)
    with tempfile.TemporaryDirectory(prefix="float-witness-") as directory:
        work = Path(directory)
        probe = work / "probe.spx"
        probe.write_bytes(wrapper)
        code, raw = regression.run(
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
            code == 1
            and probe.read_bytes() == wrapper
            and regression.file_digest(compiler) == binary,
            "floating trace refused or changed",
        )
    trace = review.decode(raw, regression.LIMIT)
    clause = body_replay.check_trace(
        trace,
        wrapper,
        graph["revision"],
        selector,
        node,
        {"phase": "ensures", "index": index, "reason": "postcondition"},
        regression.POST,
    )
    return dict(
        mode="interpreter_trace",
        args=args,
        phase="ensures",
        clause=clause,
        status=trace["outcome"]["status"],
        trace=review.digest(raw),
        wrapper=review.digest(wrapper),
    )
