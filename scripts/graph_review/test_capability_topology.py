"""Controls for static topology changes and live receipt regeneration."""

import copy
import json
import os
from pathlib import Path
import tempfile
import unittest

import capability_topology as topology
import review
from test_capability_paths import SOURCE, fixture

SPX = os.getenv("SPX")


def compare(old, new, left=None, right=None):
    return json.loads(
        topology.compare(
            review.encode(old),
            b"old",
            review.encode(new),
            b"new",
            "sha256:compiler",
            review.encode(left or {"a": []}),
            review.encode(right or {"a": []}),
            {},
        )
    )


class TopologyControls(unittest.TestCase):
    def test_alternate_route_cycle_and_disconnected(self):
        old = fixture()
        new = copy.deepcopy(old)
        # The shortest a -> b -> d survives, but a -> c -> d is removed.
        node = next(n for n in new["nodes"] if n["id"] == "c")
        node["calls"] = []
        node["body"]["children"] = []
        row = compare(old, new)["roots"][0]
        change = row["changes"][0]
        self.assertEqual(row["added"], [])
        self.assertEqual(change["removed_edges"], [["a", "c"], ["c", "d"]])
        self.assertIn(["d", "b"], row["after"][0]["edges"])
        self.assertNotIn("unused", str(row["before"]))

    def test_duplicate_sites_counts_and_policy_only(self):
        old = fixture()
        new = copy.deepcopy(old)
        node = next(n for n in new["nodes"] if n["id"] == "d")
        extra = copy.deepcopy(node["body"]["host"])
        extra["id"] = "another"
        node["body"]["extra"] = extra
        fact = copy.deepcopy(new["filesystem"]["calls"][0])
        fact["expression"] = "another"
        new["filesystem"]["calls"].append(fact)
        row = compare(old, new)["roots"][0]
        self.assertEqual(
            row["changes"][0]["count_changes"],
            [dict(owner="d", operation="core.host.file-read", before=1, after=2)],
        )
        row = compare(old, old, {"a": ["fs.read"]}, {"a": []})["roots"][0]
        self.assertTrue(row["policy_changed"])
        self.assertEqual(row["new_excess"], ["fs.read"])
        self.assertFalse(
            any(
                c["added_edges"] or c["removed_edges"] or c["count_changes"]
                for c in row["changes"]
            )
        )

    def test_revision_scoped_ids_not_compared_and_invalid_graph_refuses(self):
        old = fixture()
        new = copy.deepcopy(old)
        new["nodes"][3]["body"]["host"]["id"] = "fresh"
        new["filesystem"]["calls"][0]["expression"] = "fresh"
        self.assertEqual(
            compare(old, new)["roots"][0]["changes"][0]["count_changes"], []
        )
        new["nodes"][1]["persistent"] = False
        with self.assertRaises(ValueError):
            compare(old, new)


@unittest.skipUnless(SPX, "set SPX for live graph")
class LiveTopology(unittest.TestCase):
    def test_live_and_compact_replay(self):
        scratch = os.getenv("TMPDIR")
        if not scratch:
            self.skipTest("set SSD TMPDIR")
        with tempfile.TemporaryDirectory(dir=scratch) as name:
            root = Path(name).resolve()
            before, after = root / "before.spx", root / "after.spx"
            p0, p1 = root / "p0.json", root / "p1.json"
            before.write_text(SOURCE)
            after.write_text(SOURCE)
            p0.write_text('{"filesystem.run":["fs.read","fs.write"]}')
            p1.write_text('{"filesystem.run":["fs.read"]}')
            args = (Path(SPX), before, after, p0, p1, root)
            wire = topology.generate(*args)
            row = json.loads(wire)["roots"][0]
            self.assertEqual(row["new_excess"], ["fs.write"])
            self.assertEqual(
                row["after"][0]["edges"], [["filesystem.run", "filesystem.leaf"]]
            )
            self.assertEqual(wire, topology.generate(*args))
            compact = json.loads(topology.generate(*args, compact=True))
            self.assertEqual(compact["full_report"], review.digest(wire))
            self.assertFalse(compact["roots"][0]["topology_changed"])

    def test_live_alternate_route_and_stale_replay(self):
        import subprocess
        import sys

        with tempfile.TemporaryDirectory() as name:
            root = Path(name).resolve()
            before, after = root / "before.spx", root / "after.spx"
            policy, prior = root / "policy.json", root / "full.json"
            policy.write_text('{"filesystem.run":["fs.read","fs.write"]}')
            extra = '@id("filesystem.detour") fn detour()->bool uses { fs.read, fs.write } { leaf() }\n'
            before.write_text(SOURCE + extra)
            after.write_text(
                SOURCE.replace("{ leaf() }", "{ leaf() && detour() }") + extra
            )
            cmd = [
                sys.executable,
                "-I",
                "-B",
                topology.__file__,
                "--compiler",
                SPX,
                "--scratch",
                root,
                "--before",
                before,
                "--after",
                after,
                "--before-policy",
                policy,
                "--after-policy",
                policy,
            ]
            result = subprocess.run(cmd, capture_output=True, timeout=60)
            self.assertEqual(result.returncode, 0, result.stderr)
            row = json.loads(result.stdout)["roots"][0]
            self.assertFalse(row["added"] or row["removed"])
            self.assertEqual(len(row["changes"]), 2)
            for change in row["changes"]:
                self.assertEqual(
                    change["added_edges"],
                    [
                        ["filesystem.detour", "filesystem.leaf"],
                        ["filesystem.run", "filesystem.detour"],
                    ],
                )
            prior.write_bytes(result.stdout)
            after.write_text(before.read_text())
            for flags in (["--verify", prior], ["--max-bytes", "1"]):
                refusal = subprocess.run(cmd + flags, capture_output=True, timeout=60)
                self.assertEqual(refusal.returncode, 1, refusal.stderr)
                self.assertEqual(refusal.stdout, b"")
