"""Validate retained module, neighborhood-cost and startup receipts."""

import copy
import importlib.util
import json
from pathlib import Path
import statistics
import unittest

HERE = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location("modules_measure", HERE / "measure.py")
m = importlib.util.module_from_spec(spec)
spec.loader.exec_module(m)
require = m.require


def read(name):
    return json.loads(
        (HERE / (name + ".json")).read_bytes(), object_pairs_hook=m.m.ladder.unique
    )


def totals(traffic):
    require(set(traffic) == {"sent_wire", "received_wire"}, "traffic directions")
    for record in traffic.values():
        frames = record["frames"]
        require(record["messages"] == len(frames), "message count drift")
        for key in ("bytes", *m.m.PINNED_TOKENIZERS):
            require(
                sum(frame[key] for frame in frames) == record["totals"][key],
                "traffic drift",
            )


def ordered_subset(needles, haystack):
    start = 0
    for needle in needles:
        while start < len(haystack) and haystack[start] != needle:
            start += 1
        require(start < len(haystack), "unbound query frame")
        start += 1


def verify(language, doc):
    states = m.fixtures(language)
    require(
        doc["source_sha256"] == [[m.m.sha(s) for s in state] for state in states],
        "source drift",
    )
    mode = "unsaved" if language == "ailang" else "short"
    extra = {mode}
    require(
        set(doc["phases"]) == {"initial", "changed", "fresh_final"} | extra
        and set(doc["sessions"]) == {"edited", "fresh_final"} | extra,
        "phase drift",
    )
    uris = ("urn:provider", "urn:consumer")
    cases = [
        ("initial", states[0], "score"),
        ("changed", states[1], "estimate"),
        ("fresh_final", states[1], "estimate"),
    ]
    cases.append((mode, states[1], "estimate"))
    if mode == "short":
        require(
            doc["phases"]["short"]["observations"]
            == doc["phases"]["changed"]["observations"],
            "short URI drift",
        )
    for label, state, name in cases:
        stage = doc["phases"][label]
        require(
            set(stage["observations"]) == {"definition", "references"}, "query drift"
        )
        for kind, answer in stage["observations"].items():
            actual = [
                {
                    "uri": {
                        "provider": uris[0],
                        "consumer": uris[1],
                        "other": "urn:other",
                    }[row["document"]],
                    "range": row["range"],
                }
                for row in answer["actual"]
            ]
            checked = m.assess(actual, kind, language, uris, state, name)
            unsupported = answer["unsupported"]
            require(
                type(unsupported) is bool
                and (not unsupported or language == "ailang" and not actual)
                and answer == dict(**checked, unsupported=unsupported),
                "location drift",
            )
    require(
        doc["changed_matches_fresh"]
        == (
            doc["phases"]["changed"]["observations"]
            == doc["phases"]["fresh_final"]["observations"]
        ),
        "fresh comparison drift",
    )
    for label in doc["sessions"]:
        session = doc["sessions"][label]
        totals(session["traffic"])
        frames = session["query_frames"]
        require(
            len(frames) == (4 if label == "fresh_final" else 8), "query count drift"
        )
        ordered_subset(
            [v["request"] for v in frames], session["traffic"]["sent_wire"]["frames"]
        )
        ordered_subset(
            [v["response"] for v in frames],
            session["traffic"]["received_wire"]["frames"],
        )
        require(len(session["raw"]) == 4, "trial count drift")
        diagnostics = session["diagnostics"]
        if language == "semaprax":
            want = [
                ("open", "provider", [3]),
                ("complete", "provider", []),
                ("complete", "consumer", []),
            ]
            if label != "fresh_final":
                want += [("change", "provider", []), ("change", "consumer", [])]
            require(
                [(v["stage"], v["document"], v["severity"]) for v in diagnostics]
                == want,
                "publication drift",
            )
        require(
            type(diagnostics) is list
            and all(
                row["count"] == len(row["severity"])
                and all(v in (1, 2, 3, 4) for v in row["severity"])
                for row in diagnostics
            ),
            "diagnostic drift",
        )
    samples = [
        ("initial", "edited", 0),
        ("changed", "edited", 1),
        ("fresh_final", "fresh_final", 0),
    ]
    samples.append((mode, mode, 1))
    for phase, session_name, idx in samples:
        trials = doc["sessions"][session_name]["raw"]
        for kind in ("definition", "references"):
            require(
                doc["phases"][phase]["median_ns"][kind]
                == [
                    statistics.median(t["timings"][idx][kind][i] for t in trials)
                    for i in range(2)
                ],
                "timing drift",
            )


def without_timings(receipt):
    out = copy.deepcopy(receipt)
    for doc in out["languages"].values():
        for phase in doc["phases"].values():
            phase.pop("median_ns")
        for session in doc["sessions"].values():
            session.pop("raw")
    return out


def verify_startup(run):
    require(run["previous_commit"] == read("previous")["commit"], "baseline drift")
    editor = run["current_editor"]
    require(run["source_sha256"] == editor["source_sha256"]["semaprax"], "source drift")
    require(
        len(run["diagnostics_sha256"]) == 32
        and all(
            run["diagnostics_sha256"] == editor["wire_sha256"][lane]["received"][1:-1]
            for lane in ("semaprax", "incremental")
        ),
        "diagnostic drift",
    )
    for variant, samples in run["paired"].items():
        require(
            len(samples) == 6
            and all(
                len(s["frames_ns"]) == 32 and s["first_ns"] == s["frames_ns"][0]
                for s in samples
            ),
            "pair drift",
        )
        require(
            run["median_first_ns"][variant]
            == statistics.median(s["first_ns"] for s in samples),
            "median drift",
        )
    for lane, series in editor["wall_ns"].items():
        require(
            len(series) == 4
            and [editor["median_first_ns"][lane], *editor["median_update_ns"][lane]]
            == [statistics.median(values) for values in zip(*series, strict=True)],
            "editor timing drift",
        )


def strip_startup(receipt):
    out = copy.deepcopy(receipt)
    out.pop("paired")
    out.pop("median_first_ns")
    for key in ("wall_ns", "median_first_ns", "median_update_ns", "total_wall_ns"):
        out["current_editor"].pop(key)
    return out


class Receipts(unittest.TestCase):
    def test_release_checks_both_imports_and_rejects_missing_provider(self):
        control = read("imports")
        trial = read("local")
        self.assertEqual(control["schema"], "semaprax.module-import-control.v1")
        self.assertEqual(control["tools"]["ailang"], trial["tools"]["ailang"])
        self.assertEqual(control["tools"]["fixtures"], trial["tools"]["driver"])
        self.assertEqual(
            [(x["provider"], x["consumer"], x["exit"]) for x in control["checks"]],
            [
                (m.m.sha(a) if present else None, m.m.sha(b), 0 if present else 1)
                for a, b in m.fixtures("ailang")
                for present in (True, False)
            ],
        )

    def test_reconstruct_short_uri_responses_without_driver_location_logic(self):
        # All fixture characters are ASCII. Scan the provider *name* (not
        # its stable ID), the alias and both uses independently.
        doc = read("local")["languages"]["semaprax"]
        frames = doc["sessions"]["short"]["query_frames"]
        import re

        for index, (provider, consumer) in enumerate(m.fixtures("semaprax")):
            name = (b"score", b"estimate")[index]

            def location(uri, source, offset):
                line = source[:offset].count(b"\n")
                col = offset - source.rfind(b"\n", 0, offset) - 1
                return dict(
                    uri=uri,
                    range=dict(
                        start=dict(line=line, character=col),
                        end=dict(line=line, character=col + len(name)),
                    ),
                )

            locs = [location("mem:p", provider, provider.index(b"fn " + name) + 3)]
            locs += [
                location("mem:c", consumer, match.start())
                for match in re.finditer(rb"\b" + name + rb"(?=;|\()", consumer)
            ]
            self.assertEqual(len(locs), 4)
            for i, result in enumerate([locs[0], locs[0], locs, locs]):
                n = index * 4 + i
                body = json.dumps(
                    dict(jsonrpc="2.0", id=10 + n, result=result), separators=(",", ":")
                ).encode()
                wire = (
                    b"Content-Length: " + str(len(body)).encode() + b"\r\n\r\n" + body
                )
                self.assertEqual(frames[n]["response"]["bytes"], len(wire))
                self.assertEqual(frames[n]["response"]["sha256"], m.m.sha(wire))

    def test_module_locations_traffic_and_replay(self):
        receipts = [read("local"), read("replay")]
        for receipt in receipts:
            self.assertEqual(receipt["schema"], "semaprax.editor-modules-comparison.v1")
            for language in ("ailang", "semaprax"):
                verify(language, receipt["languages"][language])
        self.assertEqual(without_timings(receipts[0]), without_timings(receipts[1]))

    def test_mutated_module_receipt_fails_closed(self):
        original = read("local")["languages"]["semaprax"]
        for mutate in (
            lambda x: x["source_sha256"][0].pop(),
            lambda x: x["phases"]["changed"]["observations"]["references"][
                "actual"
            ].pop(),
            lambda x: x.update(changed_matches_fresh=not x["changed_matches_fresh"]),
            lambda x: x["sessions"]["edited"]["traffic"]["received_wire"][
                "totals"
            ].update(bytes=0),
            lambda x: x["sessions"]["edited"]["query_frames"].pop(),
            lambda x: x["phases"]["initial"]["median_ns"]["definition"].__setitem__(
                0, 0
            ),
        ):
            candidate = copy.deepcopy(original)
            mutate(candidate)
            with self.assertRaises((ValueError, KeyError, TypeError)):
                verify("semaprax", candidate)

    def test_compact_neighborhood_cost_evidence(self):
        spec = importlib.util.spec_from_file_location(
            "modules_costs", HERE / "costs.py"
        )
        costs = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(costs)
        receipt = read("costs")
        self.assertEqual(receipt["schema"], "semaprax.module-neighborhood-cost.v1")
        self.assertEqual([x["padding"] for x in receipt["cases"]], [0, 32])
        for case in receipt["cases"]:
            padding = case["padding"]
            request = (
                costs.compact({"modules": [v.decode() for v in costs.fixture(padding)]})
                + b"\n"
            )
            self.assertEqual(case["input"]["sha256"], m.m.sha(request))
            self.assertEqual(case["input"]["bytes"], len(request))
            self.assertEqual(
                (case["function_count"], case["call_count"], case["import_count"]),
                (padding + 2, 2, 1),
            )
            for key in ("input", "compiler", "neighborhood"):
                self.assertGreater(case[key]["bytes"], 0)
                self.assertTrue(case[key]["sha256"].startswith("sha256:"))
                for token in m.m.PINNED_TOKENIZERS:
                    self.assertGreater(case[key][token], 0)

    def test_startup_paired_replays(self):
        first, second = read("startup"), read("startup-replay")
        for receipt in (first, second):
            verify_startup(receipt)
        self.assertEqual(strip_startup(first), strip_startup(second))


if __name__ == "__main__":
    unittest.main()
