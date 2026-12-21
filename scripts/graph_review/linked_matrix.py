"""Derive and replay bounded structured linked-flow matrices."""

import argparse
from pathlib import Path
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
import linked_review as linked  # noqa: E402

review = linked.review
require = linked.require


def leaves(types, name, path=()):
    if name == "scalar":
        yield (
            {}
            if not path
            else (dict(path[0]) if len(path) == 1 else {"path": list(path)})
        )
        return
    require(
        name in types and len(path) < linked.structures.MAX_LEVELS,
        "invalid aggregate shape",
    )
    row = types[name]
    mapping = row.get("field_types", {})
    if row["kind"] == "record":
        entries = [({"field": f}, f) for f in sorted(row["fields"])]
    else:
        require(row["kind"] == "variant", "invalid shape")
        entries = [({"tag": True}, None)] + [
            ({"case": c, "field": f}, f)
            for c in sorted(row["cases"])
            for f in sorted(row["cases"][c])
        ]
    # Even an empty record repeated many times can expand exponentially.
    # An empty branch has no selectable leaf and cannot form a full matrix.
    require(entries, "empty record in signature")
    for selector, field in entries:
        child = mapping.get(field, "scalar")
        yield from leaves(types, child, path + (selector,))


def derive(doc, policy):
    linked.structures.inventory(doc["types"])
    require(
        type(policy) is dict
        and set(policy)
        <= {"schema", "root", "sink", "require_visit", "max_sources", "max_questions"}
        and {"schema", "root", "sink"} <= set(policy),
        "invalid matrix policy",
    )
    require(
        policy["schema"] == "semaprax.linked-matrix-policy.v1", "invalid matrix schema"
    )
    max_sources = policy.get("max_sources", 16)
    max_questions = policy.get("max_questions", 64)
    require(
        type(max_sources) is int
        and 0 < max_sources <= 16
        and type(max_questions) is int
        and 0 < max_questions <= 64,
        "invalid matrix limits",
    )
    visit = policy.get("require_visit", False)
    require(type(visit) is bool, "invalid visit requirement")
    functions = {f["id"]: f for f in doc["functions"]}
    require(
        len(functions) == len(doc["functions"]) and policy["root"] in functions,
        "invalid root",
    )
    root = functions[policy["root"]]
    sink = policy["sink"]
    require(type(sink) is dict, "invalid sink")
    if sink == {"kind": "return"}:
        typ = root["result"]
    else:
        require(
            set(sink) == {"kind", "function", "index"}
            and sink["kind"] == "argument"
            and sink["function"] in functions,
            "invalid sink",
        )
        params = functions[sink["function"]]["param_types"]
        require(
            type(sink["index"]) is int and 0 <= sink["index"] < len(params),
            "invalid sink index",
        )
        typ = params[sink["index"]]
    sources = []
    for index, name in enumerate(root["param_types"]):
        for selector in leaves(doc["types"], name):
            sources.append({"index": index, **selector})
            require(len(sources) <= max_sources, "source limit")
    require(sources, "no source leaves")
    questions = []
    size = 0
    for selector in leaves(doc["types"], typ):
        questions.append(
            dict(
                schema="semaprax.linked-policy.v2",
                root=policy["root"],
                sources=sources,
                sink={**sink, **selector, "require_visit": visit},
            )
        )
        require(len(questions) <= max_questions, "question limit")
        size += len(review.encode(questions[-1]))
        require(size <= linked.MAX_POLICY, "derived policy size limit")
    require(questions, "no sink leaves")
    packet = dict(schema="semaprax.linked-batch-policy.v2", policies=questions)
    require(
        len(review.encode(packet)) <= linked.MAX_POLICY, "derived policy size limit"
    )
    return packet


def matrix(checked, raw):
    policy = review.decode(raw, linked.MAX_POLICY)
    packet = derive(checked[0], policy)
    report = linked.evaluate(checked, review.encode(packet))
    return dict(
        schema="semaprax.linked-matrix.v1",
        authority="none",
        policy=policy,
        policy_digest=review.digest(raw),
        program_digest=review._file_digest(Path(__file__)),
        report=report,
    )


def render(full_report, compact=False, limit=None, prior=None):
    full = review.encode(full_report)
    require(len(full) <= review.MAX_REPORT, "report size limit")
    data = full
    if compact:
        report = full_report["report"]
        sources = report["questions"][0]["policy"]["sources"]
        rows = []
        for q in report["questions"]:
            require(q["policy"]["sources"] == sources, "source order changed")
            rows.append([q["policy"]["sink"], q["boundaries"], linked.counts(q)])
        data = review.encode(
            dict(
                schema="semaprax.linked-matrix-compact.v1",
                authority="none",
                full_digest=review.digest(full),
                decision=report["decision"],
                sources=sources,
                questions=rows,
            )
        )
        require(len(data) <= review.MAX_REPORT, "compact size limit")
    if limit is not None:
        require(
            type(limit) is int
            and 0 < limit <= review.MAX_REPORT
            and len(data) <= limit,
            "byte limit",
        )
    if prior is not None:
        require(data == prior, "replay mismatch")
    return data


def run(args):
    require(args.policy.is_absolute(), "expected absolute policy")
    raw = review.read(args.policy, linked.MAX_POLICY)
    before = review._file_digest(Path(__file__))
    checked = linked.checked(args.adapter, args.source, args.scratch, structured=True)
    result = matrix(checked, raw)
    require(
        raw == review.read(args.policy, linked.MAX_POLICY)
        and before == review._file_digest(Path(__file__)),
        "policy or matrix tool drift",
    )
    prior = None
    if args.verify:
        require(args.verify.is_absolute(), "expected absolute receipt")
        prior = review.read(args.verify, review.MAX_REPORT)
    return render(result, args.compact, args.max_bytes, prior), result["report"][
        "decision"
    ] == "deny"


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("adapter", "source", "scratch", "policy", "verify"):
        parser.add_argument(
            "--" + name, type=Path, required=name != "verify", action=linked.Once
        )
    parser.add_argument("--compact", action="store_true")
    parser.add_argument("--max-bytes", type=int, action=linked.Once)
    args = parser.parse_args(argv)
    try:
        data, denied = run(args)
    except (
        ValueError,
        OSError,
        subprocess.SubprocessError,
        KeyError,
        TypeError,
        RecursionError,
    ) as error:
        print(f"linked matrix refused: {error}", file=sys.stderr)
        return 2
    sys.stdout.buffer.write(data)
    return int(denied)


if __name__ == "__main__":
    sys.exit(main())
