"""Review a structured interface in up to four bounded source partitions."""

import argparse
from pathlib import Path
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
import linked_labels as labels  # noqa: E402

linked, shared, rules = labels.linked, labels.shared, labels.rules
review, require = labels.review, labels.require
POLICY = "semaprax.linked-wide-policy.v1"
MAX_LEAVES = 64


def describe(doc, root, sink):
    sources, sinks = shared._axes(doc, root, sink, MAX_LEAVES)
    result = labels._describe(doc, root, sink, sources, sinks)
    result["schema"] = "semaprax.linked-wide-interface.v1"
    result["template"]["schema"] = POLICY
    return result


def tools():
    return labels.tools() | {
        p.name: review._file_digest(p) for p in map(Path, (__file__, labels.__file__))
    }


def analyze(checked, raw):
    doc, header = checked
    policy = review.decode(raw, labels.MAX_POLICY)
    require(
        type(policy) is dict
        and policy.get("schema") == POLICY
        and set(policy)
        == {"schema", "root", "sink", "labels", "allow", "interface", "require_visit"}
        and type(policy["require_visit"]) is bool,
        "invalid wide policy",
    )
    root, sink = policy["root"], policy["sink"]
    described = describe(doc, root, sink)
    interface = described["interface"]
    require(
        policy["interface"] == described["template"]["interface"], "interface mismatch"
    )
    sources, sinks = interface["sources"], interface["sinks"]
    rules.policy(policy["labels"], policy["allow"], len(sources), len(sinks))
    parts, routes = [], []
    visits = None
    size = 0
    for start in range(0, len(sources), rules.MAX_SOURCES):
        group = sources[start : start + rules.MAX_SOURCES]
        trace = shared._partition(doc, root, group, sinks, policy["require_visit"])
        require(trace["sources"] == group and trace["sinks"] == sinks, "selector drift")
        # Only the source marks vary. A different call tree or number of
        # observations makes the local ordinals incomparable.
        if parts:
            require(
                all(
                    trace[k] == parts[0][k] for k in ("calls", "referenced", "modules")
                ),
                "call expansion drift",
            )
        local = rules.evaluate(
            trace, policy["labels"][start : start + len(group)], policy["allow"]
        )
        if visits is None:
            visits = local["visits"]
        require(visits == local["visits"], "visit drift")
        size += len(review.encode(trace)) + len(review.encode(local["routes"]))
        require(
            size <= review.MAX_REPORT
            and len(routes) + len(local["routes"]) <= rules.MAX_ROUTES,
            "aggregate size limit",
        )
        routes.extend(
            [target, start + source, *tail] for target, source, *tail in local["routes"]
        )
        parts.append(trace)
    evaluation = dict(
        decision="deny" if any(not r[-1] for r in routes) else "no_violation",
        visits=visits,
        routes=sorted(routes),
    )
    result = dict(
        schema="semaprax.linked-wide.v1",
        authority="none",
        subject=header,
        tools=tools(),
        policy=policy,
        policy_digest=review.digest(raw),
        interface=interface,
        parts=parts,
        evaluation=evaluation,
    )
    require(len(review.encode(result)) <= review.MAX_REPORT, "receipt size limit")
    return result


def render(result, compact=False, limit=None, prior=None):
    raw = review.encode(result)
    require(len(raw) <= review.MAX_REPORT, "receipt size limit")
    if compact:
        ev = result["evaluation"]
        raw = review.encode(
            dict(
                schema="semaprax.linked-wide-compact.v1",
                authority="none",
                decision=ev["decision"],
                full_digest=review.digest(raw),
                visits=ev["visits"],
                routes=len(ev["routes"]),
                denied=[r[:-1] for r in ev["routes"] if not r[-1]],
            )
        )
    if limit is None:
        limit = review.MAX_REPORT
    require(
        type(limit) is int and 0 < limit <= review.MAX_REPORT and len(raw) <= limit,
        "byte budget",
    )
    require(prior is None or raw == prior, "replay mismatch")
    return raw


def run(args):
    def checked():
        return linked.checked(
            args.adapter, args.source, args.scratch, structured=True, interfaces=True
        )

    initial = tools()
    subject = checked()
    if args.describe is not None:
        require(
            not args.compact
            and not args.verify
            and (args.argument is None) == (args.index is None),
            "invalid description options",
        )
        sink = (
            dict(kind="return")
            if args.argument is None
            else dict(kind="argument", function=args.argument, index=args.index)
        )
        data = render(describe(subject[0], args.describe, sink), limit=args.max_bytes)
        code = 0
    else:
        require(
            args.argument is None and args.index is None and args.policy.is_absolute(),
            "expected absolute policy without selectors",
        )
        require(
            not args.verify or args.verify.is_absolute(), "absolute receipt required"
        )
        prior = review.read(args.verify, review.MAX_REPORT) if args.verify else None
        raw = review.read(args.policy, labels.MAX_POLICY)
        result = analyze(subject, raw)
        data = render(result, args.compact, args.max_bytes, prior)
        code = int(result["evaluation"]["decision"] == "deny")
        require(result["tools"] == initial, "tool drift")
    require(subject[1] == checked()[1] and initial == tools(), "subject or tool drift")
    if args.policy:
        require(raw == review.read(args.policy, labels.MAX_POLICY), "policy drift")
        require(
            not args.verify or prior == review.read(args.verify, review.MAX_REPORT),
            "receipt drift",
        )
    return data, code


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("adapter", "source", "scratch", "verify"):
        parser.add_argument(
            "--" + name, type=Path, required=name != "verify", action=linked.Once
        )
    group = parser.add_mutually_exclusive_group(required=True)
    group.add_argument("--describe", metavar="ROOT", action=linked.Once)
    group.add_argument("--policy", type=Path, action=linked.Once)
    parser.add_argument("--argument", action=linked.Once)
    parser.add_argument("--index", type=int, action=linked.Once)
    parser.add_argument("--max-bytes", type=int, action=linked.Once)
    parser.add_argument("--compact", action="store_true")
    try:
        data, code = run(parser.parse_args(argv))
    except (
        ValueError,
        TypeError,
        KeyError,
        IndexError,
        RecursionError,
        OSError,
        subprocess.SubprocessError,
    ) as error:
        print(f"wide label review refused: {error}", file=sys.stderr)
        return 2
    sys.stdout.buffer.write(data)
    return code


if __name__ == "__main__":
    sys.exit(main())
