"""Compare fresh wide linked flow policies with global source indices."""

import argparse
from pathlib import Path
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
import linked_wide as wide

review, require, rules = wide.review, wide.require, wide.rules


def tools():
    return wide.tools() | {
        Path(__file__).name: review._file_digest(Path(__file__).resolve())
    }


def partition(side, start):
    ev, policy = side["evaluation"], side["policy"]
    end = start + rules.MAX_SOURCES
    routes = [
        [sink, source - start, *tail]
        for sink, source, *tail in ev["routes"]
        if start <= source < end
    ]
    return (
        dict(
            decision="deny" if any(not r[-1] for r in routes) else "no_violation",
            visits=ev["visits"],
            routes=routes,
        ),
        policy["labels"][start:end],
        policy["allow"],
    )


def compare(before, after, *, deny_widening=False, deny_increase=False):
    require(
        review.encode(before["interface"]) == review.encode(after["interface"]),
        "incompatible interfaces",
    )
    require(
        before["subject"]["tools"] == after["subject"]["tools"]
        and before["tools"] == after["tools"],
        "tool drift",
    )
    changes, widened, visits = [], [], []
    for start in range(0, len(before["interface"]["sources"]), rules.MAX_SOURCES):
        left, old, old_allow = partition(before, start)
        right, new, new_allow = partition(after, start)
        part = rules.delta(left, right, old, old_allow, new, new_allow)
        changes.extend(
            [sink, source + start, *tail] for sink, source, *tail in part["changes"]
        )
        # Sink allowances and visit counts are shared by all source partitions.
        if start == 0:
            visits = part["visits"]
        for kind, index, mode, label in part["widened"]:
            if kind == "classification_dropped":
                widened.append([kind, index + start, mode, label])
            elif start == 0:
                widened.append([kind, index, mode, label])
    if before["policy"]["require_visit"] and not after["policy"]["require_visit"]:
        widened.append(["visit_requirement_dropped", None, None, None])
    require(
        len(changes) + len(widened) + len(visits) <= rules.MAX_ROUTES, "delta limit"
    )
    changes.sort()
    diff = rules.bounded(
        dict(
            changes=changes,
            widened=widened,
            visits=visits,
            newly_forbidden=[
                i
                for i, row in enumerate(changes)
                if row[6] is not False and row[7] is False
            ],
        )
    )
    reasons = []
    if after["evaluation"]["decision"] == "deny":
        reasons.append("forbidden")
    if deny_widening and widened:
        reasons.append("widened")
    if deny_increase and any(row[5] > row[4] for row in changes):
        reasons.append("increased")
    return dict(
        schema="semaprax.linked-wide-delta.v1",
        authority="none",
        tools=tools(),
        decision="deny" if reasons else "no_violation",
        reasons=reasons,
        deny_widening=deny_widening,
        deny_increase=deny_increase,
        before=before,
        after=after,
        delta=diff,
    )


def render(result, compact=False, limit=None, prior=None):
    raw = review.encode(result)
    require(len(raw) <= review.MAX_REPORT, "receipt size limit")
    require(prior is None or raw == prior, "replay mismatch")
    if compact:
        raw = review.encode(
            dict(
                schema="semaprax.linked-wide-delta-compact.v1",
                authority="none",
                decision=result["decision"],
                full_digest=review.digest(raw),
                rows=[wide.labels.compact_row(result)],
            )
        )
    if limit is None:
        limit = review.MAX_REPORT
    require(
        type(limit) is int and 0 < limit <= review.MAX_REPORT and len(raw) <= limit,
        "byte budget",
    )
    return raw


def run(args):
    initial = tools()

    def subject(source):
        return wide.linked.checked(
            args.adapter, source, args.scratch, structured=True, interfaces=True
        )

    def inputs():
        paths = (args.before_policy, args.policy)
        require(all(p.is_absolute() for p in paths), "absolute policies required")
        require(
            not args.verify or args.verify.is_absolute(), "absolute receipt required"
        )
        return (
            [review.read(p, wide.labels.MAX_POLICY) for p in paths],
            review.read(args.verify, review.MAX_REPORT) if args.verify else None,
        )

    policies, prior = inputs()
    sources = (args.before, args.source)
    sides = [
        wide.analyze(subject(path), raw)
        for path, raw in zip(sources, policies, strict=True)
    ]
    result = compare(
        *sides, deny_widening=args.deny_widening, deny_increase=args.deny_increase
    )
    wire = render(result, args.compact, args.max_bytes, prior)
    for path, side in zip(sources, sides, strict=True):
        require(subject(path)[1] == side["subject"], "subject drift")
    require(
        tools() == initial == result["tools"]
        and initial.items() >= sides[0]["tools"].items(),
        "tool drift",
    )
    require(inputs() == (policies, prior), "policy or receipt drift")
    return wire, int(result["decision"] == "deny")


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in (
        "adapter",
        "scratch",
        "source",
        "policy",
        "before",
        "before-policy",
        "verify",
    ):
        parser.add_argument(
            "--" + name, type=Path, required=name != "verify", action=wide.linked.Once
        )
    for name in ("compact", "deny-widening", "deny-increase"):
        parser.add_argument("--" + name, action="store_true")
    parser.add_argument("--max-bytes", type=int, action=wide.linked.Once)
    try:
        wire, code = run(parser.parse_args(argv))
    except (
        ValueError,
        TypeError,
        KeyError,
        IndexError,
        RecursionError,
        OSError,
        subprocess.SubprocessError,
    ) as error:
        print(f"wide comparison refused: {error}", file=sys.stderr)
        return 2
    sys.stdout.buffer.write(wire)
    return code


if __name__ == "__main__":
    raise SystemExit(main())
