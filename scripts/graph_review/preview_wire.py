"""Lossless agent transport for canonical compact proof replies. No proof authority."""

import argparse
import base64
import json
from pathlib import Path
import re
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
import preview_edit
import review
from regression import require

PROFILES = dict(b="body", c="calls", i="induction", t="templates")
PROOFS = dict(p="proved", r="refuted", i="incomplete")
CONTRACTS = dict(c="compatible", b="breaking", i="inconclusive", u="unchecked")
EXTRA = ("changes", "findings", "incomplete")
PHASES = ("requires", "domain", "body", "ensures", "decrease", "dependency")
MAX_INT = (1 << 53) - 1


def decode(raw):
    require(type(raw) is bytes and 0 < len(raw) <= review.MAX_REPORT, "wire size")
    item = json.loads(raw.decode("utf-8"))
    require(review.encode(item) == raw, "noncanonical JSON")
    return item


def strings(value):
    return type(value) is list and all(type(x) is str and x for x in value)


def endpoint(value):
    if value is None:
        return
    require(
        type(value) is list
        and 2 <= len(value) <= 4
        and type(value[0]) is int
        and 0 <= value[0] <= MAX_INT
        and value[1] in (*PROOFS.values(), "blocked", "conditional"),
        "invalid obligation",
    )
    require((len(value) == 2) == (value[1] == "proved"), "invalid proof detail")
    if len(value) > 2:
        require(value[2] is None or type(value[2]) is str, "bad reason")
    if len(value) == 4:
        args = value[3]
        require(
            type(args) is list
            and all(
                type(a) is str
                or (
                    type(a) is dict
                    and set(a) == {"type", "value"}
                    and type(a["type"]) is str
                    and type(a["value"]) in (int, bool)
                )
                for a in args
            ),
            "invalid witness",
        )


def change(row):
    require(type(row) is list and len(row) == 5, "invalid change")
    kind, owner, phase, left, right = row
    require(
        (type(owner) is str and owner)
        or (strings(owner) and len(owner) == 3 and owner[0] == "instance"),
        "invalid owner",
    )
    require(
        phase in PHASES and (left is not None or right is not None), "invalid phase"
    )
    endpoint(left)
    endpoint(right)
    if left is None:
        expected = "added"
    elif right is None:
        expected = "removed"
    elif left[1] == "proved" and right[1] != "proved":
        expected = "lost"
    elif left[1] != "proved" and right[1] == "proved":
        expected = "recovered"
    else:
        expected = "moved" if left[0] != right[0] else "changed"
    require(kind == expected, "invalid proof change")
    return kind


def restore(row):
    require(
        type(row) is list and 5 <= len(row) <= 8 and row[0] == "p1", "invalid reply"
    )
    _, status, flags, unchanged, token, *extras = row
    require(
        type(flags) is str
        and len(flags) == 4
        and all(
            c in legend
            for c, legend in zip(
                flags, (PROFILES, PROOFS, PROOFS, CONTRACTS), strict=True
            )
        ),
        "bad summary",
    )
    profile = PROFILES[flags[0]]
    proofs = [PROOFS[c] for c in flags[1:3]]
    contracts = CONTRACTS[flags[3]]
    require(type(unchanged) is int and 0 <= unchanged <= MAX_INT, "bad count")
    require(
        type(token) is str and re.fullmatch(r"[a-zA-Z0-9+/]{43}", token), "bad receipt"
    )
    raw = base64.b64decode(token + "=", validate=True)
    require(base64.b64encode(raw).decode()[:-1] == token, "noncanonical digest")
    require(
        all(type(v) is list for v in extras) and (not extras or extras[-1]),
        "bad optional fields",
    )
    extra = {k: v for k, v in zip(EXTRA, extras) if v}
    counts = dict(lost=0)
    if unchanged:
        counts["unchanged"] = unchanged
    for item in extra.get("changes", []):
        kind = change(item)
        counts[kind] = counts.get(kind, 0) + 1
    findings = extra.get("findings", [])
    pending = extra.get("incomplete", [])
    require(
        strings(pending)
        and all(
            type(f) is list
            and len(f) == 3
            and type(f[0]) is str
            and f[0]
            and strings(f[1])
            and strings(f[2])
            and (f[1] or f[2])
            for f in findings
        ),
        "invalid findings",
    )
    if profile == "body":
        expected = (
            "breaking"
            if any(f[1] for f in findings)
            else "inconclusive"
            if pending or findings
            else "compatible"
        )
    else:
        require(not findings and not pending, "unexpected compatibility check")
        expected = "unchecked"
    require(
        contracts == expected
        and status
        == preview_edit.decision(proofs[1], dict(removed=0) | counts, contracts),
        "decision mismatch",
    )
    result = review.encode(
        dict(
            schema="semaprax.compact-edit-preview.v1",
            profile=profile,
            status=status,
            contracts=contracts,
            proofs=proofs,
            counts=counts,
            full="sha256:" + raw.hex(),
            **extra,
        )
    )
    require(len(result) <= review.MAX_REPORT, "response limit")
    return result


def pack(raw):
    value = decode(raw)
    require(
        type(value) is dict
        and type(value.get("proofs")) is list
        and len(value["proofs"]) == 2
        and type(value.get("counts")) is dict
        and type(value.get("full")) is str
        and re.fullmatch("sha256:[0-9a-f]{64}", value["full"]),
        "invalid compact reply",
    )

    def code(legend, item):
        require(item in legend.values(), "unknown flag")
        return next(key for key, name in legend.items() if name == item)

    flags = (
        code(PROFILES, value.get("profile"))
        + "".join(code(PROOFS, p) for p in value["proofs"])
        + code(CONTRACTS, value.get("contracts"))
    )
    token = base64.b64encode(bytes.fromhex(value["full"][7:])).decode()[:-1]
    extras = [value.get(k, []) for k in EXTRA]
    while extras and extras[-1] == []:
        extras.pop()
    row = [
        "p1",
        value.get("status"),
        flags,
        value["counts"].get("unchanged", 0),
        token,
        *extras,
    ]
    require(restore(row) == raw, "unsupported fields or inconsistent counts")
    packed = review.encode(row)
    require(len(packed) <= review.MAX_REPORT, "packed limit")
    return packed


def unpack(raw):
    return restore(decode(raw))


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("operation", choices=("pack", "unpack"))
    parser.add_argument("--max-bytes", type=int, default=review.MAX_REPORT)
    args = parser.parse_args()
    try:
        require(0 < args.max_bytes <= review.MAX_REPORT, "budget")
        raw = sys.stdin.buffer.read(review.MAX_REPORT + 1)
        result = pack(raw) if args.operation == "pack" else unpack(raw)
        require(len(result) <= args.max_bytes, "response limit")
        sys.stdout.buffer.write(result)
        return 0
    except (ValueError, TypeError, KeyError, RecursionError, OverflowError, OSError):
        print("Invalid proof transport or output limit", file=sys.stderr)
        return 2


if __name__ == "__main__":
    raise SystemExit(main())
