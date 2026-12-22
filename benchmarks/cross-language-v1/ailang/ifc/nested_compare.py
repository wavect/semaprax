"""Compare static structured-flow decisions and reproduce packet costs."""

import argparse
import json
from pathlib import Path
import sys

import tiktoken

ROOT = Path(__file__).resolve().parent
sys.path.insert(0, str(ROOT))
sys.path.insert(0, str(ROOT.parents[3] / "scripts/graph_review"))
import nested  # noqa: E402
import linked_review as cli  # noqa: E402
import linked_matrix as matrix  # noqa: E402

DATA = {
    "declared-private",
    "forward-private",
    "copy",
    "position-swapped",
    "repeat",
    "rebuild-private",
}
CLEAR = {
    "declared-public",
    "sibling-record",
    "forward-public",
    "overwrite",
    "position-matched",
    "rebuild-public",
}


def question(name):
    path = [{"field": "nested.outer.inner"}, {"field": "nested.inner.private"}]
    source = dict(index=0, path=path)
    sink = dict(kind="argument", function="nested.gate", index=0, require_visit=True)
    if name.startswith(("position-", "rebuild-")):
        sink = dict(
            kind="argument",
            function="nested.take",
            index=0,
            require_visit=True,
            path=[
                {"field": "nested.outer.inner"},
                {
                    "field": "nested.inner.public"
                    if name in CLEAR
                    else "nested.inner.private"
                },
            ],
        )
    return dict(
        schema="semaprax.linked-policy.v2",
        root="nested.probe_" + name.replace("-", "_"),
        sources=[source],
        sink=sink,
    )


def measure(args):
    upstream = nested.collect(args)
    require = cli.require
    require(set(upstream["cases"]) == DATA | CLEAR, "incomplete matrix")
    encoding = tiktoken.get_encoding("o200k_base")

    def cost(raw):
        return dict(
            bytes=len(raw),
            tokens=len(encoding.encode(raw.decode(), disallowed_special=())),
        )

    def fresh():
        return cli.checked(
            args.adapter, ROOT / "nested.spx", args.scratch, structured=True
        )

    inputs = fresh()
    replay = fresh()
    rows = {}
    policies = []
    answers = []
    for name, run in upstream["cases"].items():
        policy = question(name)
        policies.append(policy)
        raw = cli.review.encode(policy)
        report = cli.evaluate(inputs, raw)
        full = cli.render(report)
        brief = cli.render(cli.evaluate(replay, raw), 512, full)
        mode = "data" if name in DATA else None
        visits = 2 if name == "repeat" else 1
        decision = "deny" if mode else "no_violation"
        counts = [[0, mode, 1]] if mode else []
        expected = [decision, visits, counts]
        answers.append(expected)
        record = json.loads(brief)
        require(
            [record["decision"], record["boundaries"], record["counts"]] == expected,
            name,
        )
        require(
            [report["decision"], report["boundaries"], cli.counts(report)] == expected,
            name,
        )
        rows[name] = dict(
            ailang="accepted" if run["result"]["exit"] == 0 else "rejected",
            review=decision,
            mode=mode,
            boundaries=visits,
            policy=policy,
            check_json=cost(run["result"]["stdout"].encode()),
            full=cost(full),
            brief=cost(brief),
            receipt=cli.review.digest(full),
        )
    packet = cli.review.encode(
        dict(schema="semaprax.linked-batch-policy.v2", policies=policies)
    )
    full = cli.render(cli.evaluate(inputs, packet))
    brief = cli.render(cli.evaluate(replay, packet), 1024, full)
    require(
        json.loads(brief)["questions"] == answers
        and json.loads(brief)["decision"] == "deny",
        "packet disagrees with individual reviews",
    )
    totals = {
        key: {m: sum(r[key][m] for r in rows.values()) for m in ("bytes", "tokens")}
        for key in ("check_json", "full", "brief")
    }
    totals.update(batch_full=cost(full), batch_brief=cost(brief))
    # The return of replace has four leaves, each checked against nine
    # input leaves. Verify the compact counts independently of the renderer.
    spec = dict(
        schema="semaprax.linked-matrix-policy.v1",
        root="nested.replace",
        sink=dict(kind="return"),
        require_visit=True,
    )
    raw = cli.review.encode(spec)
    expanded = cli.review.encode(matrix.derive(inputs[0], spec))
    first = matrix.matrix(inputs, raw)
    second = matrix.matrix(replay, raw)
    complete = matrix.render(first)
    compact = matrix.render(first, True)
    matrix.render(second, prior=complete)
    matrix.render(second, True, prior=compact)
    parsed = json.loads(compact)
    require(
        len(parsed["sources"]) == 9 and len(parsed["questions"]) == 4,
        "matrix dimensions",
    )
    for i, (q, row) in enumerate(
        zip(first["report"]["questions"], parsed["questions"], strict=True)
    ):
        require(q["policy"]["sources"] == parsed["sources"], "source order")
        require(row[0] == q["policy"]["sink"] and row[1] == 1, "sink visits")
        expected = [
            [0, "control", 1],
            [1, "control", 1],
            [5, "control", 1],
            [5 + i, "data", 1],
        ]
        require(row[2] == expected and cli.counts(q) == expected, "matrix counts")
    inventory = dict(
        policy=spec,
        input=cost(raw),
        expanded=cost(expanded),
        full=cost(complete),
        compact=cost(compact),
        result=parsed,
        tool=first["program_digest"],
    )
    return dict(
        schema="semaprax.nested-comparison.v1",
        tokenizer="o200k_base",
        tiktoken=tiktoken.__version__,
        driver=nested.digest(Path(__file__)),
        upstream={k: v for k, v in upstream.items() if k != "cases"},
        probes=cli.review.digest(cli.review.encode(upstream["cases"])),
        inputs=inputs[1],
        order=list(rows),
        rows=rows,
        totals=totals,
        matrix=inventory,
        receipt=cli.review.digest(full),
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(allow_abbrev=False)
    for name in ("adapter", "ailang", "scratch"):
        parser.add_argument("--" + name, type=Path, required=True)
    args = parser.parse_args()
    if not all(p.is_absolute() for p in vars(args).values()):
        parser.error("absolute paths required")
    sys.stdout.buffer.write(cli.review.encode(measure(args)))
