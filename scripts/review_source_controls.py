"""List potentially invisible source characters without copying the source into the report."""

import argparse
import hashlib
import json
from pathlib import Path
import re
import sys

MAX_BYTES = 4 * 1024 * 1024
MAX_ROWS = 64
SCHEMA = "semaprax.source-controls.v1"


class Refusal(ValueError):
    """Fixed diagnostic codes keep raw input and filenames out of error reports."""


def category(code):
    if code in (0x061C, 0x200E, 0x200F) or 0x202A <= code <= 0x202E or 0x2066 <= code <= 0x2069:
        return "direction"
    if code in (0x2028, 0x2029):
        return "separator"
    if code in (0xAD, 0x180E, 0xFEFF) or 0x200B <= code <= 0x200D or 0x2060 <= code <= 0x206F:
        return "format"
    if code < 32 or 127 <= code <= 159:
        return "control"
    return None


def review(data, limit=16, after=None):
    if len(data) > MAX_BYTES:
        raise Refusal("input_too_large")
    if type(limit) is not int or not 1 <= limit <= MAX_ROWS:
        raise Refusal("invalid_limit")
    digest = hashlib.sha256(data).hexdigest()
    offset = 0
    if after is not None:
        match = re.fullmatch(r"([0-9a-f]{64}):([1-9][0-9]{0,6})", after)
        if not match:
            raise Refusal("invalid_cursor")
        if match[1] != digest:
            raise Refusal("stale_source")
        offset = int(match[2])
    try:
        text = data.decode("utf-8")
    except UnicodeDecodeError as error:
        raise Refusal("invalid_utf8") from error

    # The compiler counts Unicode scalars and advances lines only on LF.
    # Editor coordinates use UTF-16 and fold CRLF while also treating lone CR as a break.
    line = column = 1
    editor_line = units = start = count = 0
    rows = []
    for i, c in enumerate(text):
        n = ord(c)
        end = start + (1 if n < 128 else 2 if n < 2048 else 3 if n < 65536 else 4)
        crlf = c == "\r" and text[i + 1 : i + 2] == "\n"
        kind = None if c in "\t\n" or crlf else category(n)
        if kind:
            if count >= offset and len(rows) < limit:
                rows.append(
                    dict(
                        code=f"U+{n:04X}",
                        kind=kind,
                        bytes=[start, end],
                        scalar=[line, column],
                        utf16=[editor_line, units],
                    )
                )
            count += 1
        if c == "\n":
            line += 1
            column = 1
        else:
            column += 1
        if c == "\n" or (c == "\r" and not crlf):
            editor_line += 1
            units = 0
        else:
            units += 1 + (n > 0xFFFF)
        start = end
    if offset and offset >= count:
        raise Refusal("invalid_cursor")
    following = offset + len(rows)
    return dict(
        schema=SCHEMA,
        source_sha256="sha256:" + digest,
        total=count,
        rows=rows,
        next=f"{digest}:{following}" if following < count else None,
    )


class Parser(argparse.ArgumentParser):
    def error(self, message):
        raise Refusal("invalid_arguments")


def main(argv=None):
    parser = Parser(description=__doc__, allow_abbrev=False)
    parser.add_argument("source", help="UTF-8 file or - for stdin")
    parser.add_argument("--limit", type=int, default=16, help="1 to 64 findings per page")
    parser.add_argument("--after", help="next cursor from a prior page")
    try:
        args = parser.parse_args(argv)
        if args.source == "-":
            data = sys.stdin.buffer.read(MAX_BYTES + 1)
        else:
            with Path(args.source).open("rb") as stream:
                data = stream.read(MAX_BYTES + 1)
        result = review(data, args.limit, args.after)
    except (Refusal, OSError) as exc:
        print(
            json.dumps(
                dict(schema=SCHEMA, error=str(exc) if isinstance(exc, Refusal) else "read_failed")
            )
        )
        return 2
    print(json.dumps(result, sort_keys=True, separators=(",", ":")))
    return int(result["total"] != 0)


if __name__ == "__main__":
    sys.exit(main())
