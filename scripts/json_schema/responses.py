"""One self-contained JSON response for a batch of schema validator results."""

import argparse
import json
from pathlib import Path
import re
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
from admission import Refusal, expect  # noqa: E402
from table import STANDARD, encode, pack, unpack  # noqa: E402

WIRE = "spx.responses.1"
LIMIT = 1 << 20


def observed(codes):
    expect(type(codes) is list and 1 <= len(codes) <= 256, "batch-size")
    expect(all(type(i) is int and 0 <= i <= 99999 for i in codes), "unknown-code")
    return sorted(set(codes).difference(range(len(STANDARD))))


def compact(row):
    expect(
        type(row) is list and len(row) == 2 and all(type(v) is str for v in row),
        "row",
    )
    rule, path = row
    expect(re.fullmatch("[a-zA-Z][a-zA-Z0-9]*", rule) and len(rule) <= 64, "rule")
    expect(
        (not path or path.startswith("/"))
        and not re.search("~(?![01])", path)
        and not re.search(r"[\ud800-\udfff]", path)
        and len(encode(path)) <= 16384,
        "pointer",
    )
    return path if path and path.rsplit("/", 1)[1] == rule else row


def sparse(report, codes):
    """Check the complete generation binding before selecting a subset of rows."""
    indices = observed(codes)
    try:
        binding = report["binding"]
        expect(unpack(pack(report), binding) == report, "table")
    except Refusal:
        raise
    except (KeyError, TypeError, IndexError, ValueError, AttributeError):
        raise Refusal("table") from None
    rows = report["errors"]
    expect(max(codes) < len(rows), "unknown-code")
    entries = [compact(rows[i]) for i in indices]
    raw = encode([WIRE, binding, codes, entries])
    expect(len(raw) <= LIMIT, "packet-size")
    return raw


def expand(raw, binding, report=None):
    """Decode for display. Only a complete report can check the selected rows."""
    expect(type(raw) is bytes and 0 < len(raw) <= LIMIT, "packet-size")
    try:
        packet = json.loads(raw.decode("ascii"))
    except (ValueError, RecursionError):
        raise Refusal("packet") from None
    expect(type(packet) is list and len(packet) == 4 and packet[0] == WIRE, "packet")
    _, claimed, codes, entries = packet
    expect(
        type(binding) is str and re.fullmatch("sha256:[0-9a-f]{64}", binding), "digest"
    )
    expect(claimed == binding, "stale")
    indices = observed(codes)
    expect(type(entries) is list and len(entries) == len(indices), "entries")
    rows = dict(enumerate(STANDARD))
    for code, item in zip(indices, entries, strict=True):
        row = [item.rsplit("/", 1)[-1], item] if type(item) is str else item
        expect(compact(row) == item, "noncanonical")
        rows[code] = row
    expect(encode(packet) == raw, "noncanonical")
    if report is not None:
        expect(sparse(report, codes) == raw, "mismatch")
    return b"".join(
        encode(dict(code=i, rule=rows[i][0], path=rows[i][1])) for i in codes
    )


def main():
    parser = argparse.ArgumentParser(allow_abbrev=False)
    parser.add_argument("mode", choices=("sparse", "expand", "verify"))
    parser.add_argument("binding")
    parser.add_argument("codes", nargs="*")
    args = parser.parse_args()
    try:
        if args.mode == "sparse":
            expect(1 <= len(args.codes) <= 256, "batch-size")
            expect(
                all(re.fullmatch("0|[1-9][0-9]{0,4}", c) for c in args.codes),
                "unknown-code",
            )
            report = unpack(sys.stdin.buffer.read(LIMIT + 1), args.binding)
            result = sparse(report, [int(c) for c in args.codes])
        else:
            expect(not args.codes, "arguments")
            raw = sys.stdin.buffer.readline(LIMIT + 1)
            rest = sys.stdin.buffer.read(LIMIT + 1)
            report = None
            if args.mode == "verify":
                report = unpack(rest, args.binding)
            else:
                expect(not rest, "trailing")
            result = expand(raw, args.binding, report)
    except Refusal as error:
        sys.stderr.buffer.write(encode(dict(error=error.code, path=error.path)))
        return 1
    sys.stdout.buffer.write(result)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
