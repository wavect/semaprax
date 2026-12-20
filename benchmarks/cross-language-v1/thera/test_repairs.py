"""Verify the fifth study offline from pinned source and recorded output."""

import json
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
import repairs as r
from repairs import c, w, f, live


def archive(name):
    return json.loads((c.HERE / (name + ".json")).read_bytes())


class Repairs(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.data = archive("repairs")
        cls.paired = archive("fifth")
        cls.prior = archive("feedback")
        cls.enc = c.encoders()

    def test_pins(self):
        for name, value in {
            "repairs": "5cb440a9494751db59e64220717e0c361ae469645205ebd1f47b04b9dd5ea6ff",
            "fifth": "a954b4aa3328ccf91b8dafca9a46e3c0ec994e026adc8a1d46c1b65a7bf8771c",
        }.items():
            self.assertEqual(
                c.digest((c.HERE / (name + ".json")).read_bytes()), "sha256:" + value
            )
        tools = self.data["tools"]
        self.assertEqual(
            tools["baseline"], c.digest((c.HERE / "feedback.json").read_bytes())
        )
        for key in ["compiler", "runtime", "sdk", "frontend"]:
            self.assertEqual(tools[key], self.paired["tools"][key])
        for path, digest in tools["drivers"].items():
            self.assertEqual(c.digest((c.ROOT / path).read_bytes()), digest, path)
        self.assertEqual(self.paired["tools"]["drivers"], live.local_pins())

    def test_outcomes(self):
        previous = archive("fourth")
        self.assertEqual(self.paired["thera_revision"], c.THERA)
        for key in ("upstream", "totals"):
            self.assertEqual(self.paired[key], previous[key])
        self.assertEqual(set(self.paired["cases"]), set(previous["cases"]))
        for key, value, _ in live.sources():
            row = self.paired["cases"][key]
            self.assertEqual(row["source"], previous["cases"][key]["source"])
            self.assertEqual(row.get("thera"), previous["cases"][key].get("thera"))
            c.agree(row["spx"]["lanes"], value)

    def test_outputs_and_totals(self):
        def counts(*parts):
            return {k: sum(c.measure(x, self.enc)[k] for x in parts) for k in w.UNITS}

        for label, suffix in (("original", ""), ("edited", "-edited")):
            before = self.prior["phases"][label]
            local = [p[0] for p in f.payloads(suffix)]
            clean = b"---\n".join(local)
            broken = bytearray(clean)
            errors = before["review"]["projection"]["failures"]
            compact, edits = [], []
            for name, e in zip(c.PAIRS, errors, strict=True):
                a, b = e["range"]
                self.assertEqual(clean[a : a + len(name)], name.encode())
                broken[a + len(name) - 1] = ord("z")
                compact.append([e["member"], a, b, e["code"], e["help"]])
                edits.append([e["member"], a, a + len(name), name])
            batch = bytes(broken)
            self.assertEqual(c.digest(batch), before["review"]["source_sha256"])
            for mode, tag, rows in [
                ("compact", "sr1", compact),
                ("edits", "se1", edits),
            ]:
                row = self.data["phases"][label][mode]
                response = row["response"]
                self.assertEqual(response, [tag, c.digest(batch)[7:], len(local), rows])
                requests = [
                    b"semaprax editor-buffer sketch-review 4096 --"
                    + mode.encode()
                    + b"\n"
                    + batch,
                    b"semaprax editor-buffer sketch-check\n" + clean,
                ]
                replies = [
                    json.dumps(response, separators=(",", ":")).encode() + b"\n",
                    b"ok 6\n",
                ]
                self.assertEqual(
                    row["costs"],
                    {
                        "request": counts(*requests),
                        "reply": counts(*replies),
                        "combined": counts(*requests, *replies),
                    },
                )
                for token in c.VOCAB:
                    self.assertLess(
                        row["costs"]["combined"][token],
                        before["costs"]["structured"]["combined"][token],
                    )
            plan = self.data["phases"][label]["edits"]["response"]
            self.assertEqual(r.apply(batch, plan), clean)
            with self.assertRaises(ValueError):
                r.apply(batch + b"\n", plan)

    def test_guides(self):
        self.assertEqual(set(self.data["examples"]), set(r.DOCS))
        for name, pair in r.DOCS.items():
            raw, other = r.material(*pair)
            row = self.data["examples"][name]
            self.assertEqual(row["inputs"], [c.digest(raw), c.digest(other)])
            self.assertEqual(row["thera"]["exit"], int(name == "undefined"))
            report = row["semaprax"]
            self.assertEqual(report["guide"], c.digest(raw))
            self.assertEqual(report["passed"], int(name == "correct"))
            self.assertEqual(report["failed"], int(name != "correct"))
            example = report["examples"][0]
            self.assertEqual(example["expected"]["value"], str(pair[1]))
            if name == "undefined":
                self.assertIn("doc-example", row["thera"]["stdout"])
                self.assertEqual(example["actual"]["codes"], ["SPX-T203"])
            else:
                self.assertEqual(example["actual"]["value"], "42")
                self.assertEqual(
                    row["thera"]["stdout"], "Checked 1 source file; 0 issues found.\n"
                )
