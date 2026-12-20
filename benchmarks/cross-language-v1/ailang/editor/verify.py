"""Recompute the reported timing aggregates and compare ordered evidence."""

import argparse
import importlib.util
import json
from pathlib import Path
import statistics

HERE = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location("editor", HERE / "measure.py")
e = importlib.util.module_from_spec(spec)
spec.loader.exec_module(e)
require = e.require
LANES = ("ailang", "save_cached", "semaprax", "incremental")
TIMES = {"wall_ns", "total_wall_ns", "median_first_ns", "median_update_ns"}


def read(path):
    data = path.read_bytes()
    require(len(data) < 1 << 20, "unexpected receipt size")
    return json.loads(data, object_pairs_hook=e.m.ladder.unique)


def summarize(doc):
    require(doc["schema"] == "semaprax.editor-latency.v1", "unexpected schema")
    require(
        doc["source_sha256"]
        == read(HERE.parent / "feedback/local.json")["source_sha256"],
        "source drift",
    )
    require(
        all(set(doc[key]) == set(LANES) for key in [*TIMES, "wire_sha256"])
        and set(doc["traffic"]["lanes"]) == set(LANES),
        "missing lane",
    )
    result = {}
    for lane in LANES:
        timing = doc["wall_ns"][lane]
        totals = doc["total_wall_ns"][lane]
        require(len(timing) == len(totals) == 4, "pass count")
        for trial, total in zip(timing, totals, strict=True):
            require(
                len(trial) == 32
                and all(type(t) is int and t > 0 for t in trial)
                and type(total) is int
                and sum(trial) <= total,
                "incomplete or inconsistent timing",
            )
        first = statistics.median(t[0] for t in timing)
        updates = [statistics.median(t[i] for t in timing) for i in range(1, 32)]
        require(
            doc["median_first_ns"][lane] == first
            and doc["median_update_ns"][lane] == updates,
            "timing summary drift",
        )
        wire = doc["wire_sha256"][lane]
        traffic = doc["traffic"]["lanes"][lane]
        expected = 67 if lane in LANES[:2] else 36
        require(
            len(wire["sent"]) == expected and len(wire["received"]) == 34,
            "missing messages",
        )
        require(
            traffic["sent"]["messages"] == expected
            and traffic["received"]["messages"] == 34
            and traffic["diagnostics"]["messages"] == 32,
            "message count drift",
        )
        for unit in ("bytes", "o200k_base", "cl100k_base"):
            require(
                traffic["total"][unit]
                == traffic["sent"][unit] + traffic["received"][unit],
                "cost drift",
            )
        result[lane] = dict(
            first_ns=first,
            warm_ns=statistics.median(x for t in timing for x in t[1:]),
            sum_ns=statistics.median(sum(t) for t in timing),
            wall_ns=statistics.median(totals),
        )
    for one, other in (LANES[:2], LANES[2:]):
        require(
            doc["wire_sha256"][one]["received"]
            == doc["wire_sha256"][other]["received"],
            "response drift",
        )
    return result


def compare(original, replay):
    observed = [summarize(doc) for doc in (original, replay)]

    def stable(doc):
        return {key: value for key, value in doc.items() if key not in TIMES}

    require(
        stable(original) == stable(replay),
        "tools, inputs, traffic or ordered wire drift",
    )
    return observed


def startup(doc, launch):
    require(
        launch["schema"] == "semaprax.editor-startup.v1"
        and launch["commit"] == read(HERE / "baseline.json")["commit"],
        "baseline drift",
    )
    require(
        launch["diagnostics"] == doc["wire_sha256"]["incremental"]["received"][1:-1],
        "startup diagnostic drift",
    )
    require(
        launch["tools"]["compiler"] == doc["tools"]["compiler"]
        and launch["tools"]["helper"] == doc["tools"]["driver"],
        "startup tool drift",
    )
    for key in ("current", "previous"):
        values = launch["first_ns"][key]
        require(
            len(values) == 6
            and all(type(t) is int and t > 0 for t in values)
            and statistics.median(values) == launch["median_first_ns"][key],
            "startup timing drift",
        )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--replay", type=Path, default=HERE / "replay.json")
    args = parser.parse_args()
    original = read(HERE / "local.json")
    startup(original, read(HERE / "startup.json"))
    print(json.dumps(compare(original, read(args.replay)), sort_keys=True, indent=2))
