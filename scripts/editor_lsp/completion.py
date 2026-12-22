"""Checked standalone call assistance over one accepted editor snapshot."""

import re
import subprocess

from actions import _resident
from positions import Index, MAX_SOURCE
from projection import digest
from wire import decode, require

_LIMIT = 65536
_FIELDS = {
    "schema",
    "owner",
    "target",
    "name",
    "parameters",
    "result",
    "active",
    "missing",
    "call_start",
    "start",
    "end",
    "options",
}
_METHOD = {"dispatch", "receiver", "declaring_class"}
_NAME = re.compile(r"[A-Za-z_][A-Za-z_0-9]*")
_SCALAR = {
    "i64": "0",
    "i32": "0i32",
    "u8": "0u8",
    "usize": "0usize",
    "bool": "false",
    "char": "'a'",
    "f32": "0.0f32",
    "f64": "0.0f64",
}


def _plain(value, limit=256):
    require(type(value) is str and 0 < len(value.encode()) <= limit)
    require(value.isprintable())
    return value


def _example(option, slot, before):
    """Recognize only complete.v1 literals, qualified cases and closing delimiters."""
    text = _plain(option["text"], 4096)
    body = text.rstrip(")")
    require(len(text) - len(body) <= 4)
    head, *rest = body.split(", ")
    require(rest == [_SCALAR[p["type"]] for p in slot[1:]])
    ty = slot[0]["type"]
    if ty in _SCALAR:
        require(option["variant"] is None and option["case"] is None)
        require(head == _SCALAR[ty])
        return head
    _plain(option["variant"])
    _plain(option["case"])
    require(_NAME.fullmatch(ty))
    qualifier = ty + "::"
    # A qualified prefix remains part of the source. Never expand the
    # replacement range to include bytes the compiler did not replace.
    owner, sep, suffix = before.rpartition(b"::")
    if sep and (not suffix or _NAME.fullmatch(suffix.decode())):
        require(re.search(rb"\b" + ty.encode() + rb"\Z", owner))
        head = qualifier + suffix.decode() + head
    require(head.startswith(qualifier) and head.endswith(" {}"))
    require(_NAME.fullmatch(head[len(qualifier) : -3]))
    return head


def _validate(raw, source, index, offset):
    require(type(raw) is bytes and len(raw) <= _LIMIT)
    require(raw.endswith(b"\n") and raw.count(b"\n") == 1)
    doc = decode(raw)
    require(
        type(doc) is dict
        and set(doc) == {"schema", "operation", "source_sha256", "projection"}
    )
    require(
        doc["schema"] == "semaprax.editor-buffer.v1" and doc["operation"] == "complete"
    )
    require(doc["source_sha256"] == digest(source))
    p = doc["projection"]
    require(type(p) is dict and set(p) in (_FIELDS, _FIELDS | _METHOD))
    require(p["schema"] == "semaprax.complete.v1")
    _plain(p["owner"])
    _plain(p["target"])
    require(_NAME.fullmatch(_plain(p["name"], 128)))
    _plain(p["result"], 1024)
    if "dispatch" in p:
        require(p["dispatch"] in ("method", "super"))
        _plain(p["receiver"])
        _plain(p["declaring_class"])
        require(p["dispatch"] != "super" or p["declaring_class"] != p["receiver"])
    require(
        all(
            type(p[k]) is int
            for k in ("active", "missing", "start", "end", "call_start")
        )
    )
    require(0 <= p["call_start"] < p["start"] == p["end"] == offset)
    index.position(p["call_start"])
    call = source[p["call_start"] : offset]
    require(re.search(rb"\b" + p["name"].encode() + rb"\b", call) and b"(" in call)
    if "dispatch" in p:
        require(b"." in call)
        if p["dispatch"] == "super":
            require(re.search(rb"\bsuper\b", call))
    args = p["parameters"]
    active, missing = p["active"], p["missing"]
    require(type(args) is list and 0 <= active < active + missing <= len(args) <= 32)
    names = set()
    for arg in args:
        require(type(arg) is dict and set(arg) == {"name", "type", "mode"})
        require(_NAME.fullmatch(_plain(arg["name"], 128)) and arg["name"] not in names)
        require("dispatch" not in p or arg["name"] != "self")
        names.add(arg["name"])
        require(arg["mode"] in ("value", "own", "borrow", "shared"))
        _plain(arg["type"], 1024)
    slot = args[active : active + missing]
    require(all(a["mode"] == "value" for a in slot))
    options = p["options"]
    require(type(options) is list and 1 <= len(options) <= 12)
    edits = []
    labels, cases = set(), set()
    for option in options:
        require(
            type(option) is dict
            and set(option) == {"text", "variant", "case", "candidate_sha256"}
        )
        label = _example(option, slot, call)
        require(label not in labels and option["case"] not in cases)
        require(option["variant"] == options[0]["variant"])
        labels.add(label)
        cases.add(option["case"])
        text = option["text"]
        candidate = source[:offset] + text.encode() + source[offset:]
        require(
            len(candidate) <= MAX_SOURCE
            and option["candidate_sha256"] == digest(candidate)
        )
        edits.append((label, text, option["case"]))
    return p, edits


def _checked(worker, doc, index, offset):
    key = (doc.epoch, doc.version, digest(doc.source), offset)
    if doc.completion is not None and doc.completion[0] == key:
        return doc.completion[1]
    doc.completion = None
    compiler, scratch = worker.compiler, worker.scratch
    _resident.regular(compiler)
    require(scratch.is_absolute() and scratch.is_dir())
    rc, raw = _resident.invoke(
        [str(compiler), "editor-buffer", "complete", str(offset), str(_LIMIT)],
        doc.source,
        scratch,
        _LIMIT,
    )
    require(rc == 0)
    checked = _validate(raw, doc.source, index, offset)
    doc.completion = (key, checked)
    return checked


def _parameter(arg):
    mode = "" if arg["mode"] == "value" else arg["mode"] + " "
    return f"{mode}{arg['name']}: {arg['type']}"


def answer(worker, doc, encoding, method, params):
    signature = method == "textDocument/signatureHelp"
    try:
        require(not doc.blocked and (signature or method == "textDocument/completion"))
        index = Index(doc.source, encoding)
        offset = index.offset(params["position"])
        p, edits = _checked(worker, doc, index, offset)
        labels = [_parameter(a) for a in p["parameters"]]
        label = f"{p['name']}({', '.join(labels)}) -> {p['result']}"
        detail = p["target"]
        if "dispatch" in p:
            detail += f"\n{p['dispatch']} on {p['receiver']}, declared by {p['declaring_class']}"
        if signature:
            return {
                "signatures": [
                    {
                        "label": label,
                        "documentation": detail,
                        "parameters": [{"label": x} for x in labels],
                    }
                ],
                "activeSignature": 0,
                "activeParameter": p["active"],
            }
        return [
            {
                "label": example,
                "kind": 20 if case else 12,
                "sortText": f"{i:02d}",
                "detail": label,
                "documentation": detail + (f"\n{case}" if case else ""),
                "insertTextFormat": 1,
                "textEdit": {"range": index.range(offset, offset), "newText": text},
            }
            for i, (example, text, case) in enumerate(edits)
        ]
    except (
        ValueError,
        KeyError,
        TypeError,
        RecursionError,
        OverflowError,
        OSError,
        subprocess.SubprocessError,
    ):
        return None if signature else []
