"""Recompute retained results and compare independent sessions without timing thresholds."""

import copy
import importlib.util
import json
from pathlib import Path
import statistics
import unittest

HERE = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location("navigation_tokens", HERE / "tokens.py")
tokens = importlib.util.module_from_spec(spec)
spec.loader.exec_module(tokens)
n = tokens.n
require = n.require


def read(name):
    return json.loads(
        (HERE / (name + ".json")).read_bytes(), object_pairs_hook=n.m.ladder.unique
    )


def totals(traffic):
    for record in traffic.values():
        frames = record["frames"]
        require(record["messages"] == len(frames), "message count drift")
        for key in ("bytes", *n.m.PINNED_TOKENIZERS):
            require(
                sum(f[key] for f in frames) == record["totals"][key], "traffic drift"
            )


def verify(language, doc):
    sources = n.fixtures(language)
    fresh = doc["fresh"]
    require(
        doc["source_sha256"] == [n.m.sha(s) for s in sources]
        and fresh["source_sha256"] == doc["source_sha256"][1],
        "source drift",
    )
    require(
        len(doc["query_frames"]) == 16
        and len(doc["observations"]) == 2
        and len(doc["raw"]) == 4,
        "incomplete queries",
    )
    totals(fresh["traffic"])
    totals(doc["traffic"])
    per_state = ("definition", "references", "from_call", "uses_only")
    for i, stage in enumerate(doc["observations"] + [fresh["observations"]]):
        slots = n.sites(sources[min(i, 1)], "score" if i == 0 else "estimate")
        require(set(stage) == set(per_state), "missing query kind")
        for kind, expected in zip(
            per_state, (slots[:1], slots, slots, slots[1:]), strict=True
        ):
            result = stage[kind]
            locations = [
                {"uri": v["document"], "range": v["range"]} for v in result["actual"]
            ]
            answer = n.assess(locations, "same", expected, language)
            require(
                result == dict(**answer, unsupported=False),
                "navigation observation drift",
            )
    for kind in per_state:
        same = doc["observations"][1][kind] == fresh["observations"][kind]
        require(
            same == fresh["warm_matches_fresh"][kind]
            and (same or language == "ailang"),
            "cold control drift",
        )
    for i, packet in enumerate(doc["query_frames"]):
        stage = i // 8
        sent = i + 3 + stage * (2 if language == "ailang" else 1)
        received = i + 2 + stage
        require(
            packet["request"] == doc["traffic"]["sent_wire"]["frames"][sent]
            and packet["response"]
            == doc["traffic"]["received_wire"]["frames"][received],
            "query binding drift",
        )
    for i, stage in enumerate(doc["median_ns"]):
        for kind in per_state:
            require(
                stage[kind]
                == [
                    statistics.median(r["times"][i][kind][j] for r in doc["raw"])
                    for j in range(2)
                ],
                "timing drift",
            )


class Receipts(unittest.TestCase):
    def test_locations_traffic_and_replay(self):
        runs = [read("local"), read("replay")]
        for run in runs:
            for language, doc in run["languages"].items():
                verify(language, doc)
                doc.pop("raw")
                doc.pop("median_ns")
        self.assertEqual(*runs)

    def test_mutations(self):
        original = read("local")["languages"]["semaprax"]
        for mutate in (
            lambda v: v["fresh"].update(source_sha256="stale"),
            lambda v: v["observations"][1]["from_call"]["actual"].pop(),
            lambda v: v["fresh"]["warm_matches_fresh"].update(definition=False),
            lambda v: v["traffic"]["received_wire"]["totals"].update(bytes=0),
            lambda v: v["query_frames"].pop(),
            lambda v: v["median_ns"][1]["definition"].__setitem__(0, 0),
        ):
            candidate = copy.deepcopy(original)
            mutate(candidate)
            with self.assertRaises(ValueError):
                verify("semaprax", candidate)

    def test_delta_and_charge(self):
        receipt = read("tokens")
        sources = tokens.fixtures()
        self.assertEqual(receipt["source_sha256"], [n.m.sha(v) for v in sources])
        results = receipt["results"]
        tokens.validate_results(
            *sources,
            receipt["legend"],
            results["initial"],
            results["unchanged"],
            results["changed"],
            results["final"],
        )
        totals(receipt["full_session"])
        for row in receipt["traffic"].values():
            for key, amount in row["combined"].items():
                self.assertEqual(row["request"][key] + row["response"][key], amount)

    def test_launch_pairs(self):
        runs = [read("startup"), read("startup-replay")]
        for run in runs:
            self.assertEqual(run["previous_commit"], read("previous")["commit"])
            editor = run["current_editor"]
            self.assertEqual(run["source_sha256"], editor["source_sha256"]["semaprax"])
            for name in ("semaprax", "incremental"):
                self.assertEqual(
                    run["diagnostics_sha256"],
                    editor["wire_sha256"][name]["received"][1:-1],
                )
            self.assertEqual(len(run["diagnostics_sha256"]), 32)
            pairs = run.pop("paired")
            for variant, median in run.pop("median_first_ns").items():
                self.assertEqual(len(pairs[variant]), 6)
                times = []
                for sample in pairs[variant]:
                    self.assertEqual(len(sample["frames_ns"]), 32)
                    self.assertEqual(sample["first_ns"], sample["frames_ns"][0])
                    times.append(sample["first_ns"])
                self.assertEqual(median, statistics.median(times))
            raw = editor.pop("wall_ns")
            first = editor.pop("median_first_ns")
            updates = editor.pop("median_update_ns")
            editor.pop("total_wall_ns")
            for name, series in raw.items():
                self.assertEqual(len(series), 4)
                self.assertEqual(
                    [first[name], *updates[name]],
                    [statistics.median(v) for v in zip(*series, strict=True)],
                )
        self.assertEqual(*runs)
