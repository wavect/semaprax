"""Bounded, exact UTF-8 source transport with an optional shared wrapper."""

import hashlib
import json
import re

SCHEMA = "semaprax.source-packet.v1"
MAX_FILES = 128
MAX_FILE = 131072
MAX_TOTAL = 1048576
MAX_WIRE = 2097152
HEADER = re.compile(r'\Amodule ([a-z][a-z0-9_.]*);\n\n@id\("([A-Za-z0-9_.-]+)"\)\n')
MARKER = '\n\n@id("app.main")\nfn main() -> i64\n{\n    '
END = "\n}\n"
NAME = re.compile(r"[A-Za-z0-9_.-]{1,128}\Z")


def require(ok, reason):
    if not ok:
        raise ValueError(reason)


def digest(files):
    h = hashlib.sha256((SCHEMA + "\0").encode())
    h.update(len(files).to_bytes(8, "big"))
    for name, source in files:
        for value in (name.encode("utf-8"), source):
            h.update(len(value).to_bytes(8, "big"))
            h.update(value)
    return "sha256:" + h.hexdigest()


def validate(files):
    require(type(files) is list and 1 <= len(files) <= MAX_FILES, "file count")
    total, seen = 0, set()
    for item in files:
        require(type(item) is tuple and len(item) == 2, "file shape")
        name, source = item
        require(
            type(name) is str
            and NAME.fullmatch(name) is not None
            and name not in (".", "..")
            and name not in seen,
            "file name",
        )
        require(type(source) is bytes and len(source) <= MAX_FILE, "file bytes")
        try:
            source.decode("utf-8")
        except UnicodeDecodeError as error:
            raise ValueError("source utf8") from error
        seen.add(name)
        total += len(source)
        require(total <= MAX_TOTAL, "source total")


def template(source):
    text = source.decode("utf-8")
    match = HEADER.match(text)
    if not match or text.count(MARKER) != 1 or not text.endswith(END):
        return None
    begin = match.end()
    split = text.index(MARKER)
    end = len(text) - len(END)
    if split < begin:
        return None
    body = text[begin:split]
    expression = text[split + len(MARKER) : end]
    if not body or not expression or "\n" in expression or "\r" in expression:
        return None
    return [match[1], match[2], body, expression]


def pack(files, *, raw_only=False):
    validate(files)
    rows = []
    for name, source in files:
        parts = None if raw_only else template(source)
        rows.append(
            [name, "t", *parts]
            if parts is not None
            else [name, "r", source.decode("utf-8")]
        )
    doc = {"schema": SCHEMA, "digest": digest(files), "files": rows}
    wire = (
        json.dumps(
            doc,
            sort_keys=True,
            ensure_ascii=False,
            separators=(",", ":"),
            allow_nan=False,
        )
        + "\n"
    ).encode("utf-8")
    require(len(wire) <= MAX_WIRE, "wire limit")
    return wire


def unpack(wire):
    require(type(wire) is bytes and len(wire) <= MAX_WIRE, "wire limit")

    def unique(pairs):
        result = {}
        for key, value in pairs:
            require(key not in result, "duplicate key")
            result[key] = value
        return result

    try:
        doc = json.loads(wire.decode("utf-8"), object_pairs_hook=unique)
    except (UnicodeDecodeError, json.JSONDecodeError, RecursionError) as error:
        raise ValueError("malformed wire") from error
    require(
        type(doc) is dict
        and set(doc) == {"schema", "digest", "files"}
        and doc["schema"] == SCHEMA,
        "schema",
    )
    require(
        type(doc["files"]) is list and 1 <= len(doc["files"]) <= MAX_FILES, "file count"
    )
    files = []
    for row in doc["files"]:
        require(
            type(row) is list
            and len(row) >= 2
            and all(type(value) is str for value in row),
            "row shape",
        )
        if row[1] == "r":
            require(len(row) == 3, "raw row")
            source = row[2]
        else:
            require(row[1] == "t" and len(row) == 6, "template row")
            module, identity, body, expr = row[2:]
            source = f'module {module};\n\n@id("{identity}")\n{body}{MARKER}{expr}{END}'
            require(
                template(source.encode("utf-8")) == [module, identity, body, expr],
                "template shape",
            )
        try:
            files.append((row[0], source.encode("utf-8")))
        except UnicodeEncodeError as error:
            raise ValueError("source utf8") from error
    validate(files)
    require(doc["digest"] == digest(files), "digest mismatch")
    canonical = (
        json.dumps(
            doc,
            sort_keys=True,
            ensure_ascii=False,
            separators=(",", ":"),
            allow_nan=False,
        )
        + "\n"
    ).encode("utf-8")
    require(wire == canonical, "noncanonical wire")
    return files
