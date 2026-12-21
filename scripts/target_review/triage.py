"""Check an ordered list of independent UTF-8 files and explain a selected index."""

import json
from pathlib import Path
import re
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "check_edits"))
import resident  # noqa: E402

MAX_REPLY = 4 << 20
CLEAN = (0, 0, None, None)
USAGE = "triage.py --compiler PATH --scratch DIR [--max-bytes N] [--focus INDEX] [--] FILE..."


class Refused(ValueError):
    """Fixed diagnostic codes keep raw paths and compiler output off stderr."""


def require(condition, reason="invalid-receipt"):
    if not condition:
        raise Refused(reason)


def options(argv):
    flags = {}
    args = iter(argv)
    paths = []
    for arg in args:
        if arg == "--":
            paths.extend(args)
            break
        if not arg.startswith("-"):
            paths.append(arg)
            continue
        require(
            arg in ("--compiler", "--scratch", "--focus", "--max-bytes")
            and arg not in flags,
            "invalid-options",
        )
        value = next(args, None)
        require(value, "invalid-options")
        flags[arg] = value
    require(
        "--compiler" in flags and "--scratch" in flags and 1 <= len(paths) <= 32,
        "invalid-options",
    )
    budget = flags.get("--max-bytes", "4096")
    require(
        re.fullmatch(r"[1-9][0-9]{0,6}", budget) and int(budget) <= MAX_REPLY,
        "invalid-budget",
    )
    focus = flags.get("--focus")
    if focus is not None:
        require(
            re.fullmatch(r"0|[1-9][0-9]?", focus) and int(focus) < len(paths),
            "invalid-index",
        )
        focus = int(focus)
    return (
        Path(flags["--compiler"]),
        Path(flags["--scratch"]),
        [Path.cwd() / p for p in paths],
        int(budget),
        focus,
    )


def unique(pairs):
    result = {}
    for key, value in pairs:
        require(key not in result)
        result[key] = value
    return result


def decode(raw):
    require(
        len(raw) <= MAX_REPLY
        and raw.endswith(b"\n")
        and b"\n" not in raw[:-1]
        and b"\r" not in raw
    )
    return json.loads(raw.decode("utf-8"), object_pairs_hook=unique)


def check_location(code, span, source):
    require(type(code) is str and re.fullmatch("SPX-[A-Z0-9][A-Z0-9-]{0,62}", code))
    if span is None:
        return
    require(type(span) is list and len(span) == 2 and all(type(n) is int for n in span))
    require(0 <= span[0] <= span[1] <= len(source))
    for pos in span:
        require(
            pos == len(source) or source[pos] & 0xC0 != 0x80, "invalid-utf8-boundary"
        )


def expand(raw, status, request, sources):
    # At most 32 runs with one bounded code and span each.
    require(len(raw) <= 8192, "triage-limit")
    doc = decode(raw)
    require(type(doc) is dict and set(doc) == {"schema", "request", "runs"})
    require(doc["schema"] == "semaprax.check-triage.v1")
    require(doc["request"] == resident.digest(request), "request-mismatch")
    runs = doc["runs"]
    require(type(runs) is list and 1 <= len(runs) <= len(sources))
    rows = []
    for run in runs:
        require(type(run) is list and len(run) in (1, 5))
        n = run[0]
        require(type(n) is int and 1 <= n <= len(sources) - len(rows))
        summary = CLEAN
        if len(run) == 5:
            _, errors, warnings, code, span = run
            require(all(type(v) is int and 0 <= v < 2**64 for v in (errors, warnings)))
            require(0 < errors + warnings < 2**64)
            for source in sources[len(rows) : len(rows) + n]:
                check_location(code, span, source)
            summary = (errors, warnings, code, span)
        require(not rows or rows[-1] != summary, "noncanonical-runs")
        rows.extend([summary] * n)
    require(len(rows) == len(sources))
    require(status == int(any(row[0] for row in rows)), "status-mismatch")
    return rows


def detail(raw, status, source, summary):
    # Recompute the selected summary in diagnostic order, including a
    # warning before the first error. No paths or identities enter the call.
    doc = decode(raw)
    require(
        type(doc) is list
        and doc
        and type(doc[0]) is int
        and doc[0] == status
        and status in (0, 1)
    )
    first = {}
    counts = {"error": 0, "warning": 0}
    for row in doc[1:]:
        require(type(row) is list and len(row) == 4)
        severity, code, span, message = row
        require(severity in ("error", "warning") and type(message) is str and message)
        message.encode("utf-8")
        check_location(code, span, source)
        first.setdefault(severity, (code, span))
        counts[severity] += 1
    lead = first.get("error", first.get("warning", (None, None)))
    require(status == int(counts["error"] > 0), "status-mismatch")
    require((counts["error"], counts["warning"], *lead) == summary, "focus-mismatch")
    return json.dumps(doc, ensure_ascii=True, separators=(",", ":"))


def line(index, row):
    errors, warnings, code, span = row
    if row == CLEAN:
        return f"{index} clean"
    location = "-" if span is None else f"{span[0]}:{span[1]}"
    return f"{index} {errors} {warnings} {code} {location}"


def run(argv):
    compiler, scratch, paths, budget, focus = options(argv)
    resident.regular(compiler)
    require(
        scratch.is_absolute() and scratch.is_dir() and not scratch.is_symlink(),
        "invalid-scratch",
    )
    sources = []
    size = 0
    for path in paths:
        raw = resident.read_base(path)
        size += len(raw)
        require(size <= resident.MAX_FRAME, "request-limit")
        sources.append(raw)
    request = resident.encode([raw.decode("utf-8") for raw in sources])[:-1]
    require(len(request) <= resident.MAX_FRAME, "request-limit")
    status, reply = resident.invoke(
        [str(compiler), "check", "--triage-json"], request, scratch, MAX_REPLY
    )
    rows = expand(reply, status, request, sources)
    errors = sum(row[0] for row in rows)
    warnings = sum(row[1] for row in rows)
    output = [
        f"{len(rows)} inputs {errors} errors {warnings} warnings {resident.digest(request)}"
    ]
    if focus is None:
        output.extend(line(i, row) for i, row in enumerate(rows) if row != CLEAN)
    else:
        source = sources[focus]
        code, raw = resident.invoke(
            [str(compiler), "check", "--brief-json"], source, scratch, MAX_REPLY
        )
        text = detail(raw, code, source, rows[focus])
        output.extend((line(focus, rows[focus]), f"detail {focus} {text}"))
    result = ("\n".join(output) + "\n").encode()
    require(len(result) <= budget, "budget-exceeded")
    for path, source in zip(paths, sources, strict=True):
        require(resident.read_base(path) == source, "source-drift")
    return status, result


def main():
    if sys.argv[1:] == ["--help"]:
        print(USAGE)
        return 0
    try:
        status, output = run(sys.argv[1:])
    except Refused as exc:
        print(str(exc), file=sys.stderr)
        return 2
    except (OSError, ValueError, RecursionError, subprocess.SubprocessError):
        print("input-or-compiler-refused", file=sys.stderr)
        return 2
    sys.stdout.buffer.write(output)
    return status


if __name__ == "__main__":
    sys.exit(main())
