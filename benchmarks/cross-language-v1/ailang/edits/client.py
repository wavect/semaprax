"""Plan and run a bounded sequence of local checks, charging every request byte."""

import argparse
import json
from pathlib import Path
import subprocess
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "repair_context"))
from common import PINNED_TOKENIZERS, TokenCounter, sha256  # noqa: E402

LIMIT = 1 << 20
OUTPUT = 16 << 20


def require(ok, message):
    if not ok:
        raise ValueError(message)


def patch(before, after):
    """Retain the longest common prefix then suffix on code point boundaries."""
    a, b = before.decode(), after.decode()
    n = min(len(a), len(b))
    left = right = 0
    while left < n and a[left] == b[left]:
        left += 1
    while right < n - left and a[-1 - right] == b[-1 - right]:
        right += 1
    return [
        sha256(before),
        len(a[:left].encode()),
        len(a[: len(a) - right].encode()),
        b[left : len(b) - right],
    ]


def frame(fields):
    return (
        json.dumps(fields, ensure_ascii=False, separators=(",", ":")).encode() + b"\n"
    )


def choose(sources, counter, tokenizer):
    require(
        type(sources) is list
        and 1 <= len(sources) <= 64
        and all(type(s) is bytes and len(s) <= 32768 for s in sources)
        and sum(map(len, sources)) <= LIMIT,
        "invalid source collection",
    )
    require(
        tokenizer in PINNED_TOKENIZERS
        and counter.identity(tokenizer)["package_version"] == "0.12.0",
        "tokenizer unavailable",
    )
    edits = [frame([sources[0].decode()])]
    edits.extend(frame(patch(a, b)) for a, b in zip(sources, sources[1:]))
    full_count = sum(counter.count(s, tokenizer) for s in sources)
    edit_count = sum(counter.count(f, tokenizer) for f in edits)
    if edit_count < full_count:
        return "edits", edits, edit_count
    return "brief", sources, full_count


def execute(compiler, work, mode, frames):
    require(
        compiler.is_absolute()
        and compiler.is_file()
        and mode in ("edits", "brief")
        and frames,
        "invalid checker or delivery",
    )
    env = {"HOME": str(work), "TMPDIR": str(work), "LC_ALL": "C"}
    output = bytearray()
    inputs = [b"".join(frames)] if mode == "edits" else frames
    status = 0
    for data in inputs:
        with (
            tempfile.TemporaryFile(dir=work) as out,
            tempfile.TemporaryFile(dir=work) as err,
        ):
            p = subprocess.run(
                [compiler, "check", "--" + mode + "-json"],
                input=data,
                stdout=out,
                stderr=err,
                timeout=15,
                cwd=work,
                env=env,
            )
            require(
                p.returncode in (0, 1)
                and not err.tell()
                and out.tell() <= OUTPUT - len(output),
                "checker refusal",
            )
            out.seek(0)
            raw = out.read()
        parts = raw.split(b"\n")
        expected = len(frames) if mode == "edits" else 1
        require(parts[-1] == b"" and len(parts) == expected + 1, "reply framing")
        codes = []
        for line in parts[:-1]:
            row = json.loads(line.decode())
            require(
                type(row) is list and row and type(row[0]) is int and row[0] in (0, 1),
                "invalid reply",
            )
            codes.append(row[0])
        require(max(codes) == p.returncode, "exit disagreement")
        output.extend(raw)
        status = max(status, p.returncode)
    return status, bytes(output)


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--compiler", required=True, type=Path)
    parser.add_argument("--scratch", required=True, type=Path)
    parser.add_argument("--tokenizer", choices=PINNED_TOKENIZERS, default="o200k_base")
    args = parser.parse_args()
    require(
        args.scratch.is_absolute() and args.scratch.is_dir(),
        "absolute scratch required",
    )
    raw = sys.stdin.buffer.read(LIMIT + 1)
    require(len(raw) <= LIMIT, "input limit")
    values = json.loads(raw.decode())
    require(
        type(values) is list and all(type(v) is str for v in values),
        "expected a source array",
    )
    mode, frames, _ = choose(
        [v.encode() for v in values], TokenCounter(), args.tokenizer
    )
    with tempfile.TemporaryDirectory(dir=args.scratch) as root:
        status, output = execute(args.compiler, root, mode, frames)
    sys.stdout.buffer.write(output)
    return status


if __name__ == "__main__":
    try:
        sys.exit(main())
    except (ValueError, RuntimeError, OSError, subprocess.SubprocessError) as error:
        print("check client refused", error, file=sys.stderr)
        sys.exit(2)
