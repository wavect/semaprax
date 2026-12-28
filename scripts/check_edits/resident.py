#!/usr/bin/env python3
"""Check a local UTF-8 snapshot and successive byte edits without writing it."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import resource
import re
import stat
import subprocess
import sys
import tempfile

MAX_SOURCE = 256 << 10
MAX_INPUT = 8 << 20
MAX_OUTPUT = 16 << 20
MAX_FRAME = 1 << 20
TIMEOUT = 60


def require(condition, message):
    if not condition:
        raise ValueError(message)


def digest(data):
    return "sha256:" + hashlib.sha256(data).hexdigest()


def encode(value):
    return (
        json.dumps(
            value, ensure_ascii=False, separators=(",", ":"), allow_nan=False
        ).encode("utf-8")
        + b"\n"
    )


def decode(raw):
    return json.loads(
        raw.decode("utf-8"),
        parse_constant=lambda _: (_ for _ in ()).throw(ValueError("invalid constant")),
    )


def prepare(base: bytes, raw: bytes) -> tuple[list[bytes], list[bytes]]:
    require(len(base) <= MAX_SOURCE and len(raw) <= MAX_INPUT, "input limit")
    text = base.decode("utf-8")
    doc = decode(raw)
    require(
        type(doc) is list and 2 <= len(doc) <= 64 and doc[0] == digest(base),
        "invalid base digest or rounds",
    )
    sources = [base]
    frames = [encode([text])]
    total = len(base)
    for edits in doc[1:]:
        require(type(edits) is list and 1 <= len(edits) <= 128, "invalid edit round")
        before = sources[-1]
        pieces = []
        previous_start, previous_end = -1, 0
        for edit in edits:
            require(type(edit) is list and len(edit) == 3, "invalid edit")
            start, end, replacement = edit
            require(
                type(start) is int
                and type(end) is int
                and type(replacement) is str
                and previous_start < start
                and previous_end <= start <= end <= len(before),
                "invalid edit range",
            )
            # Already-valid UTF-8, so only continuation bytes are interior.
            require(
                all(i == len(before) or before[i] & 0xC0 != 0x80 for i in (start, end)),
                "invalid UTF-8 boundary",
            )
            pieces.extend((before[previous_end:start], replacement.encode("utf-8")))
            previous_start, previous_end = start, end
        pieces.append(before[previous_end:])
        after = b"".join(pieces)
        require(len(after) <= MAX_SOURCE, "source limit")
        after.decode("utf-8")
        total += len(after)
        require(total <= MAX_INPUT, "cumulative source limit")
        frame = encode([digest(before), edits])
        require(len(frame) - 1 <= MAX_FRAME, "frame limit")
        frames.append(frame)
        sources.append(after)
    require(
        len(frames[0]) - 1 <= MAX_FRAME and sum(map(len, frames)) <= MAX_INPUT,
        "frame budget",
    )
    return sources, frames


def regular(path):
    require(path.is_absolute(), "absolute path required")
    require(stat.S_ISREG(path.lstat().st_mode), "regular file required")


def read_base(path):
    regular(path)
    flags = os.O_RDONLY | os.O_NONBLOCK | getattr(os, "O_NOFOLLOW", 0)
    fd = os.open(path, flags)
    with os.fdopen(fd, "rb") as f:
        require(stat.S_ISREG(os.fstat(f.fileno()).st_mode), "regular file required")
        data = f.read(MAX_SOURCE + 1)
    require(len(data) <= MAX_SOURCE, "source limit")
    return data


class NavigationRefused(ValueError):
    """Only the compiler's empty, explicitly unsupported editor response."""


def invoke(argv, wire, scratch, budget):
    def limit_file():
        resource.setrlimit(resource.RLIMIT_FSIZE, (budget, budget))

    with (
        tempfile.TemporaryFile(dir=scratch) as out,
        tempfile.TemporaryFile(dir=scratch) as err,
    ):
        try:
            proc = subprocess.run(
                argv,
                input=wire,
                stdout=out,
                stderr=err,
                timeout=TIMEOUT,
                check=False,
                preexec_fn=limit_file,
                cwd=scratch,
                env={"HOME": str(scratch), "TMPDIR": str(scratch), "LC_ALL": "C"},
            )
        except subprocess.TimeoutExpired as exc:
            raise ValueError("compiler timeout") from exc
        if proc.returncode == 1 and not out.tell() and argv[1:2] == ["editor-buffer"]:
            err.seek(0)
            if err.read(128) == b"editor-buffer source or request outside checked navigation profile\n":
                raise NavigationRefused("outside checked navigation profile")
            err.seek(0, 2)
        require(out.tell() <= budget and not err.tell(), "compiler output limit")
        out.seek(0)
        return proc.returncode, out.read(budget + 1)


def brief_line(line):
    value = decode(line)
    require(
        type(value) is list and value and type(value[0]) is int and value[0] in (0, 1),
        "invalid brief response",
    )
    for row in value[1:]:
        require(
            type(row) is list
            and len(row) == 4
            and row[0] in ("error", "warning")
            and type(row[1]) is str
            and (
                row[2] is None
                or type(row[2]) is list
                and len(row[2]) == 2
                and all(type(x) is int and x >= 0 for x in row[2])
                and row[2][0] <= row[2][1]
            )
            and type(row[3]) is str,
            "invalid brief diagnostic",
        )
    require(
        value[0] == int(any(row[0] == "error" for row in value[1:])),
        "diagnostic status mismatch",
    )
    return value[0]


def summary_line(line, source):
    value = decode(line)
    if value == []:
        return 0
    require(type(value) is list and len(value) == 4, "invalid summary response")
    errors, warnings, code, span = value
    # Match the diagnostic namespace and three-digit suffix in installed_diagnostics.
    require(
        type(errors) is int
        and errors >= 0
        and type(warnings) is int
        and warnings >= 0
        and errors + warnings > 0
        and type(code) is str
        and re.fullmatch(r"SPX-[A-Z]{1,13}[0-9]{3}", code),
        "invalid summary diagnostic",
    )
    if span is not None:
        require(
            type(span) is list
            and len(span) == 2
            and all(type(i) is int for i in span)
            and 0 <= span[0] <= span[1] <= len(source)
            and all(i == len(source) or source[i] & 0xC0 != 0x80 for i in span),
            "invalid summary span",
        )
    return int(errors > 0)


def full_line(line, source):
    value = decode(line)
    require(
        type(value) is dict
        and value.get("schema") == "semaprax.check-batch.v1"
        and type(value.get("items")) is list
        and len(value["items"]) == 1,
        "invalid full response",
    )
    item = value["items"][0]
    require(
        type(item) is dict
        and type(item.get("index")) is int
        and item["index"] == 0
        and item.get("source") == digest(source)
        and type(item.get("exit")) is int
        and item["exit"] in (0, 1)
        and type(item.get("rows")) is list,
        "invalid full item",
    )
    rows = item["rows"]
    require(all(type(row) is dict for row in rows), "invalid full rows")
    errors = [row for row in rows if row.get("severity") == "error"]
    footers = [row for row in rows if row.get("status") == "verified"]
    if item["exit"] == 0:
        require(
            not errors
            and len(footers) == 1
            and rows[-1] is footers[0]
            and footers[0].get("path") == "probe.spx"
            and type(footers[0].get("revision")) is str
            and re.fullmatch(r"sha256:[0-9a-f]{64}", footers[0]["revision"]),
            "invalid verified footer",
        )
    else:
        require(errors and not footers, "invalid rejected result")
    return item["exit"]


def run(
    compiler: Path, base_path: Path, scratch: Path, raw: bytes,
    full: bool = False, summary: bool = False,
) -> tuple[int, bytes]:
    base = read_base(base_path)
    result = run_supplied(compiler, base, scratch, raw, full, summary)
    require(read_base(base_path) == base, "base changed")
    return result


def run_supplied(
    compiler: Path, base: bytes, scratch: Path, raw: bytes,
    full: bool = False, summary: bool = False,
) -> tuple[int, bytes]:
    require(not (full and summary), "mutually exclusive response modes")
    regular(compiler)
    require(
        scratch.is_absolute() and scratch.is_dir(),
        "absolute scratch directory required",
    )
    sources, frames = prepare(base, raw)
    argv = [str(compiler), "check", "--edits-json", "--multi"]
    if full:
        argv.append("--full")
    elif summary:
        argv.append("--summary")
    status, response = invoke(argv, b"".join(frames), scratch, MAX_OUTPUT)
    require(response.endswith(b"\n"), "incomplete response")
    replies = response.splitlines(keepends=True)
    require(
        len(replies) == len(sources) and all(line.endswith(b"\n") for line in replies),
        "missing response",
    )
    if full or summary:
        validate = full_line if full else summary_line
        statuses = [validate(line, source) for line, source in zip(replies, sources)]
    else:
        statuses = [brief_line(line) for line in replies]
    require(status == max(statuses), "compiler status mismatch")
    require(sum(map(len, replies)) <= MAX_OUTPUT, "response limit")
    return max(statuses), b"".join(replies)


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "base", "scratch"):
        parser.add_argument("--" + name, type=Path, required=True)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--full", action="store_true")
    mode.add_argument("--summary", action="store_true")
    args = parser.parse_args()
    try:
        raw = sys.stdin.buffer.read(MAX_INPUT + 1)
        require(len(raw) <= MAX_INPUT, "input limit")
        status, output = run(
            args.compiler, args.base, args.scratch, raw, args.full, args.summary
        )
        sys.stdout.buffer.write(output)
        return status
    except (ValueError, OSError, RecursionError, subprocess.SubprocessError) as error:
        print(f"resident edit check refused: {error}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    raise SystemExit(main())
