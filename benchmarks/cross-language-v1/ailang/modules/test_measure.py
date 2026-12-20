"""Controls for two-module locations, snapshots and replay."""

import copy
import importlib.util
from pathlib import Path
import unittest

spec = importlib.util.spec_from_file_location(
    "modules_measure", Path(__file__).with_name("measure.py")
)
m = importlib.util.module_from_spec(spec)
spec.loader.exec_module(m)


class Controls(unittest.TestCase):
    def test_fixture_sites_and_stable_identity(self):
        for language in ("ailang", "semaprax"):
            states = m.fixtures(language)
            self.assertEqual(len(states), 2)
            for i, state in enumerate(states):
                declaration, alias, calls = m.expected_sites(
                    language, state, ("score", "estimate")[i]
                )
                self.assertEqual(declaration["document"], "provider")
                self.assertEqual(alias["document"], "consumer")
                self.assertEqual(len(calls), 2)
                self.assertLess(
                    alias["range"]["start"]["line"], calls[0]["range"]["start"]["line"]
                )
            if language == "semaprax":
                for provider, consumer in states:
                    self.assertIn(b'@id("lib.score")', provider)
                    self.assertIn(b'@id("lib.score")', consumer)

    def test_expected_ranges_reject_omissions_wrong_uri_duplicates_and_report_alias(
        self,
    ):
        uris = ("file:///private/helper.spx", "file:///private/probe.spx")
        state = m.fixtures("semaprax")[0]
        decl, alias, calls = m.expected_sites("semaprax", state, "score")
        wanted = [decl, alias, *calls]
        rows = [
            {
                "uri": uris[0] if x["document"] == "provider" else uris[1],
                "range": x["range"],
            }
            for x in wanted
        ]
        actual = m.assess(rows, "references", "semaprax", uris, state, "score")
        self.assertEqual(actual["exact"], 4)
        self.assertTrue(actual["alias_observed"])
        self.assertNotIn("file:", repr(actual))
        changed_uri = copy.deepcopy(rows)
        changed_uri[0]["uri"] = "file:///other"
        for wrong in (rows[:-1], [rows[0], rows[1], rows[1], rows[3]], changed_uri):
            with self.assertRaises(ValueError):
                m.assess(wrong, "references", "semaprax", uris, state, "score")
        self.assertEqual(
            m.assess(rows[0], "definition", "semaprax", uris, state, "score")["exact"],
            1,
        )

    def test_ailang_omissions_remain_observations(self):
        state = m.fixtures("ailang")[0]
        uris = ("file:///private/helper.ail", "file:///private/probe.ail")
        decl, alias, calls = m.expected_sites("ailang", state, "score")
        result = m.assess(
            [{"uri": uris[1], "range": alias["range"]}],
            "references",
            "ailang",
            uris,
            state,
            "score",
        )
        self.assertEqual(len(result["missing"]), 3)
        self.assertEqual(len(result["unexpected"]), 1)
        self.assertTrue(result["alias_observed"])
        self.assertNotIn("file:", repr(result))

    def test_diagnostics_and_replay_are_bound(self):
        uri = "file:///private/helper.spx"
        message = {
            "jsonrpc": "2.0",
            "method": "textDocument/publishDiagnostics",
            "params": {"uri": uri, "version": 2, "diagnostics": []},
        }
        self.assertEqual(m.diagnostic(message, uri, 2, clean=True)["count"], 0)
        with self.assertRaises(ValueError):
            m.diagnostic(message, uri, 1, clean=True)
        message["params"]["diagnostics"] = [{"severity": 1}]
        with self.assertRaises(ValueError):
            m.diagnostic(message, uri, 2, clean=True)
        first = dict(
            observations=[1],
            diagnostics=[2],
            stderr_sha256="ok",
            sent_wire=[b"a", b"b"],
            received_wire=[b"c", b"d"],
        )
        m.replay(first, copy.deepcopy(first))
        for field, value in (
            ("observations", []),
            ("diagnostics", []),
            ("stderr_sha256", "bad"),
            ("sent_wire", [b"a"]),
            ("received_wire", [b"d", b"c"]),
        ):
            bad = copy.deepcopy(first)
            bad[field] = value
            with self.assertRaises(ValueError):
                m.replay(first, bad)


if __name__ == "__main__":
    unittest.main()
