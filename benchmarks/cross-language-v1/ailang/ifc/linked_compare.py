"""Run paired static checks, replay full evidence, measure decision summaries."""

import argparse
import json
from pathlib import Path
import sys

import tiktoken

ROOT = Path(__file__).resolve().parent
sys.path.insert(0, str(ROOT))
import linked  # noqa: E402

sys.path.insert(0, str(ROOT.parents[3] / "scripts/graph_review"))
import linked_review as cli  # noqa: E402

# The question is whether slot zero can affect the selected argument.
CASES = {
    "renamed": ("linked", "gate", "gate", "data"),
    "transitive": ("linked", "transitive", "gate", "data"),
    "ignored": ("linked", "ignored", "gate", None),
    "alias": ("callbacks", "direct_alias", "constant", "data"),
    "higher-order": ("callbacks", "gate", "constant", "data"),
    "implicit-function": ("callbacks", "selected", "publish", "control"),
    "implicit-value": ("callbacks", "selected_value", "publish", "control"),
}


def measure(args):
    upstream = linked.collect(args)
    encoding = tiktoken.get_encoding("o200k_base")

    def size(data):
        return dict(
            bytes=len(data),
            tokens=len(encoding.encode(data.decode(), disallowed_special=())),
        )

    cases = ROOT / "linked-cases"
    subjects = {
        "linked": cases / "project/semaprax.toml",
        "callbacks": cases / "callbacks.spx",
    }

    def fresh():
        return {
            key: cli.checked(args.adapter, path, args.scratch)
            for key, path in subjects.items()
        }

    inputs = fresh()
    replay = fresh()
    rows = {}
    for name, run in upstream["cases"].items():
        clean = name.endswith("-clean")
        family, root, sink, mode = CASES[name.removesuffix("-clean")]
        if clean:
            mode = None
        prefix = "ifc." + family + "."
        policy = dict(
            schema="semaprax.linked-policy.v1",
            root=prefix + ("clean_" if clean else "root_") + root,
            sources=[0],
            sink=dict(function=prefix + sink, index=0),
        )
        encoded = cli.review.encode(policy)
        report = cli.evaluate(inputs[family], encoded)
        full = cli.render(report)
        brief = cli.render(cli.evaluate(replay[family], encoded), 512, full)
        decision = "deny" if mode else "no_violation"
        if (
            report["boundaries"] != 1
            or report["decision"] != decision
            or [f["mode"] for f in report["findings"]] != ([mode] if mode else [])
            or json.loads(brief)["decision"] != decision
        ):
            raise ValueError(name)
        rows[name] = dict(
            ailang="accepted" if run["expected"] else "rejected",
            check_json=size(run["result"]["stdout"].encode()),
            review=decision,
            mode=mode,
            policy=policy,
            full=size(full),
            brief=size(brief),
            receipt=cli.review.digest(full),
        )
    if len(rows) != 12:
        raise ValueError("incomplete case matrix")
    totals = {
        key: {
            metric: sum(row[key][metric] for row in rows.values())
            for metric in ("bytes", "tokens")
        }
        for key in ("check_json", "full", "brief")
    }
    batches = {}
    for family in subjects:
        names = [n for n in rows if CASES[n.removesuffix("-clean")][0] == family]
        packet = cli.review.encode(
            dict(
                schema="semaprax.linked-batch-policy.v1",
                policies=[rows[n]["policy"] for n in names],
            )
        )
        full = cli.render(cli.evaluate(inputs[family], packet))
        brief = cli.render(cli.evaluate(replay[family], packet), 512, full)
        expected = [
            [rows[n]["review"], 1, [[0, rows[n]["mode"], 1]] if rows[n]["mode"] else []]
            for n in names
        ]
        if json.loads(brief)["questions"] != expected:
            raise ValueError("batch disagrees with individual policies")
        batches[family] = dict(
            order=names,
            brief=size(brief),
            full=size(full),
            receipt=cli.review.digest(full),
        )
    for key in ("full", "brief"):
        totals["batch_" + key] = {
            metric: sum(row[key][metric] for row in batches.values())
            for metric in ("bytes", "tokens")
        }
    return dict(
        schema="semaprax.linked-comparison.v1",
        tokenizer="o200k_base",
        tiktoken=tiktoken.__version__,
        driver=linked.digest(Path(__file__)),
        upstream={k: v for k, v in upstream.items() if k != "cases"},
        probes=cli.review.digest(cli.review.encode(upstream["cases"])),
        inputs={k: v[1] for k, v in inputs.items()},
        rows=rows,
        batches=batches,
        totals=totals,
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(allow_abbrev=False)
    for name in ("adapter", "ailang", "scratch"):
        parser.add_argument("--" + name, type=Path, required=True)
    args = parser.parse_args()
    if not all(p.is_absolute() for p in vars(args).values()):
        parser.error("absolute paths required")
    sys.stdout.buffer.write(cli.review.encode(measure(args)))
