"""Recheck both project editors and each measured range-edit trace offline."""

import json
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
import discovery as d


def archive(name):
    return json.loads((d.c.HERE / (name + ".json")).read_bytes())


class Discovery(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.data = archive("discovery")
        cls.paired = archive("ninth")
        cls.prior = archive("workspace")

    def test_pins(self):
        for name, value in {
            "discovery": "a0aa86700ffee0dfb6f8c368bd6b5cc3c0d63e1b58a036e4d5b764a4c3164dd3",
            "ninth": "7857cb6cadf348de009ac8a22ad2184c55012a4f84eb22922ed426a524757386",
            "workspace": d.PRIOR[7:],
        }.items():
            self.assertEqual(
                d.c.digest((d.c.HERE / (name + ".json")).read_bytes()),
                "sha256:" + value,
            )
        self.assertEqual(self.data["schema"], "semaprax.thera.discovery.v1")
        self.assertEqual(self.data["thera_revision"], d.c.THERA)
        for key in ["compiler", "runtime", "sdk", "frontend"]:
            self.assertEqual(self.data["tools"][key], self.paired["tools"][key])
        for path, sha in (self.data["drivers"] | self.data["tools"]["drivers"]).items():
            self.assertEqual(d.c.digest((d.c.ROOT / path).read_bytes()), sha, path)
        self.assertEqual(self.paired["tools"]["drivers"], d.live.local_pins())

    def test_prior_measurements(self):
        self.assertEqual(
            self.data["replay"],
            d.c.digest(d.encode(self.prior | {"tools": self.data["tools"]})),
        )

    def test_editors(self):
        d.verify(self.data["editors"], self.prior)

    def test_missed_event(self):
        for name, expected in [("thera", 2), ("semaprax", 1)]:
            row = self.data["editors"][name]
            watcher = row["watcher"]
            self.assertEqual(len(watcher["missed"]), expected)
            self.assertEqual(watcher["delivered"], row["references"][1:])
            self.assertEqual(watcher["restored"], row["references"])

    def test_ranges(self):
        evidence = self.data["ranges"]
        d.patches.verify(evidence)
        for key in ("bytes", "cl100k_base", "o200k_base"):
            costs = {k: v["combined"][key] for k, v in evidence["costs"].items()}
            self.assertLess(costs["patch"], costs["full"])
            self.assertLess(costs["brief"], costs["patch"])
            self.assertLess(costs["recovery"], costs["full"])
            self.assertGreater(costs["readback"], costs["recovery"])

    def test_outcomes(self):
        previous = archive("eighth")
        self.assertEqual(self.paired["thera_revision"], d.c.THERA)
        for key in ("upstream", "totals"):
            self.assertEqual(self.paired[key], previous[key])
        self.assertEqual(set(self.paired["cases"]), set(previous["cases"]))
        for key, value, _ in d.live.sources():
            row = self.paired["cases"][key]
            self.assertEqual(row["source"], previous["cases"][key]["source"])
            self.assertEqual(row.get("thera"), previous["cases"][key].get("thera"))
            d.c.agree(row["spx"]["lanes"], value)
