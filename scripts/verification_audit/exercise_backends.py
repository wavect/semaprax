"""Opt-in replay of one verified contract exercise on local trusted backends."""

import argparse
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
import backends  # noqa: E402
from backends import check, regression, require, review  # noqa: E402
import body_replay  # noqa: E402
import contract_source  # noqa: E402
import exercise_record_check  # noqa: E402
import exercise_tuple_check  # noqa: E402
import exercise_variant_check  # noqa: E402


def proof_options(report):
    """Recover only whitelisted switches. Full replay must still reproduce every byte."""
    if report["engine"] == "variant_induction":
        return ["--variant-induction"]
    options = []
    if report["engine"] == "record_contracts":
        for row in report["analysis"]["functions"]:
            require(type(row) is dict, "invalid proof row")
            induction = row.get("induction", {})
            require(type(induction) is dict, "invalid induction")
            fields = induction.get("fields", [])
            require(type(fields) is list and len(fields) <= 8, "invalid rank fields")
            for field in fields:
                require(
                    len(options) < 3 * 256
                    and all(
                        type(k) is str and k and not k.startswith("-") and "\0" not in k
                        for k in (row["id"], field)
                    ),
                    "invalid record rank",
                )
                options.extend(["--record-rank", row["id"], field])
    return options


def decision(lanes, expected):
    target = backends.scalar(expected)
    if any(
        row["status"] == "observed" and row["outcome"] != target
        for row in lanes.values()
    ):
        return "disagreement"
    return backends.decision(lanes)


def verified(args, work, snapshot, receipt, compiler_digest):
    report = review.decode(receipt, review.MAX_REPORT)
    require(
        report["schema"] == "semaprax.contract-exercise.v1"
        and report["compiler"] == compiler_digest,
        "expected matching exercise receipt",
    )
    snapshot.verify(report)
    plan = report["exercise"]
    require(
        type(plan["limit"]) is int
        and 1 <= plan["limit"] <= 128
        and type(plan["strict"]) is bool,
        "invalid options",
    )
    probe = work / "probe.spx"
    proof = work / "proof.json"
    probe.write_bytes(snapshot.source)
    proof.write_bytes(receipt)
    cmd = [
        args.compiler,
        "verify",
        "--contracts",
        args.source if snapshot.binding is not None else probe,
        "--solver",
        args.solver,
        "--scratch",
        work,
        "--full",
        "--exercise",
        "--exercise-limit",
        str(plan["limit"]),
        "--replay",
        proof,
        *proof_options(report),
    ]
    if "seed" in plan:
        seed = plan["seed"]
        require(
            type(seed) is str
            and re.fullmatch(r"0|[1-9][0-9]{0,19}", seed)
            and int(seed) < 1 << 64
            and plan["sampling"] == "property-splitmix64-v1",
            "invalid exercise seed",
        )
        cmd.extend(["--exercise-seed", seed])
    if plan["strict"]:
        cmd.append("--strict-coverage")
    code, data, err = check.run_command(cmd, work, review.MAX_REPORT)
    require(
        code == 0 and not err and data == receipt and report["status"] == "proved",
        "contract replay refused",
    )
    (row,) = [r for r in plan["functions"] if r["id"] == args.function]
    require(
        row["status"] == "passed" and 0 <= args.case < len(row["cases"]),
        "unexercised case",
    )
    return report, row, row["cases"][args.case]


def tail(block):
    require(
        block["kind"] == "block" and not block["statements"], "expected simple block"
    )
    return block["tail"]


def literal(expr, kind, value):
    require(expr["type_id"] == kind, "argument type changed")
    if kind == "bool":
        require(
            expr["kind"] == "bool"
            and type(expr["value"]) is bool
            and str(expr["value"]).lower() == value,
            "wrong boolean",
        )
    else:
        backends.scalar(value)
        if expr["kind"] == "unary":
            require(expr["op"] == "-" and value.startswith("-"), "wrong sign")
            expr, value = expr["value"], value[1:]
        require(expr["kind"] == "int" and expr["value"] == value, "wrong integer")


def check_wrapper(before, after, renamed, identity, node, values):
    expected = []
    for old in before["nodes"]:
        expected.append(
            dict(old, name=renamed) if old["id"] == before["entrypoint"] else old
        )
    actual = [n for n in after["nodes"] if n["id"] != identity]
    require(
        after["entrypoint"] == identity
        and after["permits"] == before["permits"]
        and review.encode(actual) == review.encode(expected),
        "original graph changed",
    )
    (helper,) = [n for n in after["nodes"] if n["id"] == identity]
    require(
        helper["name"] == "main"
        and helper["kind"] == "function"
        and not helper["params"]
        and helper["return_type_id"] == "i64"
        and not helper["requires_graph"]
        and not helper["ensures_graph"],
        "wrong entry",
    )
    call = tail(helper["body"])
    if node["return_type_id"] == "bool":
        require(call["kind"] == "if", "missing boolean conversion")
        literal(tail(call["then"]), "i64", "1")
        literal(tail(call["else"]), "i64", "0")
        call = call["condition"]
    require(call["kind"] == "call" and call["callee"] == node["id"], "wrong callee")
    for expr, param, value in zip(call["args"], node["params"], values, strict=True):
        literal(expr, param["type_id"], value)
    return helper


def checked_case(compiler, source, report, graph, node, case):
    # First bind the exact helper that produced the exercise observation.
    # Only then make it the zero-argument target of the ordinary entry wrapper.
    wrapped = source + case["wrapper_suffix"].encode()
    require(review.digest(wrapped) == case["wrapper"], "case wrapper changed")
    raw, _ = review.compile_snapshot(compiler, wrapped, report["compiler"])
    after = review.decode(raw)
    selector = case["selector"]
    (helper,) = [n for n in after["nodes"] if n["id"] == selector]
    require(
        graph["entrypoint"] == after["entrypoint"]
        and graph["permits"] == after["permits"]
        and review.encode([n for n in after["nodes"] if n["id"] != selector])
        == review.encode(graph["nodes"])
        and helper["kind"] == "function"
        and not helper["params"]
        and not helper["effects"]
        and not helper["requires_graph"]
        and not helper["ensures_graph"]
        and helper["calls"] == [node["id"]],
        "case wrapper changed graph or forwarding call",
    )
    if report["engine"] == "record_contracts":
        if type(case["expected"]) is dict and "tuple" in case["expected"]:
            exercise_tuple_check.validate(graph, node, helper, case, source)
        else:
            exercise_record_check.validate(graph, node, helper, case)
    else:
        require(
            report["engine"]
            in ("variant_induction", "variant_recursion", "variant_calls"),
            "wrong wrapper profile",
        )
        exercise_variant_check.validate(graph, node, helper, case, source)
    return wrapped, after, helper


def wrapper(compiler, source, report, row, case):
    binary = report["compiler"]
    raw, _ = review.compile_snapshot(compiler, source, binary)
    require(review.digest(raw) == report["graph"], "source graph changed")
    # Only use a concrete instance suffix after byte-exact compiler replay.
    if "wrapper_suffix" in row:
        source += row["wrapper_suffix"].encode()
        require(review.digest(source) == row["wrapper"], "instance wrapper changed")
        raw, _ = review.compile_snapshot(compiler, source, binary)
    graph = review.decode(raw)
    (node,) = [n for n in graph["nodes"] if n["id"] == row["selector"]]
    require(
        node["kind"] == "function"
        and node["return_type_id"] == row["return_type"]
        and [p["type_id"] for p in node["params"]] == row["parameters"],
        "signature changed",
    )
    values = case["args"]
    if "wrapper_suffix" in case:
        source, graph, node = checked_case(compiler, source, report, graph, node, case)
        values = []
    renamed = "spxPrior" + review.digest(source)[7:23]
    if graph["entrypoint"] is not None:
        # This is only a candidate edit. Reject ambiguous text, then check every node.
        matches = list(re.finditer(rb"\bfn\s+(main)\s*\(", source))
        require(len(matches) == 1, "need one unambiguous main declaration")
        start, end = matches[0].span(1)
        source = source[:start] + renamed.encode() + source[end:]
        if node["id"] == graph["entrypoint"]:
            node = dict(node, name=renamed)
    wrapped, identity = body_replay.caller(source, node, values)
    marker = b"fn spxReplay" + review.digest(source)[7:23].encode() + b"("
    suffix = wrapped[len(source) :]
    require(suffix.count(marker) == 1, "invalid entry marker")
    wrapped = source + suffix.replace(marker, b"fn main(")
    raw, _ = review.compile_snapshot(compiler, wrapped, binary)
    after = review.decode(raw)
    helper = check_wrapper(graph, after, renamed, identity, node, values)
    return wrapped, raw, after["revision"], helper


def audit(args, work):
    receipt = review.read(args.receipt, review.MAX_REPORT)
    paths = dict(
        compiler=args.compiler,
        solver=args.solver,
        runner=backends.RUNNER,
        text_runner=backends.TEXT_RUNNER,
        audit=Path(__file__).resolve(),
        **{
            m.__name__: Path(m.__file__).resolve()
            for m in (
                backends,
                check,
                review,
                regression,
                body_replay,
                contract_source,
                exercise_record_check,
                exercise_tuple_check,
                exercise_variant_check,
            )
        },
    )
    hosts = {"native": args.clang, "wasm": args.node}
    paths.update({k: v for k, v in hosts.items() if v.is_file()})
    tools = {k: regression.file_digest(v) for k, v in paths.items()}
    probe = work / "probe.spx"
    snapshot = contract_source.read(args.compiler, args.source, work)
    report, row, case = verified(args, work, snapshot, receipt, tools["compiler"])
    wrapped, raw, revision, helper = wrapper(
        args.compiler, snapshot.source, report, row, case
    )
    text_runtime = report["engine"] == "record_contracts" and any(
        item["kind"] == "field"
        and item["type_id"] in ("string", "nominal:11:core.option:1:6:string")
        for item in review.decode(raw)["nodes"]
    )
    probe.write_bytes(wrapped)

    def unchanged():
        require(
            review.read(args.receipt, review.MAX_REPORT) == receipt
            and review.read(probe, review.MAX_SOURCE) == wrapped
            and all(regression.file_digest(p) == tools[k] for k, p in paths.items())
            and contract_source.read(args.compiler, args.source, work) == snapshot,
            "source, receipt, wrapper or tool drift",
        )

    unchanged()
    actual = regression.evaluate(
        args.compiler, work, wrapped, {"revision": revision}, helper, []
    )
    outcome = actual["outcome"]
    if outcome["kind"] in ("fuel_exhausted", "call_depth_exceeded"):
        interpreter = dict(status=outcome["kind"])
    else:
        interpreter = dict(status="observed", outcome=backends.interpreted(outcome))
    lanes = dict(interpreter=dict(interpreter, receipt=actual["interpreter"]))
    for lane, host in hosts.items():
        unchanged()
        lanes[lane] = (
            backends.execute_sample(
                lane, args.compiler, host, work, text_runtime=text_runtime
            )
            if lane in tools
            else dict(status="tool_unavailable")
        )
    unchanged()
    expected = case["expected"]
    if type(expected) is dict:
        if report["engine"] == "record_contracts":
            require(
                "tuple" in expected and case["exact_tuple_match"] is True,
                "missing exact tuple match",
            )
        else:
            require(case["exact_variant_match"] is True, "missing exact variant match")
        normalized = "1"
    elif row["return_type"] == "bool":
        normalized = {"true": "1", "false": "0"}[expected]
    else:
        normalized = expected
    return dict(
        schema="semaprax.exercise-backends.v1",
        authority="none",
        status=decision(lanes, normalized),
        tools=tools,
        lanes=lanes,
        source=report["source"],
        graph=report["graph"],
        receipt=review.digest(receipt),
        wrapper=review.digest(wrapped),
        wrapper_graph=review.digest(raw),
        function=args.function,
        case=args.case,
        origin=case["origin"],
        **(
            {"case_wrapper": case["wrapper"], "case_selector": case["selector"]}
            if "wrapper" in case
            else {}
        ),
        **({"fields": case["fields"]} if "fields" in case else {}),
        args=case["args"],
        exercise_interpreter=case["interpreter"],
        return_type=row["return_type"],
        expected=expected,
        normalized=normalized,
        **({"project": snapshot.project} if snapshot.binding is not None else {}),
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    names = ("compiler", "solver", "source", "receipt", "scratch", "clang", "node")
    for name in names:
        parser.add_argument("--" + name, type=Path, required=True)
    parser.add_argument("--function", required=True)
    parser.add_argument("--case", type=int, required=True)
    parser.add_argument("--execute", action="store_true", required=True)
    args = parser.parse_args()
    try:
        require(
            all(getattr(args, name).is_absolute() for name in names)
            and args.scratch.is_dir()
            and os.pathsep not in str(args.scratch.resolve()),
            "provide absolute paths and an existing scratch directory",
        )
        tempfile.tempdir = str(args.scratch.resolve())
        with tempfile.TemporaryDirectory(prefix="exercise-backends-") as directory:
            result = audit(args, Path(directory))
        sys.stdout.buffer.write(review.encode(result))
        return 0 if result["status"] == "agreed_return" else 1
    except (
        ValueError,
        KeyError,
        TypeError,
        IndexError,
        OSError,
        RecursionError,
        subprocess.TimeoutExpired,
    ) as error:
        print(f"exercise refused: {error}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    raise SystemExit(main())
