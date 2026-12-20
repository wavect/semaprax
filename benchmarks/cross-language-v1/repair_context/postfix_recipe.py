"""Lossless, source-bound compact recipe for the checked postfix projection."""

import argparse
import json
from pathlib import Path
import sys

import postfix_oracle
import postfix_trace

SCHEMA = "semaprax.postfix-recipe.v1"
MAX_WIRE = 2048


class Refusal(ValueError):
    pass


def encode(doc):
    return (
        json.dumps(doc, sort_keys=True, ensure_ascii=True, separators=(",", ":")) + "\n"
    ).encode("ascii")


def render(rows):
    lines = [b'module compiled;\n\n@id("compiled.main")\nfn main() -> i64\n{\n']
    for row in rows:
        ordinal, token, inputs = row["ordinal"], row["token"], row["inputs"]
        if not inputs:
            expr = token
        elif len(inputs) == 1:
            expr = f"0 - v{inputs[0]}"
        else:
            expr = f"v{inputs[0]} {token} v{inputs[1]}"
        lines.append(f"    let v{ordinal} = {expr};\n".encode("ascii"))
    lines.append(f"    v{rows[-1]['ordinal']}\n}}\n".encode("ascii"))
    return b"".join(lines)


def pack(source: bytes, generated: bytes) -> bytes:
    if (
        type(source) is not bytes
        or type(generated) is not bytes
        or len(source) > 128
        or len(generated) > 8192
    ):
        raise Refusal("input_limit")
    try:
        postfix_oracle.validate(source, generated)
        text = source.decode("ascii")
    except (UnicodeDecodeError, postfix_oracle.Refusal) as error:
        raise Refusal("invalid_pair") from error
    wire = encode(
        {"schema": SCHEMA, "source": text, "binding": postfix_trace.binding(source, generated)}
    )
    if len(wire) > MAX_WIRE:
        raise Refusal("wire_limit")
    return wire


def unpack(wire: bytes, expect: str | None = None) -> tuple[bytes, bytes, dict]:
    if type(wire) is not bytes or len(wire) > MAX_WIRE:
        raise Refusal("wire_limit")

    def unique(pairs):
        result = {}
        for key, value in pairs:
            if key in result:
                raise Refusal("duplicate_key")
            result[key] = value
        return result

    try:
        doc = json.loads(wire.decode("ascii"), object_pairs_hook=unique)
    except (UnicodeDecodeError, json.JSONDecodeError, RecursionError) as error:
        raise Refusal("malformed") from error
    if (
        type(doc) is not dict
        or set(doc) != {"schema", "source", "binding"}
        or doc["schema"] != SCHEMA
    ):
        raise Refusal("schema")
    if type(doc["source"]) is not str or type(doc["binding"]) is not str:
        raise Refusal("fields")
    if encode(doc) != wire:
        raise Refusal("noncanonical")
    if expect is not None and expect != doc["binding"]:
        raise Refusal("stale_binding")
    try:
        source = doc["source"].encode("ascii")
        rows = postfix_oracle.evaluate(source)
        generated = render(rows)
        if postfix_trace.binding(source, generated) != doc["binding"]:
            raise Refusal("binding_mismatch")
        full = postfix_trace.trace(source, generated, expect=doc["binding"])
    except (UnicodeEncodeError, postfix_oracle.Refusal, postfix_trace.Refusal) as error:
        raise Refusal("invalid_source") from error
    return source, generated, full


def read(path, limit):
    with path.open("rb") as stream:
        content = stream.read(limit + 1)
    if len(content) > limit:
        raise Refusal("input_limit")
    return content


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--pack", nargs=2, type=Path, metavar=("SOURCE", "GENERATED"))
    mode.add_argument("--unpack", type=Path, metavar="RECIPE")
    parser.add_argument("--expect")
    args = parser.parse_args()
    if args.pack and args.expect is not None:
        parser.error("--expect requires --unpack")
    try:
        if args.pack:
            wire = pack(read(args.pack[0], 128), read(args.pack[1], 8192))
        else:
            _, _, full = unpack(read(args.unpack, MAX_WIRE), args.expect)
            wire = encode(full)
    except (OSError, Refusal) as error:
        print(
            json.dumps(
                {
                    "schema": SCHEMA,
                    "error": str(error) if isinstance(error, Refusal) else "unreadable",
                },
                separators=(",", ":"),
            )
        )
        return 1
    sys.stdout.buffer.write(wire)
    return 0


if __name__ == "__main__":
    sys.exit(main())
