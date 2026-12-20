"""Mutation controls for startup baselines and complete diagnostic histories."""

import copy
import importlib.util
import json
import statistics
from pathlib import Path
import unittest

spec = importlib.util.spec_from_file_location(
    "startup", Path(__file__).with_name("startup.py")
)
s = importlib.util.module_from_spec(spec)
spec.loader.exec_module(s)


class Controls(unittest.TestCase):
    def test_retained_launch_runs_bind_frames_and_all_medians(self):
        stable = []
        sources, _ = s.e.f.history("semaprax")
        for filename in ("startup.json", "startup-replay.json"):
            result = json.loads(Path(__file__).with_name(filename).read_bytes())
            self.assertEqual(result["previous_commit"], s.BASE)
            editor = result["current_editor"]
            self.assertEqual(
                s.verify_current(editor, sources), result["diagnostics_sha256"]
            )
            self.assertEqual(
                editor["source_sha256"]["semaprax"], result["source_sha256"]
            )
            for name, samples in result.pop("paired").items():
                self.assertEqual(len(samples), 6)
                for sample in samples:
                    self.assertEqual(len(sample["frames_ns"]), 32)
                    self.assertEqual(sample["first_ns"], sample["frames_ns"][0])
                    self.assertLessEqual(sum(sample["frames_ns"]), sample["wall_ns"])
                self.assertEqual(
                    result["median_first_ns"][name],
                    statistics.median(r["first_ns"] for r in samples),
                )
            result.pop("median_first_ns")
            raw = editor.pop("wall_ns")
            first = editor.pop("median_first_ns")
            updates = editor.pop("median_update_ns")
            totals = editor.pop("total_wall_ns")
            for lane, samples in raw.items():
                self.assertEqual(
                    [first[lane], *updates[lane]],
                    [statistics.median(v) for v in zip(*samples, strict=True)],
                )
                for sample, total in zip(samples, totals[lane], strict=True):
                    self.assertLessEqual(sum(sample), total)
            stable.append(result)
        self.assertEqual(*stable)

    def test_pinned_previous_rejects_changes_omissions_and_extra_files(self):
        manifest = json.loads((Path(__file__).with_name("previous.json")).read_bytes())
        actual = dict(manifest["hashes"])
        s.verify_previous(actual, manifest)
        for mutate in (
            lambda doc: doc.update(commit="different"),
            lambda doc: doc["hashes"].pop(s.PREVIOUS_FILES[-1]),
            lambda doc: doc["hashes"].update({s.PREVIOUS_FILES[0]: "sha256:wrong"}),
            lambda doc: doc["hashes"].update({"extra": "sha256:wrong"}),
        ):
            bad = copy.deepcopy(manifest)
            mutate(bad)
            with self.assertRaises(ValueError):
                s.verify_previous(actual, bad)
        changed = dict(actual)
        changed[s.PREVIOUS_FILES[0]] = "sha256:wrong"
        with self.assertRaises(ValueError):
            s.verify_previous(changed, manifest)

    def test_current_receipt_and_paired_notifications_refuse_mutations(self):
        sources = [f"source-{i}".encode() for i in range(32)]
        replies = [
            b"initialize",
            *[f"notification-{i}".encode() for i in range(32)],
            b"shutdown",
        ]
        hashes = [s.m.sha(v) for v in replies]
        lanes = ("ailang", "semaprax", "incremental", "save_cached")
        receipt = dict(
            schema="semaprax.editor-latency.v1",
            source_sha256={"semaprax": [s.m.sha(v) for v in sources]},
            wall_ns={key: [[1] * 32 for _ in range(4)] for key in lanes},
            wire_sha256={key: {"received": list(hashes)} for key in lanes},
        )
        expected = s.verify_current(receipt, sources)
        s.compare_notifications(replies, expected)
        wrong = replies.copy()
        wrong[-2] = b"wrong"
        swapped = replies.copy()
        swapped[1], swapped[2] = swapped[2], swapped[1]
        for mutation in (
            replies[:-2] + replies[-1:],
            wrong,
            swapped,
            replies + [b"extra"],
        ):
            with self.assertRaises(ValueError):
                s.compare_notifications(mutation, expected)
        for mutate in (
            lambda doc: doc["source_sha256"]["semaprax"].pop(),
            lambda doc: doc["wall_ns"]["incremental"][3].pop(),
            lambda doc: doc["wire_sha256"]["semaprax"]["received"].__setitem__(
                4, "bad"
            ),
            lambda doc: doc["wire_sha256"]["incremental"]["received"].pop(),
        ):
            bad = copy.deepcopy(receipt)
            mutate(bad)
            with self.assertRaises(ValueError):
                s.verify_current(bad, sources)


if __name__ == "__main__":
    unittest.main()
