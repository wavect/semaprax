"""Measure complete, first and code-selected check responses after lossless replay."""

import argparse
from collections import Counter
import hashlib
from pathlib import Path
import tempfile

from common import (
    CheckedFailure,
    PINNED_TOKENIZERS,
    TokenCounter,
    compiler_argv,
    compiler_identity,
    dumps,
    run,
    sha256,
    strict_json,
)

SCHEMA = "semaprax.check-page.v1"
RUNS = "semaprax.check-runs.v1"
FILE = "many.spx"
LATE = "SPX-T202"


def require(condition):
    if not condition:
        raise CheckedFailure(
            "diagnostic_replay", "invalid check response or incomplete replay"
        )


def reference(result):
    require(
        result.status in (0, 1) and not result.stderr and result.stdout.endswith(b"\n")
    )
    lines = result.stdout[:-1].split(b"\n")
    # Pages and their report digest use the closed row without related locations.
    # A quoted string cannot contain this member text unescaped.
    for index, line in enumerate(lines):
        row, member, _ = line.partition(b',"related":[')
        lines[index] = row + b"}" if member else line
    items = [strict_json(line, "legacy") for line in lines]
    revision = None
    if result.status == 0:
        footer = items.pop()
        lines.pop()
        require(isinstance(footer, dict))
        revision = footer.get("revision")
        require(isinstance(revision, str) and revision)
        require(footer == {"status": "verified", "path": FILE, "revision": revision})
    for item in items:
        require(
            isinstance(item, dict)
            and set(item) == {"code", "severity", "path", "message", "help", "location"}
        )
        require(isinstance(item["code"], str) and isinstance(item["message"], str))
    require(any(d["severity"] == "error" for d in items) == (result.status == 1))
    return revision, items, b"".join(line + b"\n" for line in lines)


def binding(source, code, revision, diagnostics, schema=SCHEMA):
    h = hashlib.sha256()
    for part in (
        schema.encode(),
        FILE.encode(),
        source,
        (code or "").encode(),
        (revision or "").encode(),
    ):
        h.update(len(part).to_bytes(8, "big"))
        h.update(part)
    h.update(diagnostics)
    return h.hexdigest()


def decode(strings, rows, *, runs=False):
    require(isinstance(strings, list) and all(isinstance(s, str) for s in strings))
    require(len(set(strings)) == len(strings))
    used = set()

    def text(index):
        require(type(index) is int and 0 <= index < len(strings))
        require(index in used or index == len(used))
        used.add(index)
        return strings[index]

    for row in rows:
        require(isinstance(row, list) and len(row) == 7)
        ordinal, code, severity, msg, path, loc, help_id = row
        code = text(code)
        if isinstance(msg, list):
            require(runs and len(msg) == 3)
            prefix, n, suffix = msg
            before, after = text(prefix), text(suffix)
            require(type(n) is int and 0 <= n < 2**32)
            require(not any("0" <= c <= "9" for c in before))
            require(not after or not "0" <= after[0] <= "9")
            message = before + str(n) + after
        else:
            message = text(msg)
        if loc is not None:
            require(isinstance(loc, list) and len(loc) == 4)
            loc = dict(zip(("line", "column", "start", "end"), loc, strict=True))
        yield (
            ordinal,
            {
                "code": code,
                "severity": severity,
                "message": message,
                "path": None if path is None else text(path),
                "location": loc,
                "help": None if help_id is None else text(help_id),
            },
        )
    require(len(used) == len(strings))


def unpack(rows):
    """Expand only bounded integer progressions, never text or an unchecked count."""
    expanded = []
    for row in rows:
        require(type(row) is list and len(row) in (7, 9))
        ordinal, _, _, _, _, loc, _ = row[:7]
        require(type(ordinal) is int and ordinal >= 0)
        if loc is not None:
            require(
                type(loc) is list and len(loc) == 4 and all(type(n) is int for n in loc)
            )
        count, delta = 1, None
        if len(row) == 9:
            count, delta = row[7:]
            require(type(count) is int and count >= 3)
            if loc is None:
                require(delta is None)
            else:
                require(
                    type(delta) is list
                    and len(delta) == 4
                    and all(type(n) is int for n in delta)
                )
        require(len(expanded) + count <= 4096)
        series = row[3] if type(row[3]) is list else None
        if series is not None:
            require(count >= 3 and len(series) == 3)
            require(type(series[1]) is int and 0 <= series[1] <= 2**32 - count)
        for k in range(count):
            item = row[:7]
            item[0] += k
            if series is not None:
                item[3] = [series[0], series[1] + k, series[2]]
            if delta is not None:
                item[5] = [n + k * d for n, d in zip(loc, delta, strict=True)]
            if item[5] is not None:
                line, column, start, end = item[5]
                require(line >= 1 and column >= 1 and 0 <= start <= end)
            expanded.append(item)
    return expanded


def replay(source, legacy, code, limit, fetch, *, runs=False):
    revision, items, diagnostics = reference(legacy)
    schema = RUNS if runs else SCHEMA
    digest = binding(source, code, revision, diagnostics, schema)
    selected = [
        (i, d) for i, d in enumerate(items) if code is None or d["code"] == code
    ]
    counts = dict(Counter(d["code"] for d in items))
    pages = []
    offset = 0
    while True:
        response = fetch(f"{digest}:{offset}" if offset else None)
        require(response.status == legacy.status and not response.stderr)
        wire = response.stdout
        require(len(wire) <= 32768 and wire.endswith(b"\n") and wire.count(b"\n") == 1)
        doc = strict_json(wire, "page")
        require(isinstance(doc, dict))
        rows = doc.pop("rows", None)
        strings = doc.pop("strings", None)
        require(
            isinstance(rows, list) and len(rows) <= limit and (rows or not selected)
        )
        if runs:
            rows = unpack(rows)
        end = offset + len(rows)
        require(end <= len(selected))
        expected = {
            "schema": schema,
            "report": digest,
            "revision": revision,
            "total": len(items),
            "counts": counts,
            "matched": len(selected),
            "offset": offset,
            "next": end if end < len(selected) else None,
        }
        # Canonical JSON distinguishes false, zero and 0.0, unlike Python equality.
        require(dumps(doc) == dumps(expected))
        # Compare incrementally so a repeated long message cannot amplify
        # a malformed page into one large reserialized document.
        for actual, wanted in zip(
            decode(strings, rows, runs=runs), selected[offset:end], strict=True
        ):
            require(dumps(actual) == dumps(wanted))
        pages.append(wire)
        if end == len(selected):
            return pages
        offset = end


def sample(n):
    source = "module many;\n// 👋\n"
    for i in range(n):
        source += f'@id("many.f{i}")\nfn f{i}() -> i64 {{ true }}\n'
    value = "lost" if n else "42"
    return (source + f'@id("many.main")\nfn main() -> i64 {{ {value} }}\n').encode()


def measure(argv, root, tokens):
    def cost(pages):
        return {
            "calls": len(pages),
            "bytes": sum(map(len, pages)),
            **(
                {
                    name: sum(tokens.count(data, name) for data in pages)
                    for name in PINNED_TOKENIZERS
                }
                if tokens
                else {}
            ),
        }

    result = []
    fixtures = {f"repeated_{n}": sample(n) for n in (0, 1, 8, 32)}
    fixtures.update(empty=b"", unicode_parse="module many; π".encode())
    for name, source in fixtures.items():
        path = root / FILE
        path.write_bytes(source)
        cmd = [*argv, "check", FILE]
        legacy = run([*cmd, "--json"], root, timeout=30)
        _, items, _ = reference(legacy)
        if name.startswith("repeated_"):
            n = int(name.split("_")[1])
            require(
                [d["code"] for d in items] == ["SPX-T103"] * n + ([LATE] if n else [])
            )
        else:
            require(legacy.status == 1 and len(items) == 1)
        entry = {
            "case": name,
            "source": sha256(source),
            "legacy": cost([legacy.stdout]),
            "limits": {},
        }
        for limit in (4, 64):

            def collect(code):
                def fetch(cursor):
                    flags = ["--diagnostics", str(limit)]
                    if code:
                        flags += ["--code", code]
                    if cursor:
                        flags += ["--after", cursor]
                    return run([*cmd, *flags], root, timeout=30, max_stdout=32768)

                return replay(source, legacy, code, limit, fetch)

            pages = collect(None)
            metrics = {"first": cost(pages[:1]), "complete": cost(pages)}
            if items and items[-1]["code"] == LATE:
                focused = collect(LATE)
                metrics.update(
                    selected=cost(focused),
                    discovery_then_selected=cost(pages[:1] + focused),
                )
                collect("SPX-T103")  # also verify continuation inside a selection
            else:
                collect(LATE)  # verified and unmatched failing streams
            entry["limits"][str(limit)] = metrics
            require(path.read_bytes() == source)
        result.append(entry)
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--semaprax", type=Path, required=True)
    parser.add_argument("--verify-bytes", action="store_true")
    args = parser.parse_args()
    argv = compiler_argv(args.semaprax)
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        report = {
            "schema": "semaprax.diagnostic-cost.v1",
            "compiler": compiler_identity(argv, root, 30),
            "tokenizers": {} if args.verify_bytes else PINNED_TOKENIZERS,
            "cases": measure(argv, root, None if args.verify_bytes else TokenCounter()),
        }
    print(dumps(report).decode(), end="")


if __name__ == "__main__":
    main()
