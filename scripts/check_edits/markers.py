"""Verify a whole-line marker repair locally, without writing the input."""

import argparse
import json
from pathlib import Path
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
import resident as r  # noqa: E402

MAX_EDITS = (r.MAX_SOURCE + 1) // 4
MAX_PLAN = 1 << 20


def unique(pairs):
    obj = dict(pairs)
    r.require(len(obj) == len(pairs), "duplicate key")
    return obj


def envelope(raw, source, op):
    r.require(raw.endswith(b"\n") and raw.count(b"\n") == 1, "one report required")
    doc = json.loads(
        raw.decode(), object_pairs_hook=unique, parse_constant=reject_constant
    )
    r.require(
        type(doc) is dict
        and set(doc) == {"operation", "schema", "source_sha256", "projection"}
        and doc["operation"] == op
        and doc["schema"] == "semaprax.editor-buffer.v1"
        and doc["source_sha256"] == r.digest(source)
        and type(doc["projection"]) is dict,
        "envelope",
    )
    return doc["projection"]


def reject_constant(_):
    raise ValueError("non-finite number")


def expand(source, plan):
    r.require(
        type(plan) is dict
        and set(plan)
        == {
            "status",
            "outcome",
            "candidate_warnings",
            "candidate_sha256",
            "count",
            "runs",
        }
        and plan["status"] == "rejected"
        and plan["outcome"] == "checked",
        "unverified proposal",
    )
    count, rows = plan["count"], plan["runs"]
    r.require(
        type(count) is int
        and 1 <= count <= MAX_EDITS
        and len(source) + count <= r.MAX_SOURCE
        and type(rows) is list
        and 1 <= len(rows) <= count,
        "plan bounds",
    )
    warnings = plan["candidate_warnings"]
    r.require(type(warnings) is int and 0 <= warnings <= 8192, "warning count")
    result = bytearray()
    last = used = 0
    prev_step = None
    for start_step_n in rows:
        r.require(
            type(start_step_n) is list
            and len(start_step_n) == 3
            and all(type(v) is int for v in start_step_n),
            "invalid run",
        )
        start, step, n = start_step_n
        r.require(
            0 <= start < len(source)
            and 1 <= n <= count - used
            and (
                (n == 1 and used + 1 == count and step == 0)
                or (n > 1 and 0 < step < len(source))
            )
            and start + (n - 1) * step < len(source),
            "run bounds",
        )
        r.require(
            prev_step is None or start - (last - 1) != prev_step, "non-maximal run"
        )
        for i in range(n):
            pos = start + i * step
            r.require(last <= pos and source[pos : pos + 1] == b"#", "wrong marker")
            left = source.rfind(b"\n", last, pos)
            r.require(
                (last == 0 or left >= last)
                and not source[left + 1 : pos].strip(b" \t"),
                "not a whole line",
            )
            end = source.find(b"\n", pos)
            text = source[pos + 1 : end if end >= 0 else len(source)].decode()
            r.require(
                text.startswith((" ", "\t"))
                and text.strip()
                and not any(ch in text for ch in '{};@"='),
                "not prose",
            )
            result.extend(source[last:pos])
            result.extend(b"//")
            last = pos + 1
        used += n
        prev_step = step
    result.extend(source[last:])
    r.require(
        used == count and r.digest(result) == plan["candidate_sha256"],
        "candidate mismatch",
    )
    return bytes(result)


def verify(compiler, scratch, source):
    r.regular(compiler)
    r.require(
        scratch.is_absolute() and scratch.is_dir() and len(source) <= r.MAX_SOURCE,
        "input or scratch",
    )
    source.decode()

    def request(buf, op, *args):
        rc, raw = r.invoke(
            [str(compiler), "editor-buffer", op, *args], buf, scratch, r.MAX_OUTPUT
        )
        r.require(rc == 0, "compiler refusal")
        return envelope(raw, buf, op)

    plan = request(source, "suggest-markers", str(MAX_PLAN))
    candidate = expand(source, plan)
    replay = request(source, "preview-markers", r.digest(source), r.digest(candidate))
    r.require(
        type(replay.get("warnings")) is int
        and replay
        == dict(
            status="valid",
            source=candidate.decode(),
            candidate_sha256=r.digest(candidate),
            warnings=plan["candidate_warnings"],
        ),
        "replay mismatch",
    )
    check = request(candidate, "check")
    rows = check.get("diagnostics")
    r.require(
        set(check) == {"status", "diagnostics"}
        and check["status"] == "valid"
        and type(rows) is list
        and len(rows) == plan["candidate_warnings"]
        and all(type(d) is dict and d.get("severity") == "warning" for d in rows),
        "candidate check",
    )
    return dict(checked=plan["count"], warnings=len(rows)), candidate


def main():
    parser = argparse.ArgumentParser(allow_abbrev=False)
    parser.add_argument("--compiler", required=True, type=Path)
    parser.add_argument("--scratch", required=True, type=Path)
    parser.add_argument("--text", action="store_true")
    args = parser.parse_args()
    try:
        status, text = verify(
            args.compiler, args.scratch, sys.stdin.buffer.read(r.MAX_SOURCE + 1)
        )
    except (ValueError, TypeError, KeyError, OSError, RecursionError, OverflowError):
        print("checked marker preview unavailable", file=sys.stderr)
        return 1
    sys.stdout.buffer.write(text if args.text else r.encode(status))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
