"""Check arithmetic contract refinement and actual returns for one stable declaration."""

import argparse
from pathlib import Path
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import body_replay  # noqa: E402
import prove_body  # noqa: E402
import refinement_replay  # noqa: E402
import regression  # noqa: E402
import review  # noqa: E402

sys.path.insert(0, str(HERE.parent / "verification_audit"))
import boundary_delta  # noqa: E402
import pairs  # noqa: E402

require = regression.require
SIDES = ("before", "after")
NAMES = (
    "lost_input",
    "gained_input",
    "added_result",
    "removed_result",
    "before_ambiguous",
    "after_ambiguous",
    "changed_return",
    "shared_input",
)
EXIT = {"compatible": 0, "breaking": 3, "refuted": 3, "incomplete": 4}


def pins(compiler):
    # Load the optional solver through the existing bundled-library check.
    proof = prove_body.tool_ids()
    import refinement_queries
    import refinement_terms

    tools = boundary_delta.pins(compiler)
    tools["proof"] = proof
    for module in (
        refinement_replay,
        refinement_replay.call_eval,
        refinement_terms,
        refinement_queries,
    ):
        tools[module.__name__] = regression.file_digest(Path(module.__file__).resolve())
    tools["refinement"] = regression.file_digest(Path(__file__).resolve())
    return tools


def proof(compiler, source, info, node):
    import body_proof

    row = body_proof.prove(node)
    obligations = row["obligations"]
    expected = [("requires", i) for i in range(len(node["requires_graph"]))]
    expected += [("domain", 0), ("body", 0)]
    expected += [("ensures", i) for i in range(len(node["ensures_graph"]))]
    require(
        row["id"] == node["id"]
        and [(o["phase"], o["index"]) for o in obligations] == expected,
        "incomplete body obligation inventory",
    )
    for item in obligations:
        if item["status"] == "refuted":
            item["replay"] = body_replay.replay(
                compiler, source, info["revision"], info["compiler"], node, item
            )
    if row["status"] == "proved":
        require(
            node["ensures_graph"] and all(o["status"] == "proved" for o in obligations),
            "inconsistent body verdict",
        )
    return row


def signature(node):
    require(
        node.get("persistent") is True and not node["effects"],
        "expected a persistent pure target",
    )
    require(
        all(p["ownership_mode"] == "value" for p in [*node["params"], node["result"]]),
        "expected by-value parameters and result",
    )
    return dict(
        parameters=[p["type_id"] for p in node["params"]], result=node["return_type_id"]
    )


def validate_observation(actual, expected, root):
    if expected["admitted"]:
        require(
            actual["kind"] == "returned"
            and actual["evidence"]["outcome"]["value"] == expected["actual"],
            "interpreter return drift",
        )
    else:
        clause = expected["check"]
        site = actual["evidence"]["site"]
        require(
            actual["kind"] == "requires"
            and site
            and site["function"] == root
            and site["index"] == clause["index"]
            and site["clause"] == clause["clause"],
            "interpreter guard drift",
        )


def replay(compiler, sources, snapshots, nodes, queries):
    # A model is checked against the graph on every use. Only actual body
    # executions can be shared, keyed by positional arguments within this run.
    observations, seen = [], {}
    remaining = review.MAX_REPORT
    with tempfile.TemporaryDirectory(prefix="spx-refinement-") as directory:
        work = Path(directory)
        probe = work / "probe.spx"
        for query in queries:
            if query["status"] != "sat":
                continue
            checked = refinement_replay.check(query, *nodes)
            args = query["arguments"]
            key = tuple(args)
            if key not in seen:
                cell = {"arguments": args}
                for label, source, info, node in zip(
                    SIDES, sources, snapshots, nodes, strict=True
                ):
                    probe.write_bytes(source)
                    root = node["id"]
                    cell[label], remaining = pairs.observe(
                        compiler,
                        work,
                        source,
                        root,
                        info,
                        {root: node},
                        args,
                        remaining,
                    )
                seen[key] = len(observations)
                observations.append(cell)
            index = seen[key]
            for label in SIDES:
                validate_observation(
                    observations[index][label], checked[label], nodes[0]["id"]
                )
            query.update(checks=checked, observation=index)
    return observations


def decide(proofs, queries, policy):
    if any(p["status"] == "refuted" for p in proofs):
        return "refuted", []
    if any(p["status"] != "proved" for p in proofs):
        return "incomplete", []
    require(
        tuple(q["name"] for q in queries) == NAMES
        and all(q["status"] in ("sat", "unsat", "unknown") for q in queries),
        "invalid query inventory",
    )
    checks = {q["name"]: q["status"] for q in queries}
    required = ["lost_input", "added_result"]
    if policy["equivalent"]:
        required.extend(["gained_input", "removed_result"])
    if policy["same_return"]:
        required.append("changed_return")
    if policy["require_unique"]:
        required.append("after_ambiguous")
    violations = [name for name in required if checks[name] == "sat"]
    if violations:
        return "breaking", violations
    if "unknown" in checks.values() or checks["shared_input"] != "sat":
        return "incomplete", []
    return "compatible", []


def generate(
    compiler,
    before,
    after,
    root,
    *,
    equivalent=False,
    same_return=False,
    require_unique=False,
):
    policy = dict(
        equivalent=equivalent, same_return=same_return, require_unique=require_unique
    )
    require(all(type(v) is bool for v in policy.values()), "invalid policy")
    require(type(root) is str and 0 < len(root.encode()) <= 512, "invalid root")
    paths = (before, after)
    require(
        all(p.is_absolute() for p in (compiler, *paths)),
        "absolute input paths required",
    )
    sources = [review.read(p, review.MAX_SOURCE) for p in paths]
    tools = pins(compiler)
    import body_proof
    import refinement_queries
    import refinement_terms

    snapshots, nodes = [], []
    for raw in sources:
        info, _, (_, inventory, _) = prove_body._snapshot(
            compiler, raw, tools["compiler"]
        )
        require(
            root in inventory and info["compiler"] == tools["compiler"],
            "missing target or compiler drift",
        )
        snapshots.append(info)
        nodes.append(inventory[root])
    shape = signature(nodes[0])
    require(signature(nodes[1]) == shape, "target signature changed")
    proofs = [
        proof(compiler, raw, info, node)
        for raw, info, node in zip(sources, snapshots, nodes, strict=True)
    ]
    queries, observations = [], []
    if all(p["status"] == "proved" for p in proofs):
        terms = [refinement_terms.lower(node) for node in nodes]
        queries = refinement_queries.compare(*terms)
        observations = replay(compiler, sources, snapshots, nodes, queries)
    status, violations = decide(proofs, queries, policy)
    require(
        [review.read(p, review.MAX_SOURCE) for p in paths] == sources
        and pins(compiler) == tools,
        "source or tool drift",
    )
    return dict(
        schema="semaprax.contract-refinement.v1",
        authority="none",
        root=root,
        profile="pure-bool-i64.v1",
        signature=shape,
        policy=policy,
        tools=tools,
        limits=dict(timeout_ms=body_proof.TIMEOUT_MS, rlimit=body_proof.RESOURCE_LIMIT),
        snapshots=dict(zip(SIDES, snapshots, strict=True)),
        proofs=dict(zip(SIDES, proofs, strict=True)),
        queries=queries,
        observations=observations,
        status=status,
        violations=violations,
    )


def blockers(proofs):
    problems = {}
    for label, proof_row in proofs.items():
        if proof_row["status"] == "proved":
            continue
        issue = next(
            (o for o in proof_row["obligations"] if o["status"] != "proved"), None
        )
        problems[label] = (
            {k: issue[k] for k in ("phase", "index", "reason", "args")}
            if issue
            else {"reason": "missing postcondition"}
        )
    return problems


def render(report, limit=None, prior=None):
    wire = review.encode(report)
    require(
        len(wire) <= review.MAX_REPORT and (prior is None or prior == wire),
        "oversized or stale refinement receipt",
    )
    if limit is None:
        return wire
    require(
        type(limit) is int and 1 <= limit <= review.MAX_REPORT, "invalid byte budget"
    )
    sat = [q for q in report["queries"] if q["status"] == "sat"]
    sat.sort(key=lambda q: q["name"] not in report["violations"])
    # Two distinct properties may fail at exactly the same input and answer.
    # Preserve both reasons without printing the entire observation twice.
    groups = {}
    for q in sat:
        witness = {k: q[k] for k in ("arguments", "value", "checks")}
        key = review.encode(witness)
        groups.setdefault(key, dict(names=[], **witness))["names"].append(q["name"])
    brief = dict(
        schema="semaprax.contract-refinement-brief.v1",
        evidence=review.digest(wire),
        **{
            k: report[k]
            for k in (
                "authority",
                "root",
                "signature",
                "policy",
                "status",
                "violations",
            )
        },
        proofs={k: v["status"] for k, v in report["proofs"].items()},
        blockers=blockers(report["proofs"]),
        queries={q["name"]: q["status"] for q in report["queries"]},
        witnesses=[],
        omitted=len(sat),
    )
    out = review.encode(brief)
    require(len(out) <= limit, "budget cannot hold refinement header")
    for group in groups.values():
        brief["witnesses"].append(group)
        brief["omitted"] -= len(group["names"])
        candidate = review.encode(brief)
        if len(candidate) > limit:
            break
        out = candidate
    return out


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "before", "after", "scratch", "verify"):
        parser.add_argument(
            "--" + name,
            type=Path,
            required=name != "verify",
            action=boundary_delta.Once,
        )
    parser.add_argument("--root", required=True, action=boundary_delta.Once)
    parser.add_argument(
        "--max-bytes",
        type=boundary_delta.budget(review.MAX_REPORT),
        action=boundary_delta.Once,
        help="emit a bounded brief with complete witnesses",
    )
    for option, help_text in (
        ("equivalent", "also reject gained inputs and removed permissions"),
        ("require-unique", "reject ambiguous candidate results"),
        ("same-return", "reject changed actual returns on shared inputs"),
    ):
        parser.add_argument(
            "--" + option,
            action=boundary_delta.Once,
            nargs=0,
            default=False,
            help=help_text,
        )
    args = parser.parse_args(argv)
    previous = tempfile.tempdir
    try:
        require(
            args.scratch.is_absolute() and args.scratch.is_dir(),
            "private absolute scratch required",
        )
        tempfile.tempdir = str(args.scratch)
        prior = None
        if args.verify is not None:
            require(args.verify.is_absolute(), "absolute receipt path required")
            prior = review.read(args.verify, review.MAX_REPORT)
        report = generate(
            args.compiler,
            args.before,
            args.after,
            args.root,
            equivalent=args.equivalent,
            same_return=args.same_return,
            require_unique=args.require_unique,
        )
        wire = render(report, args.max_bytes, prior)
        if args.verify is not None:
            require(
                review.read(args.verify, review.MAX_REPORT) == prior, "receipt drift"
            )
        sys.stdout.buffer.write(wire)
        return EXIT[report["status"]]
    except (
        ValueError,
        TypeError,
        KeyError,
        AttributeError,
        ImportError,
        OSError,
        RecursionError,
        subprocess.TimeoutExpired,
    ) as exc:
        print(f"refinement refused: {exc}", file=sys.stderr)
        return 2
    finally:
        tempfile.tempdir = previous


if __name__ == "__main__":
    raise SystemExit(main())
