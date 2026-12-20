"""Recount canonical replies from two local preview studies with lossless packing."""

import argparse
from pathlib import Path
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
import incremental_costs
from incremental_costs import edit, m, require, trial

sys.path.insert(0, str(edit.REVIEW))
import preview_wire


def costs(counter, compact, vera, expected, reference):
    raw = edit.wire(compact)
    packed = preview_wire.pack(raw)
    require(preview_wire.unpack(packed) == raw, "lossy packed preview")
    result = {
        key: m.k.cost(counter, data)
        for key, data in (
            ("compact", raw),
            ("packed", packed),
            ("vera", edit.wire(vera)),
        )
    }
    require(
        result["compact"] == expected[reference] and result["vera"] == expected["vera"],
        "captured response costs changed",
    )
    return result


def totals(rows):
    return {
        form: {
            unit: sum(row[form][unit] for row in rows.values())
            for unit in ("bytes", *m.k.PINNED_TOKENIZERS)
        }
        for form in ("compact", "packed", "vera")
    }


def single_study(counter, capture, tokenizers):
    require(
        capture["schema"] == "semaprax.vera-edit-trial.v1"
        and capture["authority"] == "none"
        and capture["tokenizers"] == tokenizers
        and set(capture["edits"]) == set(edit.EDITS),
        "unexpected edit study",
    )
    for language in ("semaprax", "vera"):
        require(
            capture["sources"][language]
            == {k: m.k.cost(counter, v) for k, v in edit.fixtures(language).items()},
            "edit source drift",
        )
    rows = {}
    for key, pair in edit.EDITS.items():
        item = capture["edits"][key]
        require(
            (item["before"], item["after"]) == pair
            and item["semaprax"]["full"] == item["costs"]["full"]["sha256"],
            "edit pair or receipt drift",
        )
        rows[key] = costs(
            counter, item["semaprax"], item["vera"], item["costs"], "compact"
        )
    total = totals(rows)
    for form in ("compact", "vera"):
        require(total[form] == capture["totals"][form], "edit total drift")
    return dict(order=list(rows), edits=rows, totals=total)


def multi_study(counter, capture, reference):
    order = capture["order"]
    require(
        capture["authority"] == "none"
        and all(
            set(capture[name]["edits"]) == set(order)
            for name in ("incremental", "baseline_only", "vera")
        ),
        "unexpected incremental inventory",
    )
    for language in ("semaprax", "vera"):
        require(
            capture["sources"][language]
            == {k: m.k.sha256(v) for k, v in trial.sources(language).items()},
            "incremental source drift",
        )
    rows = {
        key: costs(
            counter,
            capture["incremental"]["edits"][key]["compact"],
            capture["vera"]["edits"][key]["reply"],
            reference["edits"][key],
            "semaprax",
        )
        for key in order
    }
    total = totals(rows)
    require(
        total["compact"] == reference["totals"]["semaprax"]
        and total["vera"] == reference["totals"]["vera"],
        "incremental total drift",
    )
    return dict(
        order=order,
        edits=rows,
        totals=total,
        excluding_spacing=totals({k: v for k, v in rows.items() if k != "spacing"}),
    )


def run():
    here = edit.HERE
    pair = [here / f"incremental-{name}.json" for name in ("local", "replay")]
    prior = here / "incremental-costs.json"
    original = here / "edit-local.json"
    inputs = [original, *pair, prior]
    files = [
        Path(__file__).resolve(),
        Path(sys.executable),
        *(
            Path(mod.__file__).resolve()
            for mod in (preview_wire, incremental_costs, trial, edit, m, m.k)
        ),
        here.parent / "repair_context/common.py",
        here.parent / "kodo/source_packet.py",
        here.parent / "ailang/transfer/local.json",
    ]

    def bind(paths):
        return {p.name: m.file_hash(p) for p in paths}

    identities, tools = bind(inputs), bind(files)
    # The existing audit checks both captures for agreement outside timings,
    # plus baseline-only equivalence, full receipt digests and tokenizer pins.
    reference = incremental_costs.calculate(pair)
    require(edit.wire(reference) == prior.read_bytes(), "incremental costs changed")
    counter = m.k.TokenCounter()
    tokenizers = [counter.identity(t) for t in m.k.PINNED_TOKENIZERS]
    require(tokenizers == reference["tokenizers"], "tokenizer drift")
    single = single_study(counter, m.decode(original.read_bytes()), tokenizers)
    multi = multi_study(counter, m.decode(pair[0].read_bytes()), reference)
    require(bind(inputs) == identities and bind(files) == tools, "input or tool drift")
    return dict(
        schema="semaprax.packed-preview-trial.v1",
        authority="none",
        inputs=identities,
        tools=tools,
        tokenizers=tokenizers,
        single=single,
        multi=multi,
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--verify", type=Path)
    args = parser.parse_args()
    prior = args.verify.read_bytes() if args.verify else None
    wire = edit.wire(run())
    require(prior is None or prior == wire, "packed response costs changed")
    sys.stdout.buffer.write(wire)
