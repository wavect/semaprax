"""Review complete filesystem flow inventories against explicit exception limits."""

import argparse
from pathlib import Path
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
import fs_egress_policy as policy  # noqa: E402
import fs_flow as flow  # noqa: E402
import impact  # noqa: E402
import regression  # noqa: E402
import review  # noqa: E402

require = flow.require
LIMITS = dict(
    source=review.MAX_SOURCE,
    selection=impact.MAX_INVENTORY,
    policy=impact.MAX_INVENTORY,
)


def pins(compiler):
    modules = (flow, policy, flow.cap, impact, impact.policy, regression, review)
    files = [Path(m.__file__).resolve() for m in modules] + [Path(__file__).resolve()]
    return dict(
        compiler=regression.file_digest(compiler),
        python=regression.file_digest(Path(sys.executable)),
        files={p.name: regression.file_digest(p) for p in files},
    )


def inputs(paths):
    require(
        set(paths) == set(LIMITS) and all(p.is_absolute() for p in paths.values()),
        "expected absolute source, selection and policy paths",
    )
    return {key: review.read(paths[key], limit) for key, limit in LIMITS.items()}


def evaluate(raw, graph, binary, root):
    # Rebuild the complete inventory from fresh compiler facts. A saved report
    # or the caller's choice of source labels cannot certify coverage.
    complete = flow.inspect(
        graph, raw["source"], binary, raw["selection"], deny_flow=root
    )
    report = complete["report"]
    result = policy.evaluate(report, raw["policy"])
    return dict(flow=report, policy=review.digest(raw["policy"]), evaluation=result)


def totals(side):
    result = side["evaluation"]
    rows = result["routes"]
    return dict(
        findings=len(side["flow"]["findings"]),
        routes=len(rows),
        denied=sum(r["excess"] > 0 for r in rows),
        excess=sum(r["excess"] for r in rows),
        unused=len(result["unused_rules"]),
    )


def assemble(root, sides, tools, deny_widening):
    after = sides["after"]["evaluation"]
    changes = (
        policy.compare(sides["before"]["evaluation"], after)
        if "before" in sides
        else []
    )
    widened = sum("widened" in c["changes"] for c in changes)
    reasons = []
    if after["decision"] == "deny":
        reasons.append("excess")
    if deny_widening and widened:
        reasons.append("widened")
    return dict(
        schema="semaprax.fs-egress.v1",
        authority="none",
        function=root,
        decision="deny" if reasons else "no_violation",
        reasons=reasons,
        deny_widening=deny_widening,
        widened=widened,
        tools=tools,
        totals={label: totals(side) for label, side in sides.items()},
        sides=sides,
        changes=changes,
    )


def generate(compiler, scratch, root, after, before=None, deny_widening=False):
    require(
        compiler.is_absolute() and scratch.is_absolute() and scratch.is_dir(),
        "absolute compiler and private scratch required",
    )
    require(root and len(root.encode()) <= 4096, "invalid root")
    require(
        type(deny_widening) is bool and (not deny_widening or before is not None),
        "widening needs a baseline",
    )
    paths = {"after": after} if before is None else {"before": before, "after": after}
    data = {label: inputs(files) for label, files in paths.items()}
    selection_maps = []
    for raw in data.values():
        selected = flow.parse_inventory(raw["selection"])
        selection_maps.append((selected["sources"], selected["sinks"]))
        require(
            selected["source"] == review.digest(raw["source"])
            and selected["function"] == root,
            "source or policy root mismatch",
        )
    if before is not None and data["before"]["source"] == data["after"]["source"]:
        require(
            selection_maps[0] == selection_maps[1],
            "reassigned labels on unchanged source",
        )
    tools = pins(compiler)
    sides = {}
    previous_source = None
    for label, raw in data.items():
        # A policy-only change shares fresh graph bytes for the same source.
        if raw["source"] != previous_source:
            graph, binary = flow.snapshot(compiler, raw["source"], scratch)
            require(binary == tools["compiler"], "compiler drift")
            previous_source = raw["source"]
        sides[label] = evaluate(raw, graph, binary, root)
    report = assemble(root, sides, tools, deny_widening)
    require(
        all(inputs(files) == data[label] for label, files in paths.items())
        and pins(compiler) == tools,
        "input or tool drift",
    )
    return report


def prioritized(report):
    """One row per route, with indexes into the full finding arrays."""

    def key(row):
        return tuple(row[k] for k in policy.KEYS)

    current = {key(r): r for r in report["sides"]["after"]["evaluation"]["routes"]}
    previous = {}
    if "before" in report["sides"]:
        previous = {
            key(r): r for r in report["sides"]["before"]["evaluation"]["routes"]
        }
    changes = {key(c): c["changes"] for c in report["changes"]}

    def rank(k):
        breach = current.get(k, {}).get("excess", 0) > 0
        widened = "widened" in changes.get(k, [])
        return (not breach, not widened, k not in changes, policy.ordering(k))

    for k in sorted(current.keys() | previous.keys(), key=rank):

        def counts(rows):
            r = rows.get(k)
            return [r["count"], r["limit"], r["first"]] if r else None

        row = dict(zip(policy.KEYS, k, strict=True), after=counts(current))
        if "before" in report["sides"]:
            row.update(before=counts(previous), changes=changes.get(k, []))
        yield row


def render(report, limit=None, prior=None):
    wire = review.encode(report)
    require(
        len(wire) <= review.MAX_REPORT and (prior is None or prior == wire),
        "oversized or stale egress receipt",
    )
    if limit is None:
        return wire
    require(
        type(limit) is int and 1 <= limit <= review.MAX_REPORT, "invalid output limit"
    )
    rows = list(prioritized(report))
    brief = dict(
        schema="semaprax.fs-egress-brief.v1",
        evidence=review.digest(wire),
        **{
            k: report[k]
            for k in (
                "function",
                "authority",
                "decision",
                "reasons",
                "totals",
                "widened",
                "deny_widening",
            )
        },
        omitted=len(rows),
        routes=[],
    )
    header = review.encode(brief)
    require(len(header) <= limit, "budget cannot hold decision")
    # Account for commas and the shrinking decimal omitted count. Avoid
    # re-encoding the entire prefix for every route.
    size = len(header)
    for row in rows:
        n = brief["omitted"]
        size += (
            len(review.encode(row))
            - 1
            + bool(brief["routes"])
            + len(str(n - 1))
            - len(str(n))
        )
        if size > limit:
            break
        brief["routes"].append(row)
        brief["omitted"] -= 1
    out = review.encode(brief)
    require(len(out) <= limit, "brief overflow")
    return out


class Once(argparse.Action):
    def __call__(self, parser, namespace, values, option_string=None):
        if getattr(self, "seen", False):
            parser.error(f"repeated option {option_string}")
        self.seen = True
        setattr(namespace, self.dest, True if self.nargs == 0 else values)


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for key in (
        "compiler",
        "scratch",
        "source",
        "selection",
        "policy",
        "verify",
        "before",
        "before-selection",
        "before-policy",
    ):
        parser.add_argument(
            "--" + key,
            type=Path,
            required=key in ("compiler", "scratch", *LIMITS),
            action=Once,
        )
    parser.add_argument("--function", required=True, action=Once)
    parser.add_argument("--max-bytes", type=int, action=Once)
    parser.add_argument("--deny-widening", action=Once, nargs=0, default=False)
    args = parser.parse_args(argv)
    try:
        prior = None
        if args.verify is not None:
            require(args.verify.is_absolute(), "absolute receipt path required")
            prior = review.read(args.verify, review.MAX_REPORT)
        old = dict(
            source=args.before,
            selection=args.before_selection,
            policy=args.before_policy,
        )
        require(not any(old.values()) or all(old.values()), "incomplete baseline")
        report = generate(
            args.compiler,
            args.scratch,
            args.function,
            {key: getattr(args, key) for key in LIMITS},
            old if args.before is not None else None,
            args.deny_widening,
        )
        out = render(report, args.max_bytes, prior)
        if prior is not None:
            require(
                review.read(args.verify, review.MAX_REPORT) == prior, "receipt drift"
            )
        sys.stdout.buffer.write(out)
        return 3 if report["decision"] == "deny" else 0
    except (
        ValueError,
        KeyError,
        TypeError,
        AttributeError,
        OSError,
        RecursionError,
        subprocess.TimeoutExpired,
    ) as exc:
        print(f"egress review refused: {exc}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    raise SystemExit(main())
