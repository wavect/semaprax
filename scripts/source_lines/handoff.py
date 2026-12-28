#!/usr/bin/env python3
"""Choose a complete first handoff from ordered JSON sources and a task."""

import argparse
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile

SUITE = Path(__file__).resolve().parents[2] / "benchmarks/cross-language-v1"
sys.path[:0] = [str(SUITE / part) for part in ("landscape", "repair_context")]
from text_exchange import CODES, GUIDE, require, wire  # noqa: E402
from common import (  # noqa: E402
    CheckedFailure, PINNED_TOKENIZERS, TokenCounter, compiler_argv, file_sha256,
)

LIMIT = 65536
FILE_LIMIT = 8192
# Independent prediction distinguishes a packet that cannot fit from a broken
# encoder. Scan original text once, never scanning substituted codes again.
ESCAPES = {phrase: "~" + code for code, phrase in CODES.items()} | {"~": "~~"}
MATCH = re.compile("|".join(map(re.escape, sorted(ESCAPES, key=len, reverse=True))))


def ordered(pairs):
    files = {}
    for label, source in pairs:
        require(re.fullmatch(r"[a-zA-Z_][a-zA-Z_0-9]*", label), "invalid label")
        require(label not in files, "duplicate label")
        require(type(source) is str and len(source.encode()) <= FILE_LIMIT, "invalid source")
        files[label] = source
    return files


def verify(compiler, work, verb, data, expected):
    with tempfile.TemporaryFile(dir=work) as out, tempfile.TemporaryFile(dir=work) as err:
        proc = subprocess.run(
            [compiler, "source-packet", verb], input=data, stdout=out, stderr=err,
            cwd=work, timeout=30, env=dict(HOME=str(work), TMPDIR=str(work), LC_ALL="C", PATH=os.defpath),
        )
        out.seek(0)
        require(proc.returncode == 0 and err.tell() == 0 and out.read(LIMIT + 1) == expected,
                f"unexpected source-packet {verb} result")


def alternatives(data, task, compiler, scratch):
    require(len(data) <= LIMIT and 0 < len(task.encode()) <= FILE_LIMIT, "input or task size")
    files = json.loads(data.decode("utf-8"), object_pairs_hook=ordered)
    require(type(files) is dict and files, "expected a nonempty file map")
    shape = "{" + ",".join(f'"{label}":text' for label in files) + "}"
    raw = wire([[task, f"Use {shape}."], files])
    compiler = Path(compiler_argv(compiler)[0])
    request = wire(["text1", files])
    if len(request) > LIMIT:
        return (raw,)
    encoded = {k: MATCH.sub(lambda m: ESCAPES[m[0]], v) for k, v in files.items()}
    packet = ["text1", encoded]
    payload = wire(packet)
    if len(payload) > LIMIT:
        return (raw,)

    before = file_sha256(compiler)
    with tempfile.TemporaryDirectory(dir=scratch) as root:
        work = Path(root)
        # The recipient gets every code, including ones absent from this input.
        verify(compiler, work, "pack", wire(["text1", CODES]),
               wire(["text1", {k: "~" + k for k in CODES}]))
        verify(compiler, work, "pack", request, payload)
        verify(compiler, work, "unpack", payload, wire(files))
        require(not any(work.iterdir()), "unexpected compiler files")
    require(before == file_sha256(compiler), "compiler drift")
    guide = GUIDE.replace('{"app":text}', shape)
    return raw, wire([[task, guide, CODES], packet])


def choose(options, counter, tokenizer):
    require(counter.identity(tokenizer)["package_version"] == "0.12.0", "tokenizer version")
    # min retains the first (raw) frame on ties.
    return min(options, key=lambda frame: counter.count(frame, tokenizer))


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--compiler", type=Path, required=True)
    parser.add_argument("--scratch", type=Path, required=True)
    parser.add_argument("--tokenizer", choices=PINNED_TOKENIZERS, required=True)
    parser.add_argument("--task", required=True)
    args = parser.parse_args()
    try:
        require(args.compiler.is_absolute() and args.scratch.is_absolute() and args.scratch.is_dir(),
                "use absolute paths and an existing scratch directory")
        data = sys.stdin.buffer.read(LIMIT + 1)
        options = alternatives(data, args.task, args.compiler, args.scratch)
        sys.stdout.buffer.write(choose(options, TokenCounter(), args.tokenizer))
        return 0
    except (ValueError, OSError, RecursionError, CheckedFailure, subprocess.SubprocessError) as error:
        print(f"handoff refused: {error}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    raise SystemExit(main())
