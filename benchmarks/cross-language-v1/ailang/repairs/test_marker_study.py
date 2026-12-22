"""Verify independently reconstructed artifacts without launching the release."""

import json
import unittest
import marker_study as study


class Capture(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        capture = json.loads(
            (study.HERE / "markers.json").read_bytes(),
            object_pairs_hook=study.local.unique,
        )
        cls.cases = capture["cases"]
        cls.tools = capture["tools"]
        cls.enc = {
            key: study.tiktoken.get_encoding(key)
            for key in ("o200k_base", "cl100k_base")
        }

    def test_pins(self):
        self.assertEqual(self.tools["ailang"], study.AILANG_SHA)
        self.assertEqual(self.tools["tokenizer"], study.tiktoken.__version__)
        self.assertEqual(set(self.cases), {"blocked", *map(str, study.CASES)})
        for path, sha in self.tools["drivers"].items():
            self.assertEqual(study.pin(study.HERE.parents[3] / path), sha)

    def test_candidates_and_costs(self):
        for key, data in self.cases.items():
            blocked = key == "blocked"
            n = 2 if blocked else int(key)
            a, s = data["ailang"], data["semaprax"]
            ail, spx = study.prior.files(n, blocked)
            self.assertEqual(a["input"], study.costs(self.enc, ail))
            self.assertEqual(s["input"], study.costs(self.enc, spx))
            self.assertEqual(a["rewritten"], n)
            self.assertEqual(a["candidate"], study.r.digest(ail.replace(b"#", b"--")))
            self.assertEqual(a["fixed"], a["rechecked"])
            self.assertEqual(a["residual"], ["ERROR"] if blocked else [])
            if blocked:
                self.assertEqual(s["outcome"], "unsupported")
                for k in ("candidate", "summary", "preview", "runs"):
                    self.assertNotIn(k, s)
                continue
            self.assertEqual(s["outcome"], "checked")
            plan = dict(
                status="rejected",
                outcome="checked",
                candidate_sha256=s["candidate"],
                count=n,
                runs=s["runs"],
                candidate_warnings=0,
            )
            self.assertEqual(study.local.expand(spx, plan), spx.replace(b"#", b"//"))
            obj = dict(
                operation="suggest-markers",
                source_sha256=study.r.digest(spx),
                schema="semaprax.editor-buffer.v1",
                projection=plan,
            )
            wire = (
                json.dumps(obj, sort_keys=True, separators=(",", ":")).encode() + b"\n"
            )
            self.assertEqual(s["plan"], study.costs(self.enc, wire))
            self.assertEqual(
                s["summary"],
                study.costs(self.enc, study.r.encode(dict(checked=n, warnings=0))),
            )

    def test_boundaries(self):
        self.assertEqual(self.cases["129"]["semaprax"]["generalOutcome"], "limit")
        item = self.cases["128"]["semaprax"]
        self.assertEqual(item["generalOutcome"], "checked")
        for metric in self.enc:
            self.assertLess(item["plan"][metric] * 10, item["general"][metric])
        self.assertEqual(self.cases["16384"]["semaprax"]["outcome"], "checked")
