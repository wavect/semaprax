#!/usr/bin/env python3
"""Check an in-band source snapshot and its digest-bound resident edit plan."""

import argparse
import importlib.util
from pathlib import Path
import subprocess
import sys

HERE = Path(__file__).resolve().parent


def module(name, path):
    spec = importlib.util.spec_from_file_location(name, path)
    result = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(result)
    return result


resident = module("resident", HERE.parent / "check_edits/resident.py")
packet = module("packet", HERE / "packet.py")
literals = module("literals", HERE / "literals.py")
syntax = module("syntax", HERE / "syntax.py")
require = resident.require
MAX_REQUEST = resident.MAX_INPUT + 1 + packet.MAX_PACKET


def split(request):
    require(type(request) is bytes and len(request) <= MAX_REQUEST, "request limit")
    line, sep, payload = request.partition(b"\n")
    require(sep and len(line) < resident.MAX_INPUT, "missing or excessive plan")
    plan = line + sep
    require(resident.encode(resident.decode(plan)) == plan, "noncanonical plan")
    tag = payload[:1]
    require(tag in (b"R", b"P", b"D", b"S"), "invalid source tag")
    base = payload[1:]
    if tag == b"P":
        base = packet.unpack(base)
    elif tag == b"D":
        base = literals.unpack(base)
    elif tag == b"S":
        base = syntax.unpack(base)
    require(len(base) <= resident.MAX_SOURCE, "source limit")
    return base, plan


def alternatives(base, plan, counter, tokenizer, *, syntax_v1=False):
    resident.prepare(base, plan)
    raw = plan + b"R" + base
    require(split(raw) == (base, plan), "invalid framing")
    choices = {"raw": raw}
    if len(base.decode().splitlines()) <= packet.MAX_LINES:
        choices["packet"] = plan + b"P" + packet.pack(base, counter, tokenizer)
    dictionary = literals.pack(base)
    if dictionary:
        choices["dictionary"] = plan + b"D" + dictionary
    if syntax_v1:
        compact = syntax.pack(base)
        if compact is not None:
            choices["syntax"] = plan + b"S" + compact
    for request in choices.values():
        require(split(request) == (base, plan), "packet mismatch")
    return choices


def encode(base, plan, counter, tokenizer, *, syntax_v1=False):
    options = alternatives(base, plan, counter, tokenizer, syntax_v1=syntax_v1)
    return min(options.values(), key=lambda value: counter.count(value, tokenizer))


def run(compiler, scratch, request, full=False):
    base, plan = split(request)
    return resident.run_supplied(compiler, base, scratch, plan, full)


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "scratch"):
        parser.add_argument("--" + name, type=Path, required=True)
    parser.add_argument("--full", action="store_true")
    args = parser.parse_args()
    try:
        request = sys.stdin.buffer.read(MAX_REQUEST + 1)
        status, response = run(args.compiler, args.scratch, request, args.full)
        sys.stdout.buffer.write(response)
        return status
    except (ValueError, OSError, RecursionError, subprocess.SubprocessError) as error:
        print(f"source check refused: {error}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    raise SystemExit(main())
