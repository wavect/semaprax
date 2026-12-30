"""Check arithmetic contract refinement and actual returns for one stable declaration."""

import argparse
from pathlib import Path
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import body_replay  # noqa: E402
import fold_replay  # noqa: E402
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
EXIT = {
    "compatible": 0,
    "unique": 0,
    "breaking": 3,
    "refuted": 3,
    "ambiguous": 3,
    "incomplete": 4,
    "not_a_witness": 4,
}


CALL_PROFILE = "pure-bool-i64-calls.v1"
BITWISE_PROFILE = "pure-bool-i64-bitwise.v1"
CALL_WORD_PROFILE = "pure-bool-i64-calls-bitwise.v1"
AFFINE_PROFILE = "pure-bool-i64-affine.v1"


def limits(affine):
    import body_proof

    result = dict(timeout_ms=body_proof.TIMEOUT_MS, rlimit=body_proof.RESOURCE_LIMIT)
    if affine:
        import fold_math

        result.update(fold_steps=fold_math.MAX_COUNT, replay_steps=10000)
    return result


def pins(compiler, calls=False, affine=False):
    # Load the optional solver through the existing bundled-library check.
    if calls:
        import prove_calls
        import refinement_calls

        proof = prove_calls.tool_ids()
        proof["review"]["refinement_calls.py"] = regression.file_digest(
            Path(refinement_calls.__file__).resolve()
        )
        if affine:
            import fold_contracts
            import fold_math
            import fold_shape

            for module in (fold_contracts, fold_math, fold_replay, fold_shape):
                path = Path(module.__file__).resolve()
                proof["review"][path.name] = regression.file_digest(path)
    else:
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


def proof(compiler, source, info, node, inventory=None, bitwise=False):
    if inventory is None:
        import body_proof

        row = body_proof.prove(node, allow_bitwise=bitwise)
    else:
        import call_proof
        import call_replay

        root = node["id"]
        if info["dependencies"]["cycle"]:
            row = dict(
                id=root,
                status="incomplete",
                reason="recursive dependency",
                obligations=[
                    dict(item, status="incomplete", reason="recursive dependency")
                    for item in call_proof.obligations(node)
                ],
            )
        elif folds := info.get("affine_folds"):
            import fold_contracts

            row = call_proof.prove(
                inventory,
                root,
                lower=lambda ns, key: fold_contracts.lower(
                    ns, key, folds, allow_bitwise=bitwise
                ),
            )
        else:
            import call_terms

            row = call_proof.prove(
                inventory,
                root,
                lower=lambda ns, key: call_terms.lower(ns, key, allow_bitwise=bitwise),
            )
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
            if inventory is None:
                item["replay"] = body_replay.replay(
                    compiler,
                    source,
                    info["revision"],
                    info["compiler"],
                    node,
                    item,
                    allow_bitwise=bitwise,
                )
            else:
                try:
                    item["replay"] = call_replay.replay(
                        compiler,
                        source,
                        info,
                        inventory,
                        root,
                        item,
                        allow_bitwise=bitwise,
                        folds=info.get("affine_folds"),
                    )
                except fold_replay.ReplayLimit:
                    item.update(
                        status="incomplete", reason="fold replay limit", args=None
                    )
                    row["status"] = "incomplete"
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


def replay(
    compiler, sources, snapshots, nodes, queries, inventories=None, *, bitwise=False
):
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
            try:
                checked = (
                    refinement_replay.check(query, *nodes, allow_bitwise=bitwise)
                    if inventories is None
                    else refinement_replay.check_calls(
                        query,
                        *inventories,
                        nodes[0]["id"],
                        allow_bitwise=bitwise,
                        folds=[side["affine_folds"] for side in snapshots]
                        if "affine_folds" in snapshots[0]
                        else None,
                    )
                )
            except fold_replay.ReplayLimit:
                # A solver model alone cannot witness a concrete break.
                query.pop("recovered_from", None)
                query.update(
                    status="unknown",
                    reason="fold replay limit",
                    arguments=None,
                    value=None,
                )
                continue
            args = query["arguments"]
            key = tuple(args)
            if key not in seen:
                cell = {"arguments": args}
                for i, (label, source, info, node) in enumerate(
                    zip(SIDES, sources, snapshots, nodes, strict=True)
                ):
                    probe.write_bytes(source)
                    root = node["id"]
                    cell[label], remaining = pairs.observe(
                        compiler,
                        work,
                        source,
                        root,
                        info,
                        {root: node} if inventories is None else inventories[i],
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


def call_snapshot(
    compiler, raw, expected, root, *, bitwise=False, inline=False, affine=False
):
    import refinement_calls

    info, inventory, dependencies = refinement_calls.snapshot(
        compiler, raw, expected, root, bitwise=bitwise, inline=inline, affine=affine
    )
    return dict(info, dependencies=dependencies), inventory


def generate(
    compiler,
    before,
    after,
    root,
    *,
    equivalent=False,
    same_return=False,
    require_unique=False,
    calls=False,
    bitwise=False,
    inline=False,
    affine=False,
):
    require(type(affine) is bool and not (affine and inline), "invalid affine profile")
    if affine:
        calls = bitwise = True
    policy = dict(
        equivalent=equivalent, same_return=same_return, require_unique=require_unique
    )
    require(
        type(calls) is bool
        and type(bitwise) is bool
        and all(type(v) is bool for v in policy.values()),
        "invalid policy",
    )
    require(type(root) is str and 0 < len(root.encode()) <= 512, "invalid root")
    paths = (before, after)
    require(
        all(p.is_absolute() for p in (compiler, *paths)),
        "absolute input paths required",
    )
    sources = [review.read(p, review.MAX_SOURCE) for p in paths]
    tools = pins(compiler, calls, affine)
    import refinement_queries
    import refinement_terms

    snapshots, nodes, inventories = [], [], []
    for raw in sources:
        if calls:
            info, inventory = call_snapshot(
                compiler,
                raw,
                tools["compiler"],
                root,
                bitwise=bitwise,
                inline=inline,
                affine=affine,
            )
        else:
            info, _, (_, inventory, _) = prove_body._snapshot(
                compiler, raw, tools["compiler"], allow_bitwise=bitwise
            )
        require(
            root in inventory and info["compiler"] == tools["compiler"],
            "missing target or compiler drift",
        )
        snapshots.append(info)
        nodes.append(inventory[root])
        inventories.append(inventory if calls else None)
    shape = signature(nodes[0])
    require(signature(nodes[1]) == shape, "target signature changed")
    proofs = [
        proof(compiler, raw, info, node, inventory, bitwise)
        for raw, info, node, inventory in zip(
            sources, snapshots, nodes, inventories, strict=True
        )
    ]
    queries, observations = [], []
    if all(p["status"] == "proved" for p in proofs):
        terms = (
            [
                refinement_terms.lower_calls(
                    inv, root, allow_bitwise=bitwise, folds=snap.get("affine_folds")
                )
                for inv, snap in zip(inventories, snapshots, strict=True)
            ]
            if calls
            else [refinement_terms.lower(node, allow_bitwise=bitwise) for node in nodes]
        )
        queries = refinement_queries.compare(*terms)
        observations = replay(
            compiler,
            sources,
            snapshots,
            nodes,
            queries,
            inventories if calls else None,
            bitwise=bitwise,
        )
    status, violations = decide(proofs, queries, policy)
    require(
        [review.read(p, review.MAX_SOURCE) for p in paths] == sources
        and pins(compiler, calls, affine) == tools,
        "source or tool drift",
    )
    return dict(
        schema="semaprax.contract-refinement.v1",
        authority="none",
        root=root,
        profile=AFFINE_PROFILE
        if affine
        else CALL_WORD_PROFILE
        if calls and bitwise
        else CALL_PROFILE
        if calls
        else BITWISE_PROFILE
        if bitwise
        else "pure-bool-i64.v1",
        signature=shape,
        policy=policy,
        tools=tools,
        limits=limits(affine),
        snapshots=dict(zip(SIDES, snapshots, strict=True)),
        proofs=dict(zip(SIDES, proofs, strict=True)),
        queries=queries,
        observations=observations,
        status=status,
        violations=violations,
    )


def proposal_for(shape, args, answer):
    if answer is None:
        require(not args, "supply --answer with --arg")
        return None
    require(len(args) == len(shape["parameters"]), "example arity mismatch")
    for kind, value in zip(
        [*shape["parameters"], shape["result"]], [*args, answer], strict=True
    ):
        require(kind in ("bool", "i64"), "unsupported example type")
        pairs.failure_evidence.scalar(kind, value)
    return dict(arguments=args, value=answer)


def check_example(compiler, source, info, inventory, root, row, *, bitwise=False):
    args, value = row["arguments"], row["value"]
    checked = refinement_replay.side(
        inventory,
        root,
        args,
        value,
        allow_bitwise=bitwise,
        folds=info.get("affine_folds"),
    )
    distinct = (
        checked["admitted"]
        and checked["check"]["status"] == "accepted"
        and checked["actual"] != value
    )
    require(distinct == (row["status"] == "sat"), "example replay disagreement")
    observation = observe_one(compiler, source, info, inventory, root, args, checked)
    row.update(checks=checked, observation=observation)


def observe_one(compiler, source, info, inventory, root, args, checked):
    with tempfile.TemporaryDirectory(prefix="spx-answer-") as directory:
        work = Path(directory)
        (work / "probe.spx").write_bytes(source)
        observation, _ = pairs.observe(
            compiler, work, source, root, info, inventory, args, review.MAX_REPORT
        )
    validate_observation(observation, checked, root)
    return observation


def demonstrate(compiler, raw, original, nodes, root, query, terms, *, bitwise=False):
    import refinement_calls
    import refinement_queries
    import refinement_terms

    args, value = query["arguments"], query["value"]
    try:
        data, edits = refinement_calls.variant(raw, nodes[root], args, value)
    except ValueError:
        span = refinement_calls.outline_span(
            compiler, raw, original["compiler"], root, nodes[root]["name"]
        )
        data, edits = refinement_calls.variant(raw, nodes[root], args, value, span)
    info, alternate = call_snapshot(
        compiler,
        data,
        original["compiler"],
        root,
        bitwise=bitwise,
        affine="affine_folds" in original,
    )
    refinement_calls.same_contract(nodes, alternate, root)
    require(
        info["dependencies"] == original["dependencies"]
        and info.get("affine_folds") == original.get("affine_folds"),
        "witness dependency drift",
    )
    proved = proof(compiler, data, info, alternate[root], alternate, bitwise)
    require(proved["status"] == "proved", "second implementation did not prove")
    other = refinement_terms.lower_calls(
        alternate, root, allow_bitwise=bitwise, folds=info.get("affine_folds")
    )
    unchanged = refinement_queries.only_example_changed(terms, other, args)
    require(unchanged == "unsat", "cannot establish unchanged returns outside example")
    checked = refinement_replay.side(
        alternate,
        root,
        args,
        None,
        allow_bitwise=bitwise,
        folds=info.get("affine_folds"),
    )
    require(checked["admitted"] and checked["actual"] == value, "wrong witness return")
    obs = observe_one(compiler, data, info, alternate, root, args, checked)
    return dict(
        edits=edits,
        snapshot=info,
        proof=proved,
        observation=obs,
        changed_elsewhere=unchanged,
    )


def audit(
    compiler,
    path,
    root,
    args,
    answer,
    show=False,
    *,
    bitwise=False,
    inline=False,
    affine=False,
):
    """Prove the selected body once and search for a distinct permitted answer."""
    require(
        type(bitwise) is bool and path.is_absolute() and compiler.is_absolute(),
        "expected absolute input paths and a boolean word profile",
    )
    require(type(root) is str and 0 < len(root.encode()) <= 512, "invalid root")
    require(type(affine) is bool and not (affine and inline), "invalid affine profile")
    if affine:
        bitwise = True
    raw = review.read(path, review.MAX_SOURCE)
    tools = pins(compiler, True, affine)
    import refinement_queries
    import refinement_terms

    info, inventory = call_snapshot(
        compiler,
        raw,
        tools["compiler"],
        root,
        bitwise=bitwise,
        inline=inline,
        affine=affine,
    )
    shape = signature(inventory[root])
    proposal = proposal_for(shape, args, answer)
    proved = proof(compiler, raw, info, inventory[root], inventory, bitwise)
    query = None
    second = None
    status = proved["status"]
    if status == "proved":
        terms = refinement_terms.lower_calls(
            inventory, root, allow_bitwise=bitwise, folds=info.get("affine_folds")
        )
        query = refinement_queries.ambiguity(terms, proposal)
        status = {
            "sat": "ambiguous",
            "unsat": "unique" if proposal is None else "not_a_witness",
            "unknown": "incomplete",
        }[query["status"]]
        if status in ("ambiguous", "not_a_witness"):
            try:
                check_example(
                    compiler, raw, info, inventory, root, query, bitwise=bitwise
                )
            except fold_replay.ReplayLimit:
                status = "incomplete"
                query.update(
                    status="unknown",
                    reason="fold replay limit",
                    arguments=None,
                    value=None,
                )
        if status == "ambiguous" and show:
            second = demonstrate(
                compiler, raw, info, inventory, root, query, terms, bitwise=bitwise
            )
    require(
        review.read(path, review.MAX_SOURCE) == raw
        and pins(compiler, True, affine) == tools,
        "source or tool drift",
    )
    return dict(
        schema="semaprax.result-ambiguity.v1",
        demonstrate=show,
        second=second,
        authority="none",
        profile=AFFINE_PROFILE
        if affine
        else CALL_WORD_PROFILE
        if bitwise
        else CALL_PROFILE,
        root=root,
        signature=shape,
        snapshot=info,
        tools=tools,
        proof=proved,
        proposal=proposal,
        limits=limits(affine),
        query=query,
        status=status,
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


def decision(report, wire):
    """Project only a freshly checked result, retaining unresolved queries."""
    common = {key: report[key] for key in ("authority", "root", "profile", "status")}
    common["full"] = review.digest(wire)
    if "scope" in report:
        common["scope"] = report["scope"]
    if report["schema"] == "semaprax.result-ambiguity.v1":
        return dict(
            schema="semaprax.result-ambiguity-verdict.v1",
            **common,
            proof=report["proof"]["status"],
            query=report["query"]["status"] if report["query"] else None,
            proposed=report["proposal"] is not None,
            demonstrate=report["demonstrate"],
            demonstrated=report["second"] is not None,
        )
    return dict(
        schema="semaprax.contract-refinement-verdict.v1",
        **common,
        policy=report["policy"],
        violations=report["violations"],
        proofs={key: row["status"] for key, row in report["proofs"].items()},
        unknown=[q["name"] for q in report["queries"] if q["status"] == "unknown"],
    )


def render(report, limit=None, prior=None, *, verdict=False):
    wire = review.encode(report)
    require(
        len(wire) <= review.MAX_REPORT and (prior is None or prior == wire),
        "oversized or stale refinement receipt",
    )
    if limit is not None:
        require(
            type(limit) is int and 1 <= limit <= review.MAX_REPORT,
            "invalid byte budget",
        )
    if verdict:
        out = review.encode(decision(report, wire))
        require(limit is None or len(out) <= limit, "budget cannot hold verdict")
        return out
    if limit is None:
        return wire
    scope = {"scope": report["scope"]} if "scope" in report else {}
    if report.get("schema") == "semaprax.result-ambiguity.v1":
        query = report["query"]
        brief = dict(
            schema="semaprax.result-ambiguity-brief.v1",
            **scope,
            evidence=review.digest(wire),
            **{
                k: report[k]
                for k in (
                    "authority",
                    "profile",
                    "root",
                    "signature",
                    "status",
                    "proposal",
                )
            },
            proof=report["proof"]["status"],
            demonstrate=report["demonstrate"],
            second=report["second"]["snapshot"]["source"] if report["second"] else None,
            blocker=blockers({"root": report["proof"]}).get("root"),
            query={k: v for k, v in query.items() if k != "observation"}
            if query
            else None,
        )
        out = review.encode(brief)
        require(len(out) <= limit, "budget cannot hold complete ambiguity brief")
        return out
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
        **scope,
        **(
            {"profile": report["profile"]}
            if report.get("profile")
            in (CALL_PROFILE, BITWISE_PROFILE, CALL_WORD_PROFILE, AFFINE_PROFILE)
            else {}
        ),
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


def run_review(args):
    rust = bool(args.rust_source or args.rust_before or args.rust_after)
    if rust:
        require(not args.affine, "affine checks require standalone sources")
        require(
            not (args.source or args.before or args.after),
            "cannot mix Rust and SEMAPRAX inputs",
        )
    else:
        require(not (args.inline or args.builder), "inline tools require Rust inputs")
    single = args.rust_source or args.source
    before, after = args.rust_before or args.before, args.rust_after or args.after
    if single:
        require(
            not (
                before
                or after
                or args.calls
                or args.equivalent
                or args.same_return
                or args.require_unique
            ),
            "comparison options conflict with single source",
        )
        paths = [single]
    else:
        require(
            before
            and after
            and not args.arg
            and args.answer is None
            and not args.demonstrate,
            "supply a before and after pair, or a single source",
        )
        paths = [before, after]

    def check(files):
        if single:
            return audit(
                args.compiler,
                files[0],
                args.root,
                args.arg,
                args.answer,
                args.demonstrate,
                bitwise=rust or args.bitwise,
                inline=rust,
                affine=args.affine,
            )
        return generate(
            args.compiler,
            *files,
            args.root,
            equivalent=args.equivalent,
            same_return=args.same_return,
            require_unique=args.require_unique,
            calls=rust or args.calls,
            bitwise=rust or args.bitwise,
            inline=rust,
            affine=args.affine,
        )

    if not rust:
        return check(paths)

    import verify_contracts

    verifier = Path(verify_contracts.__file__).resolve()
    identity = regression.file_digest(verifier)
    with (
        verify_contracts.inline_inputs(
            args.compiler, paths, args.inline, args.builder
        ) as (projections, tools),
        tempfile.TemporaryDirectory(prefix="spx-refine-", dir=args.scratch) as work,
    ):
        files = []
        for index, (source, _) in enumerate(projections):
            path = Path(work) / f"module-{index}.spx"
            path.write_bytes(source)
            files.append(path)
        report = check(files)
        snapshots = (
            [report["snapshot"]]
            if single
            else [report["snapshots"][side] for side in SIDES]
        )
        for snapshot, (source, host_digest) in zip(snapshots, projections, strict=True):
            require(
                snapshot["source"] == review.digest(source), "inline projection drift"
            )
            snapshot["rust_source"] = host_digest
        require(regression.file_digest(verifier) == identity, "inline verifier drift")
        report["tools"]["proof"]["review"][verifier.name] = identity
        report["tools"].update(tools)
        report["scope"] = "inline_semaprax_only"
        return report


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "before", "after", "source", "scratch", "verify"):
        parser.add_argument(
            "--" + name,
            type=Path,
            required=name in ("compiler", "scratch"),
            action=boundary_delta.Once,
            help="audit one source for ambiguous results" if name == "source" else None,
        )
    for option, description in (
        ("rust-source", "audit a single embedded SEMAPRAX module"),
        ("rust-before", "original Rust host for an inline comparison"),
        ("rust-after", "candidate Rust host for an inline comparison"),
        ("inline", "absolute semaprax-inline executable for Rust inputs"),
        ("builder", "absolute native Rust SDK executable for Rust inputs"),
    ):
        parser.add_argument(
            "--" + option, type=Path, action=boundary_delta.Once, help=description
        )
    parser.add_argument(
        "--arg",
        action="append",
        default=[],
        help="positional scalar for a single-source example",
    )
    parser.add_argument(
        "--answer",
        action=boundary_delta.Once,
        help="check this proposed second result with --source",
    )
    parser.add_argument("--root", required=True, action=boundary_delta.Once)
    parser.add_argument(
        "--demonstrate",
        action=boundary_delta.Once,
        nargs=0,
        default=False,
        help="compile and prove a private second body for an ambiguous --source",
    )
    parser.add_argument(
        "--max-bytes",
        type=boundary_delta.budget(review.MAX_REPORT),
        action=boundary_delta.Once,
        help="bound the brief or verdict in bytes",
    )
    for option, help_text in (
        ("affine", "include checked scalar countdown folds and their callers"),
        ("verdict", "emit only the decision and full receipt digest"),
        (
            "bitwise",
            "include signed word logic and checked shifts in comparisons or audits",
        ),
        ("calls", "expand checked acyclic helpers and concrete generic instances"),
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
        report = run_review(args)
        wire = render(report, args.max_bytes, prior, verdict=args.verdict)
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
