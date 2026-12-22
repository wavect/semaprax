"""Independent offline checks for the third Thera study."""

import json
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
import workflows as w
from workflows import live, c


class Workflows(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.data = json.loads((c.HERE / "workflows.json").read_bytes())
        cls.paired = json.loads((c.HERE / "third.json").read_bytes())
        cls.enc = c.encoders()

    def test_pins(self):
        for name, expected in {
            "workflows": "d84143a2d4ba4bc19c11514ac52a88a436534ebc1938d78d15ec7058d77c54bb",
            "third": "237ca6e37274380234a4a635f05c5093c8f1a74eb5cd9cacd91bd58a31b7fa6f",
        }.items():
            self.assertEqual(
                c.digest((c.HERE / (name + ".json")).read_bytes()), "sha256:" + expected
            )
        self.assertEqual(self.data["order"], list(c.PAIRS))
        self.assertEqual(
            self.data["tools"]["prior"],
            c.digest((c.HERE / "compact.json").read_bytes()),
        )
        for key in ["compiler", "runtime", "sdk", "frontend"]:
            self.assertEqual(self.data["tools"][key], self.paired["tools"][key])
        for path, digest in self.data["tools"]["drivers"].items():
            self.assertEqual(c.digest((c.ROOT / path).read_bytes()), digest, path)
        self.assertEqual(self.paired["tools"]["drivers"], live.local_pins())

    def test_paired_execution(self):
        previous = json.loads((c.HERE / "integrated.json").read_bytes())
        self.assertEqual(self.paired["upstream"], previous["upstream"])
        self.assertEqual(self.paired["thera_revision"], c.THERA)
        self.assertEqual(self.paired["totals"], previous["totals"])
        self.assertEqual(set(self.paired["cases"]), set(previous["cases"]))
        for key, value, _ in live.sources():
            row = self.paired["cases"][key]
            self.assertEqual(row["source"], previous["cases"][key]["source"])
            self.assertEqual(row.get("thera"), previous["cases"][key].get("thera"))
            c.agree(row["spx"]["lanes"], value)

    def test_diagnostics_and_repairs(self):
        self.assertEqual(set(self.data["probes"]), {"field", "type", "result"})
        for key, (_, raw, bad, fix) in w.PROBES.items():
            row = self.data["probes"][key]
            self.assertEqual(row["before"]["exit"], 1)
            self.assertEqual(row["after"]["exit"], 0)
            self.assertEqual(row["before"]["source"], c.digest(raw))
            self.assertEqual(row["after"]["source"], c.digest(raw.replace(bad, fix)))
            self.assertEqual(row["after"]["stderr"], "")
            self.assertEqual(
                row["after"]["stdout"],
                "" if key == "result" else "Checked 1 source file; 0 issues found.\n",
            )
        self.assertIn(
            "3 issues found.", self.data["probes"]["field"]["before"]["stdout"]
        )
        self.assertIn(
            "expected Json, found Json", self.data["probes"]["type"]["before"]["stdout"]
        )
        self.assertIn("EnumObj", self.data["probes"]["result"]["before"]["stderr"])

    def test_requests_and_replies(self):
        def counts(*parts):
            return {
                key: sum(c.measure(part, self.enc)[key] for part in parts)
                for key in w.UNITS
            }

        def assert_exchange(row, requests, replies):
            self.assertEqual(
                row,
                {
                    "request": counts(*requests),
                    "reply": counts(*replies),
                    "combined": counts(*requests, *replies),
                },
            )

        cases = {k: pair for k, _, pair in live.sources()}
        self.assertEqual(set(self.data["phases"]), {"original", "edited"})
        for label, suffix in [("original", ""), ("edited", "-edited")]:
            row = self.data["phases"][label]
            payloads, answers, controls = [], [], []
            for key in c.PAIRS:
                pair = cases[key + suffix]
                raw, control = w.compact.inputs(pair)
                helper, entry = raw.split(b"fn main()->i64\n")
                payloads.append(helper + b"return " + entry.splitlines()[1] + b"\n")
                controls.append(control)
                answers.append(pair["spx"])
            batch = b"---\n".join(payloads)
            framed = b"".join(b"%d\n" % len(raw) + raw for raw in answers)
            self.assertEqual(row["payload"], counts(*payloads))
            self.assertEqual(row["canonical"], counts(*answers))
            self.assertEqual(row["thera"], counts(*controls))
            assert_exchange(
                row["single"],
                [b"semaprax editor-buffer sketch\n" + x for x in payloads],
                answers,
            )
            assert_exchange(
                row["batch"],
                [b"semaprax editor-buffer sketch-batch\n" + batch],
                [framed],
            )
            assert_exchange(
                row["check"],
                [b"semaprax editor-buffer sketch-check\n" + batch],
                [b"ok 6\n"],
            )
            self.assertEqual(row["batch_wire"]["reply"], c.measure(framed, self.enc))
            self.assertEqual(len(row["single_wire"]), 6)
            validation = row["validation"]
            assert_exchange(
                validation["thera"],
                [b"thera check .\n", *controls],
                [b"Checked 6 source files; 0 issues found.\n"],
            )
            self.assertIn("bucket.thera", validation["negative"]["thera"])
            self.assertIn("refused member 6", validation["negative"]["semaprax"])
