"""Bounded exact-source batch with one base and ordered byte-range edits."""

import hashlib
import json
import re

SCHEMA = "semaprax.driver-delta.v1"
MAX_FILES = 128
MAX_FILE = 131072
MAX_TOTAL = 1048576
MAX_WIRE = 2097152
IDENTITY = re.compile(r"[A-Za-z0-9_.:-]{1,128}\Z")


class WireLimit(ValueError):
    """A valid batch did not fit this representation."""


def require(ok, reason):
    if not ok:
        raise ValueError(reason)


def sha(data):
    return "sha256:" + hashlib.sha256(data).hexdigest()


def digest(files):
    h = hashlib.sha256((SCHEMA + "\0").encode())
    h.update(len(files).to_bytes(8, "big"))
    for name, data in files:
        for part in (name.encode(), data):
            h.update(len(part).to_bytes(8, "big"))
            h.update(part)
    return "sha256:" + h.hexdigest()


def validate(files):
    require(type(files) is list and 1 <= len(files) <= MAX_FILES, "file count")
    seen, size = set(), 0
    for item in files:
        require(type(item) is tuple and len(item) == 2, "file shape")
        identity, source = item
        require(
            type(identity) is str
            and IDENTITY.fullmatch(identity) is not None
            and identity not in seen,
            "file identity",
        )
        require(type(source) is bytes and len(source) <= MAX_FILE, "file limit")
        try:
            source.decode("utf-8")
        except UnicodeDecodeError as error:
            raise ValueError("invalid UTF-8") from error
        seen.add(identity)
        size += len(source)
        require(size <= MAX_TOTAL, "expansion limit")


def edit(before, after):
    a, b = before.decode(), after.decode()
    start = 0
    while start < min(len(a), len(b)) and a[start] == b[start]:
        start += 1
    suffix = 0
    while (
        suffix < min(len(a) - start, len(b) - start)
        and a[-suffix - 1] == b[-suffix - 1]
    ):
        suffix += 1
    return [
        len(a[:start].encode()),
        len(a[: len(a) - suffix].encode()),
        b[start : len(b) - suffix],
    ]


def _wire(doc):
    return (
        json.dumps(
            doc,
            sort_keys=True,
            ensure_ascii=False,
            separators=(",", ":"),
            allow_nan=False,
        )
        + "\n"
    ).encode()


def pack(files, *, raw_only=False):
    validate(files)
    base = b"" if raw_only else files[0][1]
    rows = []
    for name, source in files:
        raw = [name, "r", source.decode()]
        if raw_only:
            rows.append(raw)
            continue
        delta = [name, "e", *edit(base, source)]
        rows.append(delta if len(_wire(delta)) < len(_wire(raw)) else raw)
    doc = {
        "schema": SCHEMA,
        "mode": "raw" if raw_only else "delta",
        "base": base.decode(),
        "base_sha256": sha(base),
        "digest": digest(files),
        "files": rows,
    }
    data = _wire(doc)
    if len(data) > MAX_WIRE:
        raise WireLimit("wire limit")
    return data


def unpack(wire, expected_ids):
    require(type(wire) is bytes and len(wire) <= MAX_WIRE, "wire limit")
    require(
        type(expected_ids) is list
        and 1 <= len(expected_ids) <= MAX_FILES
        and all(type(x) is str and IDENTITY.fullmatch(x) for x in expected_ids)
        and len(set(expected_ids)) == len(expected_ids),
        "expected identities",
    )

    def unique(pairs):
        output = {}
        for key, value in pairs:
            require(key not in output, "duplicate key")
            output[key] = value
        return output

    try:
        doc = json.loads(wire.decode("utf-8"), object_pairs_hook=unique)
    except (UnicodeDecodeError, json.JSONDecodeError, RecursionError) as error:
        raise ValueError("malformed wire") from error
    require(
        type(doc) is dict
        and set(doc) == {"schema", "mode", "base", "base_sha256", "digest", "files"}
        and doc["schema"] == SCHEMA
        and doc["mode"] in ("raw", "delta"),
        "schema",
    )
    require(
        type(doc["base"]) is str
        and type(doc["files"]) is list
        and len(doc["files"]) == len(expected_ids),
        "base and inventory",
    )
    try:
        base = doc["base"].encode("utf-8")
    except UnicodeEncodeError as error:
        raise ValueError("invalid base") from error
    require(len(base) <= MAX_FILE and sha(base) == doc["base_sha256"], "base mismatch")
    files = []
    total = 0
    for expected, row in zip(expected_ids, doc["files"], strict=True):
        require(
            type(row) is list and len(row) >= 3 and row[0] == expected,
            "identity/order mismatch",
        )
        if row[1] == "r":
            require(len(row) == 3 and type(row[2]) is str, "raw row")
            try:
                source = row[2].encode("utf-8")
            except UnicodeEncodeError as error:
                raise ValueError("invalid source") from error
        else:
            require(
                row[1] == "e"
                and len(row) == 5
                and type(row[2]) is int
                and type(row[3]) is int
                and type(row[4]) is str
                and 0 <= row[2] <= row[3] <= len(base),
                "edit row",
            )
            try:
                base[: row[2]].decode("utf-8")
                base[row[3] :].decode("utf-8")
                replacement = row[4].encode("utf-8")
            except UnicodeError as error:
                raise ValueError("invalid UTF-8 boundary") from error
            require(
                len(base) - (row[3] - row[2]) + len(replacement) <= MAX_FILE,
                "file limit",
            )
            source = base[: row[2]] + replacement + base[row[3] :]
        total += len(source)
        require(total <= MAX_TOTAL, "expansion limit")
        files.append((expected, source))
    validate(files)
    require(
        (
            doc["mode"] == "raw"
            and base == b""
            or doc["mode"] == "delta"
            and files[0][1] == base
        )
        and doc["digest"] == digest(files),
        "batch mismatch",
    )
    require(pack(files, raw_only=doc["mode"] == "raw") == wire, "noncanonical wire")
    return files
