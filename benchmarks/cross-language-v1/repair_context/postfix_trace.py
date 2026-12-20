"""Validate and project a source-bound trace of a compiled postfix program."""

import argparse
import hashlib
import json
from pathlib import Path
import sys

import postfix_oracle

SCHEMA = "semaprax.postfix-trace.v1"
MAX_SOURCE = 128
MAX_GENERATED = 8192


class Refusal(ValueError):
    def __init__(self, reason, ordinal=None):
        super().__init__(reason)
        self.reason = reason
        self.ordinal = ordinal


def binding(source, generated):
    digest = hashlib.sha256(SCHEMA.encode() + b"\0")
    for value in (source, generated):
        digest.update(len(value).to_bytes(8, "big"))
        digest.update(value)
    return digest.hexdigest()


def trace(
    source: bytes, generated: bytes, at: int | None = None, expect: str | None = None
) -> dict:
    if type(source) is not bytes or type(generated) is not bytes:
        raise Refusal("invalid_input")
    if len(source) > MAX_SOURCE or len(generated) > MAX_GENERATED:
        raise Refusal("input_limit")
    digest = binding(source, generated)
    if expect is not None and expect != digest:
        raise Refusal("stale_binding")
    try:
        validated = postfix_oracle.validate(source, generated)
    except postfix_oracle.Refusal as error:
        raise Refusal("invalid_pair", error.ordinal) from error
    total = len(validated)
    if at is not None and (type(at) is not int or at < 0 or at >= total):
        raise Refusal("invalid_ordinal")
    wanted = set(range(total)) if at is None else {at}
    if at is not None:
        pending = [at]
        while pending:
            index = pending.pop()
            for dependency in validated[index]["inputs"]:
                if dependency not in wanted:
                    wanted.add(dependency)
                    pending.append(dependency)
    rows = [
        [row["ordinal"], row["offset"], row["token"], row["inputs"], row["value"]]
        for row in validated
        if row["ordinal"] in wanted
    ]
    return {"schema": SCHEMA, "binding": digest, "total": total, "selected": at, "rows": rows}


def read_bounded(path, limit):
    with path.open("rb") as stream:
        value = stream.read(limit + 1)
    if len(value) > limit:
        raise Refusal("input_limit")
    return value


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path)
    parser.add_argument("generated", type=Path)
    parser.add_argument("--at", type=int)
    parser.add_argument("--expect")
    args = parser.parse_args()
    try:
        result = trace(
            read_bounded(args.source, MAX_SOURCE),
            read_bounded(args.generated, MAX_GENERATED),
            args.at,
            args.expect,
        )
    except (OSError, Refusal) as error:
        result = {
            "schema": SCHEMA,
            "error": error.reason if isinstance(error, Refusal) else "unreadable",
            "ordinal": getattr(error, "ordinal", None),
        }
        print(json.dumps(result, sort_keys=True, separators=(",", ":")))
        return 1
    print(json.dumps(result, sort_keys=True, separators=(",", ":")))
    return 0


if __name__ == "__main__":
    sys.exit(main())
