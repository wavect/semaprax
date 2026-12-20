"""Replay the same six formatter workloads and price exact multi-edit replies."""

import argparse
import json
from pathlib import Path
import tempfile

from common import (
    PINNED_TOKENIZERS,
    TokenCounter,
    compiler_argv,
    dumps,
    run,
    run_ok,
    sha256,
    strict_json,
)
from formatter_cost import cases, require


def decode(reply, baseline):
    doc = strict_json(reply, "edit response")
    require(
        doc["schema"] == "semaprax.fmt-edits.v1"
        and doc["canonical"] is False
        and type(doc["checked"]) is int
        and doc["checked"] == 1
        and doc["max_edits"] == 64
        and doc["max_replacement_bytes"] == 4096
    )
    (row,) = doc["changes"]
    require(
        row["path"] == "demo.spx"
        and row["mode"] in ("lines", "range")
        and row["source_sha256"] == baseline["source"]
        and row["canonical_sha256"] == baseline["canonical"]
        and "omitted" not in row
    )
    edits = row["edits"]
    require(isinstance(edits, list) and 1 <= len(edits) <= 64)
    require(row["mode"] != "range" or len(edits) == 1)
    if baseline["scattered"] and baseline["helpers"] == 128:
        require(row["mode"] == "lines" and len(edits) == 2)
    cursor = total = 0
    for start, end, text in edits:
        require(
            type(start) is int
            and type(end) is int
            and cursor <= start <= end
            and isinstance(text, str)
        )
        cursor = end
        total += len(text.encode())
    require(type(row["replacement_bytes"]) is int and total == row["replacement_bytes"] <= 4096)
    return row


def verify(source, canonical, row):
    require(sha256(source) == row["source_sha256"] and sha256(canonical) == row["canonical_sha256"])
    result = bytearray()
    cursor = 0
    for start, end, text in row["edits"]:
        require(end <= len(source))
        source[cursor:start].decode()
        source[start:end].decode()
        result.extend(source[cursor:start])
        result.extend(text.encode())
        cursor = end
    result.extend(source[cursor:])
    require(result == canonical)


def live(compiler, baseline):
    with tempfile.TemporaryDirectory() as work:
        root = Path(work)
        path = root / "demo.spx"
        for n, raw in cases():
            path.write_bytes(raw)
            run_ok([*compiler, "fmt", path.name], root, timeout=15)
            canonical = path.read_bytes()
            run_ok([*compiler, "check", path.name], root, timeout=15)
            for scattered in (False, True):
                source = canonical.replace(b"f0(2)", b"f0(  2 )")
                if scattered:
                    source = source.replace(b"module demo;", b"module  demo;")
                path.write_bytes(source)
                args = [*compiler, "fmt", path.name, "--check", "--edits"]
                reply = run(args, root, timeout=15)
                require(reply.status == 1 and not reply.stderr and path.read_bytes() == source)
                again = run(args, root, timeout=15)
                require(
                    again.status == 1
                    and not again.stderr
                    and reply.stdout == again.stdout
                    and path.read_bytes() == source
                )
                ref = next(r for r in baseline if (r["helpers"], r["scattered"]) == (n, scattered))
                verify(source, canonical, decode(reply.stdout, ref))
                yield reply.stdout


def measure(replies, baseline):
    counts = TokenCounter()
    observations = []
    for reply, ref in zip(replies, baseline, strict=True):
        row = decode(reply, ref)
        observations.append(
            dict(
                helpers=ref["helpers"],
                scattered=ref["scattered"],
                mode=row["mode"],
                edits=len(row["edits"]),
                replacement_bytes=row["replacement_bytes"],
                reply=sha256(reply),
                preview=dict(
                    bytes=len(reply), **{enc: counts.count(reply, enc) for enc in PINNED_TOKENIZERS}
                ),
            )
        )
    return observations


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    inputs = parser.add_mutually_exclusive_group(required=True)
    inputs.add_argument("--semaprax", type=Path)
    inputs.add_argument("--trace", type=Path, help="one JSON string per captured response")
    parser.add_argument(
        "--capture", action="store_true", help="emit verified synthetic replies without tokenizers"
    )
    args = parser.parse_args()
    baseline = strict_json(Path(__file__).with_name("formatter-cost.json").read_bytes(), "baseline")
    if args.trace:
        require(not args.capture)
        data = [
            strict_json(line, "trace").encode() for line in args.trace.read_bytes().splitlines()
        ]
    else:
        data = list(live(compiler_argv(args.semaprax), baseline))
    require(len(data) == len(baseline) == 6)
    if args.capture:
        for response in data:
            print("EDITS_TRACE", json.dumps(response.decode()))
    else:
        print(dumps(measure(data, baseline)).decode(), end="")
