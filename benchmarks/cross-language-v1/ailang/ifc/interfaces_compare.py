"""Cross-check imported return dependencies and measure ordered decisions."""

import argparse
from pathlib import Path
import sys

import tiktoken

ROOT = Path(__file__).resolve().parent
sys.path.insert(0, str(ROOT))
sys.path.insert(0, str(ROOT.parents[3] / "scripts/graph_review"))
import interfaces  # noqa: E402
import linked_labels as labels  # noqa: E402

review = labels.review
require = labels.require
PROJECT = ROOT / "interfaces-project/semaprax.toml"


def measure(args):
    encodings = {
        name: tiktoken.get_encoding(name) for name in ("cl100k_base", "o200k_base")
    }

    def cost(raw):
        return dict(
            bytes=len(raw),
            **{k: len(e.encode_ordinary(raw.decode())) for k, e in encodings.items()},
        )

    def total(messages):
        costs = [cost(msg) for msg in messages]
        return {key: sum(row[key] for row in costs) for key in costs[0]}

    upstream = interfaces.collect(args)
    cases = upstream.pop("cases")
    require(cases.keys() == interfaces.POLICIES.keys(), "case drift")
    summaries = {row["iface"]["stdout"] for row in cases.values()}
    require(len(summaries) == 1, "interface drift")
    iface = summaries.pop().encode()
    exports = {f["name"]: f for f in review.decode(iface)["funcs"]}
    names = ["first", "second", "discard", "forward", "choose"]
    shared = exports["first"]["ifc"]
    require(
        all(
            exports[n]["ifc"] == shared
            and exports[n]["type"] == exports["first"]["type"]
            for n in names
        ),
        "distinct upstream summaries",
    )
    require(
        exports["fromInbox"]["ifc"]["return"]["constants"] == ["email"], "missing label"
    )

    def fresh():
        return labels.linked.checked(
            args.adapter, PROJECT, args.scratch, structured=True, interfaces=True
        )

    checked = fresh()
    specs = []
    for root, gate, idx, mode in interfaces.POLICIES.values():
        sink = dict(kind="argument", function=gate, index=0)
        desc = labels.describe(checked[0], root, sink)
        spec = desc["template"]
        require(
            desc["interface"]["sources"] == [dict(index=0), dict(index=1)]
            and desc["interface"]["sinks"] == [sink],
            "unexpected axes",
        )
        spec["labels"] = [["email"] if i == idx else [] for i in range(2)]
        spec["allow"] = [dict(data=[], control=[])]
        specs.append(spec)
    raw = review.encode(dict(schema=labels.BATCH, policies=specs))
    batch = labels.compare(labels.analyze_input(checked, raw))
    full = labels.render(batch)
    compact = labels.render(batch, True)
    repeated = labels.compare(labels.analyze_input(fresh(), raw))
    labels.render(repeated, prior=full)
    labels.render(repeated, True, prior=compact)
    rows = []
    singles = []
    for (name, (root, gate, idx, mode)), item, brief in zip(
        interfaces.POLICIES.items(),
        batch["rows"],
        review.decode(compact)["rows"],
        strict=True,
    ):
        actual = item["after"]["evaluation"]
        expected = [[0, idx, mode, "email", 1, False]] if mode else []
        require(
            actual["routes"] == expected
            and actual["visits"] == [1]
            and item["decision"] == ("deny" if mode else "no_violation"),
            name,
        )
        require(
            brief[1] == [[1], len(expected), [r[:-1] for r in expected]],
            "compact drift",
        )
        modules = item["after"]["trace"]["modules"]
        require(
            modules[root] == "ifc.interfaces.probes"
            and modules[gate] == "ifc.interfaces.lib",
            "project provenance",
        )
        case = cases[name]
        output = case["result"]["stdout"].encode()
        if not case["passed"]:
            require(
                "imported function lib.gate"
                in review.decode(output)["errors"][0]["message"],
                "wrong rejecting boundary",
            )
        rows.append(
            dict(
                name=name,
                upstream="accept" if case["passed"] else "reject",
                review=item["decision"],
                mode=mode,
                check=cost(output),
            )
        )
        singles.append(labels.render(item, True))
    return dict(
        schema="semaprax.linked-interfaces-comparison.v1",
        authority="none",
        driver=review._file_digest(Path(__file__)),
        upstream=upstream,
        cases=rows,
        identical_ifc=names,
        summary=shared,
        upstream_inputs_and_outputs=review.digest(review.encode(cases)),
        iface=review.digest(iface),
        project=checked[1],
        tools=labels.tools(),
        policy=review.digest(raw),
        receipt=review.digest(full),
        compact=review.decode(compact),
        tokenizer_version=tiktoken.__version__,
        costs=dict(
            upstream_interface=cost(iface),
            upstream_checks=total(
                case["result"]["stdout"].encode() for case in cases.values()
            ),
            batch_policy=cost(raw),
            full=cost(full),
            individual_compact=total(singles),
            batch_compact=cost(compact),
        ),
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(allow_abbrev=False)
    for name in ("adapter", "scratch", "ailang"):
        parser.add_argument("--" + name, type=Path, required=True)
    sys.stdout.buffer.write(review.encode(measure(parser.parse_args())))
