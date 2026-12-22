"""Validate bounded interpreter failure-site evidence against a checked graph."""

import re

import check

require = check.require
regression = check.regression


def scalar(kind, value):
    require(type(value) is str, "invalid scalar value")
    if kind == "bool":
        require(value in ("true", "false"), "invalid boolean")
    elif kind in ("i64", "i32", "u8"):
        suffix = {"i64": "", "i32": "i32", "u8": "u8"}[kind]
        require(value.endswith(suffix), "invalid scalar suffix")
        text = value[: -len(suffix)] if suffix else value
        require(re.fullmatch(r"0|-?[1-9][0-9]*", text) is not None, "invalid integer")
        # Avoid parsing arbitrarily large hostile integers.
        require(len(text) <= 20, "integer too large")
        lo, hi = {
            "i64": (-(2**63), 2**63 - 1),
            "i32": (-(2**31), 2**31 - 1),
            "u8": (0, 255),
        }[kind]
        require(lo <= int(text) <= hi, "integer out of range")
    elif kind in ("f32", "f64"):
        require(
            re.fullmatch("[0-9a-f]{%d}" % (8 if kind == "f32" else 16), value)
            is not None,
            "invalid float",
        )
    elif kind == "char":
        require(
            re.fullmatch(r"'(?:[^'\\\r\n]|\\[nrt0'\\]|\\u\{[0-9a-f]+\})'", value)
            is not None,
            "invalid character",
        )
    else:
        raise ValueError("unsupported scalar type")


def arguments(actual, params, expected=None):
    require(
        type(actual) is list and type(params) is list and len(actual) == len(params),
        "argument arity",
    )
    if expected is not None:
        require(
            type(expected) is list and len(expected) == len(params), "argument arity"
        )
    for i, (arg, param) in enumerate(zip(actual, params, strict=True)):
        require(
            type(arg) is dict
            and set(arg) == {"name", "type", "value"}
            and arg["name"] == param["name"]
            and arg["type"] == param["type_id"],
            "argument identity",
        )
        scalar(arg["type"], arg["value"])
        if expected is not None:
            require(arg["value"] == expected[i], "argument value mismatch")


def position(prefix):
    text = prefix.decode("utf-8")
    line = col = 0
    cr = False
    for char in text:
        if char in "\r\n":
            if char != "\n" or not cr:
                line += 1
            col = 0
        else:
            col += 1 + (ord(char) > 0xFFFF)
        cr = char == "\r"
    return {"line": line, "character": col}


def validate(evidence, status, raw, revision, nodes, function, args):
    require(
        type(evidence) is dict
        and set(evidence)
        == {
            "schema",
            "authority",
            "revision",
            "source",
            "function",
            "arguments",
            "max_bytes",
            "max_steps",
            "steps_used",
            "outcome",
            "site",
        },
        "invalid failure evidence",
    )
    require(
        evidence["schema"] == "semaprax.failure-site.v1"
        and evidence["authority"] == "none"
        and evidence["revision"] == revision
        and evidence["function"] == function
        and evidence["source"]
        == regression.framed(b"semaprax.interpret.source.v1", raw)
        and function in nodes,
        "failure evidence binding",
    )
    require(type(status) is int and status in (0, 1), "invalid exit status")
    require(
        type(evidence["max_bytes"]) is int
        and evidence["max_bytes"] == 65536
        and type(evidence["max_steps"]) is int
        and evidence["max_steps"] == 1000000
        and type(evidence["steps_used"]) is int
        and 0 <= evidence["steps_used"] <= evidence["max_steps"],
        "invalid limits",
    )
    arguments(evidence["arguments"], nodes[function]["params"], args)
    outcome, site = evidence["outcome"], evidence["site"]
    require(
        type(outcome) is dict and type(outcome.get("kind")) is str, "invalid outcome"
    )
    kind = outcome["kind"]
    if kind == "returned":
        require(
            status == 0
            and site is None
            and set(outcome) == {"kind", "type", "value"}
            and outcome["type"] == nodes[function]["return_type_id"],
            "invalid return",
        )
        scalar(outcome["type"], outcome["value"])
        return "returned"
    require(status == 1, "exit mismatch")
    if kind in ("fuel_exhausted", "call_depth_exceeded"):
        require(set(outcome) == {"kind"} and site is None, "invalid resource failure")
        require(
            kind != "fuel_exhausted" or evidence["steps_used"] == evidence["max_steps"],
            "fuel mismatch",
        )
        return "runtime"
    require(kind == "failed" and set(outcome) == {"kind", "status"}, "invalid failure")
    failure = outcome["status"]
    require(
        type(failure) is dict
        and set(failure) == {"schema", "domain_id", "code", "class", "retryable"}
        and failure["schema"] == "semaprax.status.v1"
        and failure["retryable"] is False
        and type(failure["code"]) is int,
        "invalid status",
    )
    domain, code = failure["domain_id"], failure["code"]
    table = {
        "semaprax.contract.v1": ("contract", (1, 2)),
        "semaprax.arithmetic.v1": ("arithmetic", range(1, 9)),
        "semaprax.byte-range.v1": ("adapter", (1, 2)),
        "semaprax.convert.v1": ("adapter", (1, 2)),
        "semaprax.box.v1": ("adapter", (1,)),
        "semaprax.vec.v1": ("adapter", (1, 2, 3)),
    }
    require(
        type(domain) is str
        and domain in table
        and failure["class"] == table[domain][0]
        and code in table[domain][1],
        "unsupported status",
    )
    if domain != "semaprax.contract.v1":
        require(site is None, "unexpected failure site")
        return "runtime"
    require(
        type(site) is dict
        and set(site)
        == {
            "function",
            "phase",
            "index",
            "clause",
            "arguments",
            "text",
            "start",
            "end",
            "range",
        },
        "invalid site",
    )
    owner, phase, index = site["function"], site["phase"], site["index"]
    require(
        type(owner) is str
        and owner in nodes
        and phase == ("requires" if code == 1 else "ensures")
        and type(index) is int
        and 0 <= index < len(nodes[owner][phase + "_graph"])
        and site["clause"] == nodes[owner][phase + "_graph"][index]["id"],
        "invalid clause",
    )
    # The failing frame must lie in the selected function's call closure.
    seen, pending = set(), [function]
    while pending:
        name = pending.pop()
        if name in seen or name not in nodes:
            continue
        seen.add(name)
        pending.extend(nodes[name].get("calls", []))
    require(owner in seen, "unreachable failure owner")
    arguments(site["arguments"], nodes[owner]["params"])
    start, end = site["start"], site["end"]
    require(
        type(start) is int and type(end) is int and 0 <= start < end <= len(raw),
        "invalid site span",
    )
    try:
        text = raw[start:end].decode("utf-8")
        start_pos, end_pos = position(raw[:start]), position(raw[:end])
    except UnicodeError as exc:
        raise ValueError("invalid site boundary") from exc
    require(
        type(site["text"]) is str
        and site["text"] == text
        and type(site["range"]) is dict
        and set(site["range"]) == {"start", "end"}
        and check.review.encode(site["range"])
        == check.review.encode({"start": start_pos, "end": end_pos}),
        "site source mismatch",
    )
    # Recursion can fail a nested precondition under the same owner.
    if phase == "requires" and (
        owner != function or site["arguments"] != evidence["arguments"]
    ):
        return "runtime"
    return phase
