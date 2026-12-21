"""One strict UTF-8 JSON-RPC message per LSP Content-Length frame."""

import json
import math
import re

MAX_BODY = 8 << 20
MAX_HEADER = 4096


def require(condition, reason="invalid parameters"):
    if not condition:
        raise ValueError(reason)


def unique(pairs):
    result = {}
    for key, value in pairs:
        require(key not in result, "duplicate key")
        result[key] = value
    return result


def scalar(value, depth=0):
    require(depth <= 48, "JSON nesting")
    if type(value) is str:
        value.encode("utf-8")
    elif type(value) is float:
        require(math.isfinite(value), "invalid number")
    elif type(value) is dict:
        for key, item in value.items():
            key.encode("utf-8")
            scalar(item, depth + 1)
    elif type(value) is list:
        for item in value:
            scalar(item, depth + 1)


def decode(body):
    try:
        doc = json.loads(body.decode("utf-8"), object_pairs_hook=unique)
        scalar(doc)
        return doc
    except RecursionError as exc:
        raise ValueError("JSON nesting") from exc


def compact(data):
    return json.dumps(
        data, ensure_ascii=False, allow_nan=False, separators=(",", ":")
    ).encode()


def frame(message):
    body = compact(message)
    require(0 < len(body) <= MAX_BODY, "response limit")
    return f"Content-Length: {len(body)}\r\n\r\n".encode() + body


def read(stream, pending=None):
    remaining = MAX_HEADER
    headers = {}
    while True:
        line = stream.readline(remaining + 1)
        if not line and remaining == MAX_HEADER:
            return None
        remaining -= len(line)
        require(remaining >= 0 and line.endswith(b"\r\n"), "invalid header")
        if line == b"\r\n":
            break
        name, sep, value = line[:-2].partition(b":")
        name = name.lower()
        require(
            sep
            and name in (b"content-length", b"content-type")
            and name not in headers,
            "invalid header",
        )
        headers[name] = value.strip(b" \t")
    if b"content-type" in headers:
        require(
            re.fullmatch(
                rb'application/vscode-jsonrpc(?:[ \t]*;[ \t]*charset[ \t]*=[ \t]*(?:utf-?8|"utf-?8"))?',
                headers[b"content-type"],
                re.I,
            ),
            "unsupported content type",
        )
    length = headers.get(b"content-length", b"")
    require(
        re.fullmatch(rb"[1-9][0-9]{0,7}", length) and int(length) <= MAX_BODY,
        "invalid length",
    )
    size = int(length)
    data = bytearray()
    while len(data) < size:
        chunk = stream.read(size - len(data))
        require(chunk, "truncated frame")
        data.extend(chunk)
    message = decode(data)
    if pending is not None and type(message) is dict and "method" not in message:
        require(message.get("jsonrpc") == "2.0" and message.get("id") == pending)
        if "error" in message:
            error = message["error"]
            require(
                set(message) == {"id", "jsonrpc", "error"}
                and type(error) is dict
                and type(error.get("code")) is int
                and type(error.get("message")) is str
            )
        else:
            require(
                set(message) == {"id", "jsonrpc", "result"}
                and message["result"] is None
            )
        return message
    require(
        type(message) is dict
        and message.get("jsonrpc") == "2.0"
        and type(message.get("method")) is str
        and message["method"]
        and "result" not in message
        and "error" not in message,
        "invalid request",
    )
    if "id" in message:
        ident = message["id"]
        require(
            type(ident) is int
            and -(1 << 31) <= ident < (1 << 31)
            or type(ident) is str
            and len(ident.encode()) <= 256,
            "invalid id",
        )
    return message
