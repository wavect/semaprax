"""Review explicit multi-label policies on fresh structured interfaces."""

import argparse
from pathlib import Path
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
import linked_review as linked  # noqa: E402
import linked_rules as rules  # noqa: E402
import linked_sweep as shared  # noqa: E402

review = linked.review
require = linked.require
POLICY = "semaprax.linked-label-policy.v1"
BATCH = "semaprax.linked-label-batch-policy.v1"
MAX_POLICY = 128 * 1024


def tools():
    return {
        p.name: review._file_digest(p)
        for p in map(
            Path, (__file__, rules.__file__, shared.__file__, shared.matrix.__file__)
        )
    }


def describe(doc, root, sink):
    sources, sinks = shared.axes(doc, root, sink)
    return _describe(doc, root, sink, sources, sinks)


def _describe(doc, root, sink, sources, sinks):
    functions = [root]
    if sink["kind"] == "argument" and sink["function"] != root:
        functions.append(sink["function"])
    analysis = linked.structures.Analysis(doc)
    signatures = {}
    declarations = {}

    def visit(typ):
        if type(typ) is str:
            require(
                typ in ("i64", "i32", "bool", "usize", "char", "u8"),
                "invalid exact scalar",
            )
            return
        require(type(typ) is dict and set(typ) == {"nominal"}, "unsupported signature")
        name = typ["nominal"]
        if name in declarations:
            return
        row = doc["declarations"][name]
        declarations[name] = row
        shape = doc["types"][name]
        if shape["kind"] == "record":
            groups = [(row["fields"], shape["fields"])]
        else:
            require(
                sorted(c[0] for c in row["cases"]) == sorted(shape["cases"]),
                "case inventory drift",
            )
            groups = [
                (fields, shape["cases"][case]) for case, _, fields in row["cases"]
            ]
        for fields, expected in groups:
            require([f[0] for f in fields] == expected, "field inventory drift")
            for field, _, child in fields:
                require(
                    category(child)
                    == shape.get("field_types", {}).get(field, "scalar"),
                    "field type drift",
                )
                visit(child)

    def category(typ):
        return typ["nominal"] if type(typ) is dict else "scalar"

    for name in functions:
        fn = analysis.function(name)
        sig = fn["signature"]
        signatures[name] = dict(module=analysis.modules.get(name), signature=sig)
        require(
            len(sig["parameters"]) == len(fn["param_types"]),
            "parameter inventory drift",
        )
        for (_, typ), expected in zip(
            sig["parameters"], fn["param_types"], strict=True
        ):
            require(category(typ) == expected, "parameter type drift")
            visit(typ)
        require(category(sig["return"]) == fn["result"], "return type drift")
        visit(sig["return"])
    interface = dict(
        root=root,
        sink=sink,
        functions=signatures,
        types=declarations,
        sources=sources,
        sinks=sinks,
    )
    raw = review.encode(interface)
    require(len(raw) <= review.MAX_REPORT, "interface size limit")
    # Null entries force a deliberate classification for each leaf.
    template = dict(
        schema=POLICY,
        root=root,
        sink=sink,
        interface=review.digest(raw),
        labels=[None] * len(sources),
        allow=[None] * len(sinks),
        require_visit=True,
    )
    return dict(
        schema="semaprax.linked-interface.v1",
        authority="none",
        interface=interface,
        template=template,
    )


def analyze(checked, raw):
    doc, header = checked
    policy = review.decode(raw, MAX_POLICY)
    require(
        type(policy) is dict
        and set(policy)
        == {"schema", "root", "sink", "labels", "allow", "interface", "require_visit"}
        and policy["schema"] == POLICY
        and type(policy["require_visit"]) is bool,
        "invalid label policy",
    )
    root, sink = policy["root"], policy["sink"]
    described = describe(doc, root, sink)
    interface = described["interface"]
    require(
        policy["interface"] == described["template"]["interface"], "interface mismatch"
    )
    rules.policy(
        policy["labels"],
        policy["allow"],
        len(interface["sources"]),
        len(interface["sinks"]),
    )
    trace = shared.sweep(doc, root, sink, policy["require_visit"])
    require(
        all(trace[k] == interface[k] for k in ("sources", "sinks")), "selector drift"
    )
    result = rules.evaluate(trace, policy["labels"], policy["allow"])
    return dict(
        subject=header,
        policy=policy,
        policy_digest=review.digest(raw),
        interface=interface,
        trace=trace,
        evaluation=result,
    )


def report(after, before=None, *, deny_widening=False, deny_increase=False):
    require(
        not (deny_widening or deny_increase) or before is not None, "missing baseline"
    )
    reasons = []
    if after["evaluation"]["decision"] == "deny":
        reasons.append("forbidden")
    diff = None
    if before is not None:
        require(
            review.encode(before["interface"]) == review.encode(after["interface"]),
            "incompatible interfaces",
        )
        require(before["subject"]["tools"] == after["subject"]["tools"], "tool drift")
        old, new = before["policy"], after["policy"]
        diff = rules.delta(
            before["evaluation"],
            after["evaluation"],
            old["labels"],
            old["allow"],
            new["labels"],
            new["allow"],
        )
        if old["require_visit"] and not new["require_visit"]:
            diff["widened"].append(["visit_requirement_dropped", None, None, None])
        if deny_widening and diff["widened"]:
            reasons.append("widened")
        if deny_increase and any(row[5] > row[4] for row in diff["changes"]):
            reasons.append("increased")
    return dict(
        schema="semaprax.linked-labels.v1",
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


def analyze_input(checked, raw):
    packet = review.decode(raw, MAX_POLICY)
    if type(packet) is not dict or packet.get("schema") != BATCH:
        return analyze(checked, raw)
    require(
        set(packet) == {"schema", "policies"}
        and type(packet["policies"]) is list
        and 0 < len(packet["policies"]) <= linked.MAX_QUESTIONS,
        "invalid label batch",
    )
    items = []
    size = work = 0
    for policy in packet["policies"]:
        item = analyze(checked, review.encode(policy))
        trace = item["trace"]
        work += trace["work"] + trace["steps"] + trace["shape_work"]
        require(work <= linked.MAX_BATCH_WORK, "aggregate work limit")
        size += len(review.encode(item))
        require(size <= review.MAX_REPORT, "aggregate size limit")
        items.append(item)
    return dict(policy_digest=review.digest(raw), items=items)


def compare(after, before=None, *, deny_widening=False, deny_increase=False):
    flags = dict(deny_widening=deny_widening, deny_increase=deny_increase)
    batch = "items" in after
    require(before is None or ("items" in before) == batch, "incompatible policy forms")
    if not batch:
        return report(after, before, **flags)
    baseline = before["items"] if before else [None] * len(after["items"])
    require(len(baseline) == len(after["items"]), "batch cardinality changed")
    rows = [
        report(new, old, **flags)
        for new, old in zip(after["items"], baseline, strict=True)
    ]
    return dict(
        schema="semaprax.linked-label-batch.v1",
        authority="none",
        policy_digest=after["policy_digest"],
        before_policy_digest=before["policy_digest"] if before else None,
        decision="deny"
        if any(r["decision"] == "deny" for r in rows)
        else "no_violation",
        rows=rows,
    )


def compact_row(row):
    def summary(side):
        ev = side["evaluation"]
        return [
            ev["visits"],
            len(ev["routes"]),
            [r[:-1] for r in ev["routes"] if not r[-1]],
        ]

    return [
        row["reasons"],
        summary(row["after"]),
        summary(row["before"]) if row["before"] else None,
        row["delta"],
    ]


def render(result, compact=False, limit=None, prior=None):
    raw = review.encode(result)
    require(len(raw) <= review.MAX_REPORT, "receipt size limit")
    if compact:
        rows = result["rows"] if "rows" in result else [result]
        raw = review.encode(
            dict(
                schema="semaprax.linked-labels-compact.v1",
                authority="none",
                decision=result["decision"],
                full_digest=review.digest(raw),
                rows=[compact_row(row) for row in rows],
            )
        )
        require(len(raw) <= review.MAX_REPORT, "compact size limit")
    if limit is not None:
        require(
            type(limit) is int and 0 < limit <= review.MAX_REPORT and len(raw) <= limit,
            "byte budget",
        )
    if prior is not None:
        require(raw == prior, "replay mismatch")
    return raw


def run(args):
    initial = tools()
    sources = {}
    policies = {}

    def checked(path):
        return linked.checked(
            args.adapter, path, args.scratch, structured=True, interfaces=True
        )

    def side(path, policy):
        require(policy.is_absolute(), "absolute policy required")
        if policy not in policies:
            policies[policy] = review.read(policy, MAX_POLICY)
        if path not in sources:
            sources[path] = checked(path)
        return analyze_input(sources[path], policies[policy])

    if args.describe is not None:
        require(
            not (
                args.before
                or args.before_policy
                or args.deny_widening
                or args.deny_increase
                or args.compact
                or args.verify
                or args.max_bytes is not None
            ),
            "invalid describe option",
        )
        require(
            (args.argument is None) == (args.index is None),
            "supply both argument and index",
        )
        sink = (
            dict(kind="return")
            if args.argument is None
            else dict(kind="argument", function=args.argument, index=args.index)
        )
        data = review.encode(describe(checked(args.source)[0], args.describe, sink))
        require(
            len(data) <= review.MAX_REPORT and initial == tools(),
            "description size limit or tool drift",
        )
        return data, 0
    require(
        args.argument is None and args.index is None, "selectors belong in the policy"
    )
    require(
        args.before
        or not (args.before_policy or args.deny_widening or args.deny_increase),
        "missing baseline",
    )
    prior = None
    if args.verify:
        require(args.verify.is_absolute(), "absolute receipt required")
        prior = review.read(args.verify, review.MAX_REPORT)
    after = side(args.source, args.policy)
    before = (
        side(args.before, args.before_policy or args.policy) if args.before else None
    )
    result = compare(
        after,
        before,
        deny_widening=args.deny_widening,
        deny_increase=args.deny_increase,
    )
    data = render(result, args.compact, args.max_bytes, prior)
    # A project's manifest alone cannot establish that its imports stayed put.
    for path, (_, header) in sources.items():
        require(header == checked(path)[1], "input drift")
    for path, raw in policies.items():
        require(raw == review.read(path, MAX_POLICY), "policy drift")
    require(
        initial == tools()
        and all(
            row["tools"] == initial
            for row in (result["rows"] if "rows" in result else [result])
        ),
        "label tool drift",
    )
    return data, int(result["decision"] == "deny")


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("adapter", "source", "scratch", "before", "before-policy", "verify"):
        parser.add_argument(
            "--" + name,
            type=Path,
            required=name in ("adapter", "source", "scratch"),
            action=linked.Once,
        )
    group = parser.add_mutually_exclusive_group(required=True)
    group.add_argument("--describe", metavar="ROOT", action=linked.Once)
    group.add_argument("--policy", type=Path, action=linked.Once)
    parser.add_argument("--argument", metavar="FUNCTION", action=linked.Once)
    parser.add_argument("--index", type=int, action=linked.Once)
    parser.add_argument("--max-bytes", type=int, action=linked.Once)
    parser.add_argument("--compact", action="store_true")
    parser.add_argument("--deny-widening", action="store_true")
    parser.add_argument("--deny-increase", action="store_true")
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
        print(f"linked label review refused: {error}", file=sys.stderr)
        return 2
    sys.stdout.buffer.write(data)
    return code


if __name__ == "__main__":
    sys.exit(main())
