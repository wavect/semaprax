"""Controls for source, exact ranges, response ordering and traffic accounting."""

import copy
import importlib.util
from pathlib import Path
import unittest

spec = importlib.util.spec_from_file_location(
    "navigation", Path(__file__).with_name("measure.py")
)
n = importlib.util.module_from_spec(spec)
spec.loader.exec_module(n)


class Controls(unittest.TestCase):
    def test_paired_fixtures_and_independent_sites(self):
        for language in ("ailang", "semaprax"):
            first, second = n.fixtures(language)
            self.assertEqual(first.replace(b"score(", b"estimate("), second)
            for i, source in enumerate((first, second)):
                spans = n.sites(source, ("score", "estimate")[i])
                self.assertEqual(len(spans), 3)
                self.assertLess(spans[0]["start"]["line"], spans[1]["start"]["line"])
                self.assertLess(
                    spans[1]["start"]["character"], spans[2]["start"]["character"]
                )
            with self.assertRaises(ValueError):
                n.sites(first.replace(b"score(", b"other(", 1), "score")

    def test_exact_locations_and_redaction(self):
        uri = "file:///private/project/probe.spx"
        spans = n.sites(n.fixtures("semaprax")[0], "score")
        rows = [{"uri": uri, "range": span} for span in spans]
        good = n.assess(rows, uri, spans, "semaprax")
        self.assertEqual(good["exact"], 3)
        self.assertEqual(good["missing"], [])
        self.assertNotIn("file:", repr(good))
        for bad in (
            rows[:-1],
            [rows[0], rows[0], rows[2]],
            [{**rows[0], "uri": "file:///other"}, *rows[1:]],
        ):
            with self.assertRaises(ValueError):
                n.assess(bad, uri, spans, "semaprax")
            self.assertTrue(n.assess(bad, uri, spans, "ailang")["missing"])
        self.assertEqual(n.assess(None, uri, spans, "ailang")["exact"], 0)
        with self.assertRaises(ValueError):
            n.locations([{"uri": uri, "range": {}}], uri)

    def test_wire_and_observation_mutations_refuse_replay(self):
        original = {
            "observed": [{"definition": {"exact": 1}}],
            "sent_wire": [b"one", b"two"],
            "received_wire": [b"a", b"b"],
        }
        n.check_replay(original, copy.deepcopy(original))
        for key, value in (
            ("sent_wire", [b"one"]),
            ("received_wire", [b"b", b"a"]),
            ("received_wire", [b"a", b"wrong"]),
            ("observed", []),
        ):
            bad = copy.deepcopy(original)
            bad[key] = value
            with self.assertRaises(ValueError):
                n.check_replay(original, bad)


if __name__ == "__main__":
    unittest.main()
