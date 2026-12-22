"""Integrity, mixed scalar inventories and live map replay."""

import os
from pathlib import Path
import tempfile
import subprocess
import sys
import unittest
import json

import trial_map as tm


def fixture():
    targets = [
        dict(target=t, status=status, covered_by=hits)
        for t, status, hits in zip(
            tm.inventory("b"),
            ["unknown", "unreachable", "unattempted"],
            [[0], [], [0]],
            strict=True,
        )
    ]
    row = dict(
        id="id", status="incomplete", targets=targets, trials=[dict(arguments=["true"])]
    )
    return dict(
        schema="semaprax.pair-trials.v1",
        authority="none",
        status="incomplete",
        rows=[row],
    )


class Map(unittest.TestCase):
    def test_roundtrip(self):
        doc = fixture()
        raw = tm.render(doc)
        report = json.loads(raw)
        self.assertEqual(report["rows"], [["id", "incomplete", 1, "b", "617"]])
        self.assertEqual(report["receipt"], tm.review.digest(tm.review.encode(doc)))
        self.assertEqual(
            tm.unpack("b", "617"),
            [
                ([], "unknown", True),
                ([[0, False]], "unreachable", False),
                ([[0, True]], "unattempted", True),
            ],
        )
        self.assertEqual(raw, tm.render(doc, len(raw)))
        for budget in (True, 0, len(raw) - 1):
            with self.assertRaises(ValueError):
                tm.render(doc, budget)

    def test_invalid_assignments_witness_and_hit_list(self):
        for patch in (
            {"target": [[0, 1]]},
            {"covered_by": []},
            {"covered_by": [False]},
            {"status": "unreachable"},
            {"status": "sampled", "sample": 1},
            {"queried": True},
        ):
            doc = fixture()
            doc["rows"][0]["targets"][-1].update(patch)
            with self.assertRaises(ValueError):
                tm.render(doc)

    def test_decoding(self):
        self.assertEqual(len(list(tm.inventory("iiii"))), 171)
        self.assertEqual(len(list(tm.inventory("bi"))), 18)
        for signature, codes in [
            ("i", "0"),
            ("", "8"),
            ("", "0"),
            ("", ""),
            ("", "44"),
            ("q", "3"),
            ("iiiii", "1"),
        ]:
            with self.assertRaises(ValueError):
                tm.unpack(signature, codes)
        for code in ("4", "5"):
            self.assertEqual(tm.unpack("", code), [([], "sampled", True)])
        doc = fixture()
        doc["rows"] = [
            dict(id="f", status="unsupported", trials=[], targets=[], parameters=None)
        ]
        self.assertEqual(json.loads(tm.render(doc))["rows"][0][-2:], [None, ""])

    def test_interaction_maps_and_invalid_strengths(self):
        for strength in (3, 4):
            targets = [
                dict(target=t, status="unattempted", covered_by=[])
                for t in tm.inventory("bbbi", strength)
            ]
            doc = dict(
                schema="semaprax.packed-interaction-trials.v1",
                strength=strength,
                authority="none",
                status="incomplete",
                rows=[
                    dict(
                        id="f",
                        status="incomplete",
                        parameters=["bool", "bool", "bool", "i64"],
                        targets=targets,
                        trials=[],
                    )
                ],
            )
            report = json.loads(tm.render(doc))
            self.assertEqual(report["schema"], "semaprax.interaction-trial-map.v1")
            self.assertEqual(report["strength"], strength)
            self.assertEqual(
                len(tm.unpack("bbbi", report["rows"][0][-1], strength)), len(targets)
            )
            self.assertEqual(
                tm.unpack("bbbi", report["rows"][0][-1], strength)[-1][0],
                targets[-1]["target"],
            )
            for bad in (True, 2, 5, None):
                with self.assertRaises(ValueError):
                    tm.render({**doc, "strength": bad})
            broken = {**doc, "rows": [{**doc["rows"][0], "targets": targets[:-1]}]}
            with self.assertRaises(ValueError):
                tm.render(broken)
            broken = {
                **doc,
                "rows": [{**doc["rows"][0], "targets": list(reversed(targets))}],
            }
            with self.assertRaises(ValueError):
                tm.render(broken)
        with self.assertRaises(ValueError):
            tm.render({**fixture(), "strength": 3})
        for strength in (True, 0, 5):
            with self.assertRaises(ValueError):
                list(tm.inventory("b", strength))
        self.assertEqual(len(list(tm.inventory("iiii", 3))), 671)
        self.assertEqual(len(list(tm.inventory("iiii", 4))), 1296)

    @unittest.skipUnless(os.environ.get("SPX"), "requires SPX")
    def test_exact_live_replay(self):
        with tempfile.TemporaryDirectory() as work:
            source = Path(work) / "input.spx"
            source.write_text(
                'module demo;\n@id("app.main") fn main() -> i64 ensures result == 0 { 0 }\n'
            )
            receipt = Path(work) / "map.json"

            def invoke(*args):
                return subprocess.run(
                    [
                        sys.executable,
                        "-I",
                        "-B",
                        tm.__file__,
                        "--compiler",
                        os.environ["SPX"],
                        "--source",
                        source,
                        "--scratch",
                        work,
                        *args,
                    ],
                    capture_output=True,
                    timeout=60,
                )

            first = invoke("--packed")
            self.assertEqual(first.returncode, 0, first.stderr)
            receipt.write_bytes(first.stdout)
            self.assertEqual(
                invoke("--packed", "--verify", receipt).stdout, first.stdout
            )
            for args in (["--verify", receipt], ["--packed", "--max-bytes", "5"]):
                refusal = invoke(*args)
                self.assertEqual((refusal.returncode, refusal.stdout), (2, b""))
            for strength in ("3", "4"):
                args = ("--packed", "--strength", strength)
                interaction = invoke(*args)
                self.assertEqual(interaction.returncode, 0, interaction.stderr)
                self.assertEqual(
                    json.loads(interaction.stdout)["strength"], int(strength)
                )
                receipt.write_bytes(interaction.stdout)
                replay = invoke(*args, "--verify", receipt)
                self.assertEqual(
                    (replay.returncode, replay.stdout), (0, interaction.stdout)
                )
                stale = invoke("--packed", "--verify", receipt)
                self.assertEqual((stale.returncode, stale.stdout), (2, b""))
            invalid = invoke("--strength", "3")
            self.assertEqual((invalid.returncode, invalid.stdout), (2, b""))
            receipt.write_bytes(first.stdout + b" ")
            refusal = invoke("--packed", "--verify", receipt)
            self.assertEqual((refusal.returncode, refusal.stdout), (2, b""))
