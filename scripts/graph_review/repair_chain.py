"""Follow individual diagnostics across standalone UTF-8 editor revisions."""

import argparse
from collections import defaultdict, deque
from pathlib import Path
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
import repair_check as rc
import review
from regression import require, file_digest

MAX_INPUTS = 16
CODES = {"SPX-P001", "SPX-P003", "SPX-P106", "SPX-T215", "SPX-T232", "SPX-T250"}


def common_edges(before, after):
    """Bytes outside *every* shortest single replacement, including ties."""
    if before == after:
        return len(before), 0
    a, b = before.decode(), after.decode()
    n = min(len(a), len(b))
    left = right = 0
    while left < n and a[left] == b[left]:
        left += 1
    while right < n and a[-1 - right] == b[-1 - right]:
        right += 1
    # In "aa" -> "a" either a could have gone. The intersection of all
    # maximal prefix/suffix alignments preserves neither occurrence.
    retained = min(n, left + right)
    prefix, suffix = retained - right, retained - left
    return len(a[:prefix].encode()), len(a[len(a) - suffix :].encode())


def rebase(start, end, size, delta, edges):
    left, right = edges
    if left == size and delta == 0:
        return start, end
    # Empty diagnostics on an edit boundary have no stable side.
    if end <= left and start < left:
        return start, end
    if start >= size - right and end > size - right:
        return start + delta, end + delta
    return None


def key(row, span):
    return row["code"], row["severity"], row["message"], *span


def observe(previous, current, edges, next_id):
    """Match equal observations FIFO, consuming each prior occurrence once."""
    before, old = previous
    source, projection = current
    pending = defaultdict(deque)
    touched, new, active = [], [], []
    for identity, row in old:
        span = rebase(
            row["start"], row["end"], len(before), len(source) - len(before), edges
        )
        if span is None:
            touched.append(identity)
        else:
            pending[key(row, span)].append(identity)
    rows = projection["diagnostics"]
    require(len(rows) <= 8192, "diagnostic count")
    for row in rows:
        require(
            all(type(row[k]) is str for k in ("code", "message"))
            and 0 < len(row["code"]) <= 128,
            "diagnostic fields",
        )
        span = row["start"], row["end"]
        prior = pending.get(key(row, span))
        if prior:
            identity = prior.popleft()
        else:
            identity = next_id
            next_id += 1
            new.append([identity, row["code"], row["severity"], *span])
        active.append((identity, row))
    absent = sorted(i for queue in pending.values() for i in queue)
    return (
        {
            "source": review.digest(source),
            "check": review.digest(review.encode(projection)),
            "status": projection["status"],
            "edges": edges,
            "new": new,
            "touched": touched,
            "absent": absent,
            "remaining": len(active),
        },
        (source, active),
        next_id,
    )


def rebuild(source, edits):
    require(type(edits) is list and 1 <= len(edits) <= 128, "edit count")
    candidate = bytearray()
    last = -1
    for edit in edits:
        require(type(edit) is list and len(edit) == 4, "edit shape")
        start, end, text, code = edit
        require(
            type(start) is int
            and type(end) is int
            and last < start <= end <= len(source)
            and rc.boundary(source, start)
            and rc.boundary(source, end)
            and type(text) is str
            and code in CODES,
            "incompatible edit",
        )
        replacement = text.encode()
        require(source[start:end] != replacement, "unchanged edit")
        candidate.extend(source[max(last, 0) : start])
        require(len(candidate) + len(replacement) <= rc.LIMIT, "candidate limit")
        candidate.extend(replacement)
        last = end
    candidate.extend(source[last:])
    require(len(candidate) <= rc.LIMIT, "candidate limit")
    return bytes(candidate)


def count(value, expected):
    return type(value) is int and value == expected


def suggestion(compiler, source, check):
    proposal = rc.invoke(compiler, source, "suggest", "65536")
    status = check["status"]
    require(proposal["status"] == status, "unexpected suggestion status")
    outcome, edits = proposal["outcome"], proposal["edits"]
    fields = {"status", "outcome", "edits"}
    if outcome == "checked":
        fields.update(("candidate_sha256", "rounds", "candidate_warnings"))
    elif outcome == "unchanged":
        fields.add("warnings")
    require(set(proposal) == fields, "unexpected suggestion fields")
    if outcome != "checked":
        require(edits == [], "partial edits")
        if status == "valid":
            require(
                outcome == "unchanged"
                and count(proposal["warnings"], len(check["diagnostics"])),
                "unexpected valid outcome",
            )
        else:
            require(
                outcome in ("limit", "unsupported", "unrepresentable"),
                "unexpected refusal",
            )
        return proposal, None

    require(
        status == "rejected"
        and type(proposal["rounds"]) is int
        and 1 <= proposal["rounds"] <= 12,
        "invalid rounds",
    )
    candidate = rebuild(source, edits)
    digest = review.digest(candidate)
    require(
        source != candidate and proposal["candidate_sha256"] == digest,
        "candidate mismatch",
    )
    preview = rc.invoke(compiler, source, "preview", review.digest(source), digest)
    require(
        set(preview) == {"status", "candidate_sha256", "source", "warnings"}
        and preview["status"] == "valid"
        and preview["candidate_sha256"] == digest
        and type(preview["source"]) is str
        and preview["source"].encode() == candidate,
        "preview mismatch",
    )
    final = rc.check(compiler, candidate)
    warnings = len(final["diagnostics"])
    require(
        final["status"] == "valid"
        and count(preview["warnings"], warnings)
        and count(proposal["candidate_warnings"], warnings),
        "candidate recheck",
    )
    return proposal, (candidate, final)


def run(compiler, paths, suggest=False):
    require(1 <= len(paths) <= MAX_INPUTS, "buffer count")
    tools = tuple(
        Path(p).resolve()
        for p in (__file__, rc.__file__, rc.regression.__file__, review.__file__)
    )
    pins = {p.name: file_digest(p) for p in tools}
    executable = file_digest(compiler)
    buffers = [review.read(path, rc.LIMIT) for path in paths]
    steps = []
    previous, next_id = (b"", []), 1
    for source in buffers:
        checked = rc.check(compiler, source)
        edges = common_edges(previous[0], source)
        step, previous, next_id = observe(previous, (source, checked), edges, next_id)
        steps.append(step)
    result = {
        "schema": "semaprax.repair-chain.v1",
        "authority": "none",
        "compiler": executable,
        "tools": pins,
        "steps": steps,
    }
    if suggest:
        proposal, candidate = suggestion(compiler, source, checked)
        result["suggestion"] = proposal
        if candidate is not None:
            edges = common_edges(source, candidate[0])
            result["preview"], _, _ = observe(previous, candidate, edges, next_id)

    require(
        all(review.read(p, rc.LIMIT) == b for p, b in zip(paths, buffers, strict=True))
        and file_digest(compiler) == executable
        and all(file_digest(p) == pins[p.name] for p in tools),
        "input drift",
    )
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--compiler", type=Path, required=True)
    parser.add_argument(
        "--suggest",
        action="store_true",
        help="check a suggested candidate for the last snapshot",
    )
    parser.add_argument("--verify", type=Path)
    parser.add_argument("buffers", type=Path, nargs="+")
    args = parser.parse_args()
    try:
        prior = review.read(args.verify, rc.OUTPUT) if args.verify else None
        result = run(args.compiler, args.buffers, args.suggest)
        wire = review.encode(result)
        require(len(wire) <= rc.OUTPUT, "report limit")
        require(
            prior is None or prior == wire == review.read(args.verify, rc.OUTPUT),
            "stale evidence",
        )
        sys.stdout.buffer.write(wire)
        return 0 if result["steps"][-1]["status"] == "valid" else 3
    except (
        OSError,
        ValueError,
        TypeError,
        KeyError,
        IndexError,
        AttributeError,
        RecursionError,
        OverflowError,
        subprocess.SubprocessError,
    ) as exc:
        print("repair history refused:", exc, file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())
