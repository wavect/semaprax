"""Controls and retained evidence for multi-module refactor measurements."""

import base64
import copy
import importlib.util
import json
from pathlib import Path
import statistics
import unittest

HERE = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location("refactor", HERE / "measure.py")
f = importlib.util.module_from_spec(spec)
spec.loader.exec_module(f)


def synthetic(padding=0):
    before, after = f.fixtures("semaprax", padding)
    decl, alias, calls = f.g.expected_sites("semaprax", before, "score")
    uris = ("file:///private/helper.spx", "file:///private/probe.spx")
    spans = [[decl["range"]], [alias["range"], *[v["range"] for v in calls]]]
    document_changes, byte_edits = [], []
    for i, ranges in enumerate(spans):
        index = f.Index(before[i], "utf-16")
        edits = [{"range": value, "newText": "estimate"} for value in ranges]
        document_changes.append(
            {"textDocument": {"uri": uris[i], "version": 1}, "edits": edits}
        )
        byte_edits.extend(
            [i, index.offset(v["start"]), index.offset(v["end"]), "estimate"]
            for v in ranges
        )
    projection = [
        "semaprax.module-rename.v1",
        [f.m.sha(v) for v in before],
        [f.m.sha(v) for v in after],
        "lib.score",
        "estimate",
        byte_edits,
    ]
    return before, after, uris, {"documentChanges": document_changes}, projection


def read(name):
    return json.loads(
        (HERE / (name + ".json")).read_bytes(), object_pairs_hook=f.m.ladder.unique
    )


def verify(receipt):
    f.require(receipt["schema"] == "semaprax.editor-refactor.v1", "schema drift")
    cases = receipt["cases"]
    f.require(set(cases) == {"ailang", "semaprax", "semaprax_padded"}, "case drift")
    for name, language, padding in (
        ("ailang", "ailang", 0),
        ("semaprax", "semaprax", 0),
        ("semaprax_padded", "semaprax", 32),
    ):
        doc = cases[name]
        sources = f.fixtures(language, padding)
        f.require(
            doc["source_sha256"] == [[f.m.sha(s) for s in state] for state in sources],
            "source drift",
        )
        f.require(len(doc["raw_ns"]) == 2, "timing count")
        for key in ("prepare", "rename", "semantic_tokens"):
            f.require(
                doc["median_ns"][key]
                == statistics.median(v[key] for v in doc["raw_ns"]),
                "median drift",
            )
            operation = doc["operations"][key]
            for side, direction in (
                ("request", "sent_wire"),
                ("response", "received_wire"),
            ):
                f.require(
                    operation[side] in doc["traffic"][direction]["frames"],
                    "operation not bound",
                )
            observation = doc["observations"][key]
            f.require(
                observation["status"] in ("result", "null", "error")
                and observation["advertised"] == doc["advertised"][key],
                "operation drift",
            )
            if language == "ailang":
                f.require(
                    observation
                    == {"advertised": False, "status": "error", "error_code": -32601},
                    "release capability drift",
                )
            else:
                f.require(
                    observation["advertised"] is True
                    and observation["status"] == "result"
                    and observation["error_code"] is None,
                    "inactive SEMAPRAX method",
                )
        for record in doc["traffic"].values():
            f.require(record["messages"] == len(record["frames"]), "traffic count")
            for key in ("bytes", *f.m.PINNED_TOKENIZERS):
                f.require(
                    record["totals"][key]
                    == sum(frame[key] for frame in record["frames"]),
                    "traffic drift",
                )
        if language == "semaprax":
            # Independently reconstruct the four relative UTF-16 tuples on
            # the fixed ASCII consumer, including the declaration modifier.
            lines = sources[0][1].splitlines()
            start = lines[2].index(b"score(1)")
            main = lines[2].index(b"main()")
            expected = [
                1,
                lines[1].index(b"as score") + 3,
                5,
                0,
                0,
                1,
                main,
                4,
                0,
                1,
                0,
                start - main,
                5,
                0,
                0,
                0,
                lines[2].index(b"score(2)") - start,
                5,
                0,
                0,
            ]
            tokens = doc["observations"]["semantic_tokens"]
            f.require(
                tokens["count"] == 4
                and tokens["data_sha256"] == f.m.sha(f.m.wire(expected)),
                "misplaced semantic tokens",
            )
            f.require(
                doc["observations"]["prepare"]["range"]
                == {
                    "start": {"line": 2, "character": start},
                    "end": {"line": 2, "character": start + 5},
                },
                "prepare location drift",
            )
            edit_docs = doc["observations"]["rename"]["edits"]
            f.require(
                {d["document"] for d in edit_docs} == {"provider", "consumer"}
                and all(d["version"] == 1 for d in edit_docs),
                "version drift",
            )
            results = list(sources[0])
            for document in edit_docs:
                i = 0 if document["document"] == "provider" else 1
                for edit in reversed(document["edits"]):
                    a, b = edit["start"], edit["end"]
                    f.require(
                        type(a) is int
                        and type(b) is int
                        and 0 <= a <= b <= len(results[i]),
                        "edit range",
                    )
                    results[i] = (
                        results[i][:a] + edit["replacement"].encode() + results[i][b:]
                    )
            f.require(tuple(results) == sources[1], "retained rename mismatch")
    for name, padding in (("semaprax", 0), ("semaprax_padded", 32)):
        before, after = f.fixtures("semaprax", padding)
        item = receipt["compact"][name]
        response = base64.b64decode(item["response_base64"], validate=True)
        f.require(
            item["projection"] == f.cli_validate(response, before, after)
            and item["response"]["sha256"] == f.m.sha(response)
            and item["response"]["bytes"] == len(response),
            "compact drift",
        )
        raw = f.m.wire(item["packed_plan"]) + b"\n"
        f.packed_validate(raw, before, after, item["projection"][5])
        f.require(
            item["packed"]["sha256"] == f.m.sha(raw)
            and item["packed"]["bytes"] == len(raw),
            "packed cost drift",
        )
        request = f.m.wire({"modules": [v.decode() for v in before]}) + b"\n"
        replay = f.m.wire({"modules": [v.decode() for v in after]}) + b"\n"
        f.require(
            item["request"]["sha256"] == f.m.sha(request)
            and item["full_source_request"]["sha256"] == f.m.sha(replay)
            and [v["sha256"] for v in item["full_source_replay"]]
            == [f.m.sha(v) for v in after],
            "compact source drift",
        )


class Controls(unittest.TestCase):
    def test_exact_versioned_edits_and_compact_replay(self):
        for padding in (0, 32):
            before, after, uris, edit, projection = synthetic(padding)
            result = f.workspace_edit(edit, uris, before, after, require_versions=True)
            self.assertEqual(
                {row["document"] for row in result}, {"provider", "consumer"}
            )
            self.assertEqual(
                f.cli_validate(f.m.wire(projection) + b"\n", before, after), projection
            )
            self.assertNotIn("file:", repr(result))

    def test_missing_stale_overlapping_and_wrong_edits_refuse(self):
        before, after, uris, original, projection = synthetic()
        for mutate in (
            lambda e: e["documentChanges"].pop(),
            lambda e: e["documentChanges"][0]["textDocument"].update(version=0),
            lambda e: e["documentChanges"][1]["edits"].pop(),
            lambda e: e["documentChanges"][1]["edits"].append(
                e["documentChanges"][1]["edits"][0]
            ),
            lambda e: e["documentChanges"][0]["edits"][0].update(newText="wrong"),
        ):
            value = copy.deepcopy(original)
            mutate(value)
            with self.assertRaises((ValueError, KeyError)):
                f.workspace_edit(value, uris, before, after, require_versions=True)
        for mutate in (
            lambda p: p[1].__setitem__(0, "stale"),
            lambda p: p[5].pop(),
            lambda p: p[5][0].__setitem__(3, "wrong"),
        ):
            value = copy.deepcopy(projection)
            mutate(value)
            with self.assertRaises(ValueError):
                f.cli_validate(f.m.wire(value) + b"\n", before, after)

    def test_observation_mutations(self):
        for lane, method, field, value in [
            ("ailang", "rename", "error_code", -32602),
            ("semaprax", "prepare", "range", None),
            ("semaprax_padded", "semantic_tokens", "data_sha256", "invalid"),
        ]:
            candidate = read("local")
            candidate["cases"][lane]["observations"][method][field] = value
            with self.assertRaises(ValueError):
                verify(candidate)

    def test_packed_mutations(self):
        receipt = read("local")
        for index in (1, 2, 5, 6):
            copy_of = copy.deepcopy(receipt)
            copy_of["compact"]["semaprax"]["packed_plan"][index] = None
            with self.assertRaises(ValueError):
                verify(copy_of)

    def test_retained_live_evidence_and_replay(self):
        first, second = read("local"), read("replay")
        verify(first)
        verify(second)
        for receipt in (first, second):
            for case in receipt["cases"].values():
                case.pop("raw_ns")
                case.pop("median_ns")
        self.assertEqual(first, second)


if __name__ == "__main__":
    unittest.main()
