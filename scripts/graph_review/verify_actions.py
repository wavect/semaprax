"""Check guarantees and uniqueness of selected Web changes."""

import argparse
from itertools import product
from pathlib import Path
import re
import subprocess
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
import action_projection
import call_replay
import contract_explain
import prove_calls
import regression
import review
from regression import require


def tool_ids():
    tools = prove_calls.tool_ids()
    import scalar_unique
    import action_records

    for module in (
        scalar_unique,
        action_records,
        contract_explain,
        action_projection,
        sys.modules[__name__],
    ):
        path = Path(module.__file__).resolve()
        tools["review"][path.name] = regression.file_digest(path)
    return tools


def refusal(errors):
    """Retain a single bounded diagnostic, never raw compiler stderr."""
    errors.seek(0)
    line = errors.readline(16384).rstrip(b"\r\n").decode("utf-8", "replace")
    match = re.fullmatch(r"error\[(SPX-[A-Z0-9-]{1,32})\]: (.+)", line)
    if not match:
        return "Web graph refused input"
    code, message = match.groups()
    location = re.search(r" at snapshot\.spx:([0-9]{1,9}:[0-9]{1,9})$", message)
    where = ""
    if location:
        where = " at " + location[1]
        message = message[: location.start()]
    message = message.replace("snapshot.spx", "source")
    safe = ascii(message)[1:-1]
    if len(safe) > 768:
        safe = safe[:765] + "..."
    return f"{code}{where} — {safe}"


def compile_web(compiler, data, scratch, *, evidence=True):
    require(compiler.is_absolute() and compiler.is_file(), "absolute compiler required")
    before = compiler.stat()
    binary = regression.file_digest(compiler) if evidence else None
    with (
        tempfile.TemporaryDirectory(dir=scratch) as work,
        tempfile.TemporaryFile(dir=scratch) as output,
        tempfile.TemporaryFile(dir=scratch) as errors,
    ):
        (Path(work) / "snapshot.spx").write_bytes(data)
        proc = subprocess.run(
            [compiler, "webapp", "snapshot.spx", "--graph"],
            cwd=work,
            env={"LC_ALL": "C"},
            stdin=subprocess.DEVNULL,
            stdout=output,
            stderr=errors,
            timeout=60,
        )
        if proc.returncode != 0:
            raise ValueError(refusal(errors))
        output.seek(0)
        raw = output.read(review.MAX_GRAPH + 1)
    after = compiler.stat()
    require(
        before.st_ctime_ns == after.st_ctime_ns
        and before.st_mtime_ns == after.st_mtime_ns
        and before.st_size == after.st_size
        and before.st_dev == after.st_dev
        and before.st_ino == after.st_ino,
        "compiler changed during review",
    )
    return raw, binary


def small_example(nodes, key, item, schema, profile):
    """Preserve the model. Offer a second input only for the same failure."""
    choices = [
        ("false", "true")
        if p["type_id"] == "bool"
        else ("0", "1", "-1", "2", "3", "4", "5", "6")
        for p in nodes[key]["params"]
    ]
    require(len(choices) <= 4, "argument limit")

    def score(args):
        return (
            sum(map(len, args)),
            sum(abs(int(x)) for x in args if x not in ("true", "false")),
        )

    prior = item["replay"]
    for args in sorted(product(*choices), key=score)[:64]:
        if score(args) >= score(item["args"]):
            break
        try:
            replay, _ = call_replay._checked_graph(
                dict(schema=schema),
                nodes,
                key,
                dict(item, args=list(args)),
                False,
                profile,
                allow_bitwise=True,
            )
        except ValueError:
            continue
        if all(replay[k] == prior[k] for k in ("failure", "clause", "status")):
            item["example"] = dict(args=list(args), replay=replay)
            break


def analyze(nodes, fields, schema):
    import call_proof
    import call_terms
    import scalar_unique
    import action_records

    rows = []

    for key in sorted(fields):
        field = fields[key]
        profile = action_records.Action(key, field) if isinstance(field, dict) else None

        def lower(ns, root, action=profile):
            if action is not None:
                return action.terms(ns)
            return call_terms.lower(ns, root, allow_bitwise=True)

        row = call_proof.prove(
            nodes,
            key,
            lower=lower,
            reuse_domain=True,
            retry_ensures=True,
            retry_body=True,
        )
        if profile:
            row["fields"] = list(field)
        else:
            row["field"] = field
        row["name"] = nodes[key]["name"]
        row["parameters"] = [p["name"] for p in nodes[key]["params"]]
        for item in row["obligations"]:
            if item["status"] == "refuted":
                evidence, _ = call_replay._checked_graph(
                    dict(schema=schema),
                    nodes,
                    key,
                    item,
                    False,
                    profile,
                    allow_bitwise=True,
                )
                item["replay"] = evidence
                small_example(nodes, key, item, schema, profile)
        row["uniqueness"] = (
            profile.uniqueness(nodes, row["status"])
            if profile
            else scalar_unique.check(nodes, key, row["status"], bitwise=True)
        )
        rows.append(row)
    status = prove_calls.worst(row["status"] for row in rows)
    unique = {row["uniqueness"]["status"] for row in rows}
    if status == "proved" and unique != {"unique"}:
        status = "ambiguous" if "ambiguous" in unique else "incomplete"
    return rows, status


def generate(args, *, context=None):
    tools = tool_ids()
    import body_proof

    data = review.read(args.source, review.MAX_SOURCE)
    raw, binary = compile_web(args.compiler, data, args.scratch)
    graph = review.decode(raw)
    nodes, fields = action_projection.project(graph, args.action)
    rows, status = analyze(nodes, fields, graph["node_schema"])
    if context is not None:
        context.update(nodes=nodes, fields=fields)
    require(
        review.read(args.source, review.MAX_SOURCE) == data
        and regression.file_digest(args.compiler) == binary
        and tools == tool_ids(),
        "source or tool drift",
    )
    return dict(
        schema="semaprax.web-action-proof.v1",
        authority="none",
        status=status,
        scope="selected-source-actions",
        selection="all" if args.all_actions else "named",
        runtime_limits_proved=False,
        input=dict(
            schema=graph["schema"],
            revision=graph["revision"],
            compiler=binary,
            source=review.digest(data),
            graph=review.digest(raw),
        ),
        tools=tools,
        limits=dict(timeout_ms=body_proof.TIMEOUT_MS, rlimit=body_proof.RESOURCE_LIMIT),
        expanded=sorted(nodes),
        functions=rows,
    )


def explain(report, *, nodes, fields):
    lines = []
    for row in report["functions"]:
        label = f"{row['name']} ({ascii(row['id'])})"
        failure = next(
            (o for o in row["obligations"] if o["status"] in ("refuted", "incomplete")),
            None,
        )
        unique = row["uniqueness"]
        if failure:
            phase = contract_explain.location(failure)
            if "stopped_at_part" in failure:
                phase += f" safety check {failure['stopped_at_part'] + 1} of {failure['safety_parts']}"
            initializer = (
                failure.get("replay", {}).get("failure", {}).get("initializer")
            )
            if initializer:
                phase += f" while computing {initializer}"
            reason = failure["reason"]
            if reason == "empty domain":
                reason = "no input satisfies the preconditions"
            if reason == "solver unknown":
                reason = "solver limit reached or result unknown"
            message = f"{failure['status']} at {phase}"
            example = failure.get("example", failure)
            if "replay" in example:
                replay = example["replay"]
                actual, status = replay["failure"], replay["status"]
                if len(actual["stack"]) > 1:
                    message += f" in {ascii(actual['function'])} {contract_explain.location(actual)}"
                selected = fields[row["id"]]
                if status["domain_id"] == "semaprax.contract.v1":
                    message += contract_explain.comparison(
                        nodes,
                        row["id"],
                        example["args"],
                        replay,
                        fields=selected if isinstance(selected, dict) else None,
                    )
                else:
                    message += f" ({status['domain_id']} code {status['code']})"
                message += contract_explain.inputs(nodes[row["id"]], example["args"])
            else:
                message += f" ({reason})"
        elif row["status"] != "proved":
            message = "incomplete. Add an ensures clause describing the result"
        elif unique["status"] == "ambiguous":
            w = unique["witness"]

            def describe(answer):
                if isinstance(answer, dict):
                    return "{" + ", ".join(f"{k}={v}" for k, v in answer.items()) + "}"
                return answer

            answers = " and ".join(map(describe, w["answers"]))
            message = f"ambiguous. Both {answers} satisfy the contract"
            message += contract_explain.inputs(nodes[row["id"]], w["args"])
        elif unique["status"] == "unique":
            message = (
                f"proved {len(row['obligations'])} obligations and a unique result"
            )
        else:
            message = "incomplete. The solver could not decide result uniqueness"
        lines.append(f"{label} — {message}")
    return ("\n".join(lines) + "\n").encode()


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("source", "compiler", "scratch", "verify"):
        parser.add_argument("--" + name, type=Path, required=name != "verify")
    select = parser.add_mutually_exclusive_group(required=True)
    select.add_argument(
        "--action",
        action="append",
        metavar="ID",
        help="check this persistent action ID (repeatable)",
    )
    select.add_argument(
        "--all-actions",
        action="store_true",
        help="check every named record action or refuse the selection",
    )
    select.add_argument(
        "--list-actions",
        action="store_true",
        help="list action candidates, fields and IDs without running the solver",
    )
    output = parser.add_mutually_exclusive_group()
    output.add_argument(
        "--verdict", action="store_true", help="return a bounded JSON summary"
    )
    output.add_argument(
        "--explain",
        action="store_true",
        help="show results and failing inputs by action",
    )
    parser.add_argument("--max-bytes", type=int, default=review.MAX_REPORT)
    args = parser.parse_args()
    try:
        require(
            args.scratch.is_absolute() and args.scratch.is_dir(),
            "private absolute scratch required",
        )
        require(0 < args.max_bytes <= review.MAX_REPORT, "invalid byte budget")
        if args.list_actions:
            require(
                not (args.verify or args.verdict or args.explain),
                "listing takes no proof options",
            )
            data = review.read(args.source, review.MAX_SOURCE)
            raw, _ = compile_web(args.compiler, data, args.scratch, evidence=False)
            wire = action_projection.listing(review.decode(raw), args.max_bytes)
            require(review.read(args.source, review.MAX_SOURCE) == data, "source drift")
            sys.stdout.buffer.write(wire)
            return 0
        prior = review.read(args.verify, review.MAX_REPORT) if args.verify else None
        context = {} if args.explain else None
        report = generate(args, context=context)
        full = review.encode(report)
        require(len(full) <= review.MAX_REPORT, "report too large")
        require(prior is None or prior == full, "stale receipt")
        wire = full
        if args.explain:
            wire = explain(report, **context)
        elif args.verdict:
            wire = review.encode(
                dict(
                    schema="semaprax.web-action-verdict.v1",
                    authority="none",
                    status=report["status"],
                    full=review.digest(full),
                    actions=[row["id"] for row in report["functions"]],
                    obligations=sum(
                        len(row["obligations"]) for row in report["functions"]
                    ),
                )
            )
        require(len(wire) <= args.max_bytes, "response limit")
        sys.stdout.buffer.write(wire)
        return {"proved": 0, "refuted": 3, "ambiguous": 3, "incomplete": 4}[
            report["status"]
        ]
    except (
        OSError,
        ValueError,
        TypeError,
        KeyError,
        AttributeError,
        ArithmeticError,
        ImportError,
        RecursionError,
        subprocess.SubprocessError,
    ) as error:
        print(f"Web action verification refused. {error}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    raise SystemExit(main())
