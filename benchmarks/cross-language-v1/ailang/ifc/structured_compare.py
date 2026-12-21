"""Compare static structured-flow decisions and reproduce packet costs."""

import argparse
import json
from pathlib import Path
import sys

import tiktoken

ROOT = Path(__file__).resolve().parent
sys.path.insert(0, str(ROOT))
sys.path.insert(0, str(ROOT.parents[3] / "scripts/graph_review"))
import structured  # noqa: E402
import linked_review as cli  # noqa: E402

DATA = {
    "record-private",
    "record-forward-private",
    "declared-private",
    "update-copy",
    "sink-position-swapped",
    "variant-private",
}
CONTROL = {"variant-secret-tag", "payload-guard"}
CLEAR = {
    "record-public",
    "record-forward-public",
    "declared-public",
    "update-overwrite",
    "sink-position-matched",
    "variant-public",
    "variant-clean-tag",
    "clean-guard",
}


def question(name):
    source = dict(index=0)
    if name.startswith("declared-"):
        source["field"] = "ifc.pair.private_value"
    sink = dict(kind="argument", function="ifc.gate", index=0, require_visit=True)
    if name.startswith("sink-position-"):
        sink.update(function="ifc.record_gate", field="ifc.pair.private_value")
    return dict(
        schema="semaprax.linked-policy.v2",
        root="ifc.probe_" + name.replace("-", "_"),
        sources=[source],
        sink=sink,
    )


def measure(args):
    upstream = structured.collect(args)
    require = cli.require
    require(set(upstream["cases"]) == DATA | CONTROL | CLEAR, "incomplete matrix")
    encoding = tiktoken.get_encoding("o200k_base")

    def cost(raw):
        return dict(
            bytes=len(raw),
            tokens=len(encoding.encode(raw.decode(), disallowed_special=())),
        )

    def fresh():
        return cli.checked(
            args.adapter, ROOT / "structured.spx", args.scratch, structured=True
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
        mode = "data" if name in DATA else "control" if name in CONTROL else None
        visits = 2 if name.endswith("-tag") else 1
        decision = "deny" if mode else "no_violation"
        counts = [[0, mode, visits]] if mode else []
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
    return dict(
        schema="semaprax.structured-comparison.v1",
        tokenizer="o200k_base",
        tiktoken=tiktoken.__version__,
        driver=structured.digest(Path(__file__)),
        upstream={k: v for k, v in upstream.items() if k != "cases"},
        probes=cli.review.digest(cli.review.encode(upstream["cases"])),
        inputs=inputs[1],
        order=list(rows),
        rows=rows,
        totals=totals,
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
