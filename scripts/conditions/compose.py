"""Generate one checked, ordered boolean expression from explicit scalar leaves."""

import argparse
import hashlib
import json
from pathlib import Path
import re
import subprocess
import sys

INPUT = 64 * 1024
CHUNK = 32


def require(ok, message):
    if not ok:
        raise ValueError(message)


def leaf(text):
    require(
        type(text) is str and 0 < len(text) <= 512,
        "expected 1..512 characters per leaf",
    )
    require(
        re.fullmatch(r"[a-zA-Z0-9_ ()!+*/%<>=&|-]+", text)
        and "//" not in text
        and "/*" not in text,
        "expected scalar expressions without comments",
    )
    depth = 0
    for char in text:
        depth += (char == "(") - (char == ")")
        require(0 <= depth <= 64, "invalid parentheses")
    require(depth == 0 and text.strip(), "empty or unbalanced expression")
    text = text.strip()
    # Group compound leaves, including a leaf using a different lazy operator.
    return text if re.fullmatch(r"[a-zA-Z_][a-zA-Z0-9_]*", text) else f"({text})"


def compose(op, leaves):
    require(op in ("&&", "||"), "choose && or ||")
    require(
        type(leaves) is list and 1 <= len(leaves) <= 1024, "expected 1..1024 leaves"
    )
    pieces = [leaf(item) for item in leaves]
    joiner = f" {op} "

    def tree(lo, hi):
        if hi - lo <= CHUNK:
            return joiner.join(pieces[lo:hi])
        mid = (lo + hi) // 2
        # The left group is already grouped by left-associative parsing.
        return tree(lo, mid) + joiner + "(" + tree(mid, hi) + ")"

    return tree(0, len(pieces))


def module(expr, params):
    require(
        len(params) <= 32
        and all(
            re.fullmatch(r"[a-zA-Z_][a-zA-Z0-9_]{0,62}:(bool|i64)", p) for p in params
        ),
        "expected up to 32 name:bool or name:i64 parameters",
    )
    signature = ", ".join(params)
    args = ", ".join("false" if p.endswith(":bool") else "0" for p in params)
    return (
        "module predicate;\n"
        f'@id("predicate.test") fn predicate_test({signature}) -> bool {{ {expr} }}\n'
        f'@id("app.main") fn main() -> i64 {{ if predicate_test({args}) {{ 1 }} else {{ 0 }} }}\n'
    )


def checked(tool, op, params, raw):
    require(tool.is_absolute() and tool.is_file(), "absolute compiler path required")
    require(len(raw) <= INPUT, "request exceeds 64 KiB")
    expr = compose(op, json.loads(raw.decode("utf-8")))
    source = module(expr, params)
    proc = subprocess.run(
        [tool, "check", "--batch-json"],
        input=json.dumps([source]).encode(),
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        timeout=15,
    )
    require(proc.returncode == 0 and not proc.stderr, "compiler refused predicate")
    doc = json.loads(proc.stdout)
    require(
        type(doc) is dict
        and doc.get("schema") == "semaprax.check-batch.v1"
        and type(doc.get("items")) is list
        and len(doc["items"]) == 1,
        "invalid compiler response",
    )
    item = doc["items"][0]
    require(
        item["source"] == "sha256:" + hashlib.sha256(source.encode()).hexdigest()
        and item["index"] == item["exit"] == 0
        and item["rows"][-1]["status"] == "verified"
        and item["rows"][-1]["path"] == "probe.spx"
        and re.fullmatch(r"sha256:[0-9a-f]{64}", item["rows"][-1]["revision"]),
        "predicate mismatch",
    )
    return expr


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--compiler", type=Path, required=True)
    parser.add_argument("--operator", choices=["&&", "||"], required=True)
    parser.add_argument("--param", action="append", default=[])
    args = parser.parse_args()
    try:
        expr = checked(
            args.compiler, args.operator, args.param, sys.stdin.buffer.read(INPUT + 1)
        )
    except (
        ValueError,
        TypeError,
        KeyError,
        IndexError,
        OSError,
        RecursionError,
        subprocess.TimeoutExpired,
    ):
        parser.exit(2, "invalid or unchecked condition; no expression emitted\n")
    print(expr)


if __name__ == "__main__":
    main()
