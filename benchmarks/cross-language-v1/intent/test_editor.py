"""Verify every framed exchange and its nested historical replay offline."""

import json
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
import editor as e  # noqa: E402
import editor_history as history  # noqa: E402


class Editor(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.data = history.archive()
        cls.rows = cls.data["sessions"]
        cls.enc = e.c.encoders()

    def msg(self, session, key):
        return e.unpack(self.rows[session][key]["wire"].encode())

    def test_pins_and_history(self):
        self.assertEqual(self.data["schema"], "semaprax.intent-editor.v1")
        tools = self.data["tools"]
        self.assertEqual(tools["drivers"], e.drivers())
        self.assertEqual(tools["upstream"], e.l.r.s.UPSTREAM)
        self.assertEqual(tools["history"], e.ARCHIVES)
        for path, sha in e.ARCHIVES.items():
            self.assertEqual(e.l.digest(e.HERE / path), sha)
        prior = json.loads((e.HERE / "intent.json").read_bytes())["history"]
        current = history.current_drivers(self, prior["tools"]["drivers"])
        for path, sha in current.items():
            self.assertEqual(history.digest((e.c.ROOT / path).read_bytes()), sha, path)
        chain = self.data["history"]
        inputs = chain["tools"]
        self.assertEqual(inputs["compiler"], "sha256:" + tools["binaries"]["compiler"])
        self.assertEqual(inputs["baseline"], prior["tools"]["baseline"])
        scale = e.history.scale
        latest = e.history._archive("scale", e.history.PRIOR)
        discovery = e.history._archive("discovery", latest["baseline"])
        workspace = e.history._archive("workspace", discovery["baseline"])
        inner = history.digest(scale.encode(workspace | {"tools": inputs}))
        middle = history.digest(
            scale.encode(discovery | {"tools": inputs, "replay": inner})
        )
        self.assertEqual(
            chain["scale_digest"],
            history.digest(scale.encode(latest | {"tools": inputs, "replay": middle})),
        )

    def test_every_frame_and_token_cost(self):
        self.assertEqual(
            set(self.rows),
            {"intent", "default", "checked", "compact", "full", "located", "lint"},
        )
        for mode, session in self.rows.items():
            for name, row in session.items():
                with self.subTest(mode=mode, name=name):
                    self.assertEqual(
                        row["cost"], e.c.measure(row["wire"].encode(), self.enc)
                    )
                    for raw, cost in zip(row["requests"], row["sent"], strict=True):
                        self.assertEqual(cost, e.c.measure(raw.encode(), self.enc))
                        self.assertEqual(e.unpack(raw.encode())["jsonrpc"], "2.0")
                    message = self.msg(mode, name)
                    self.assertEqual(
                        message.get("id"),
                        e.unpack(row["requests"][-1].encode()).get("id"),
                    )
                    self.assertNotIn("error", message)

        def exchange(mode, model):
            return sum(
                self.rows[mode][key]["cost"][model]
                + sum(r[model] for r in self.rows[mode][key]["sent"])
                for key in ("initialize", "open")
            )

        for model in ("o200k_base", "cl100k_base"):
            self.assertLess(exchange("lint", model), exchange("intent", model))
            self.assertGreater(exchange("located", model), exchange("intent", model))

    def test_coverage_and_errors(self):
        def diagnostics(mode, key):
            return self.msg(mode, key)["params"]["diagnostics"]

        intent = diagnostics("intent", "open")
        self.assertEqual(len(intent), 4)
        self.assertTrue(
            all(x["source"] == "linter" and x["severity"] == 2 for x in intent)
        )
        for row in intent:
            area = row["range"]
            self.assertEqual(area["end"]["character"] - area["start"]["character"], 1)
        self.assertEqual(
            [x["source"] for x in diagnostics("intent", "broken")],
            ["checker"] + ["linter"] * 5,
        )
        self.assertEqual(diagnostics("default", "open"), [])
        self.assertEqual(
            diagnostics("checked", "broken"), diagnostics("default", "broken")
        )
        self.assertEqual(
            [x["code"] for x in diagnostics("checked", "broken")], ["SPX-T202"]
        )
        for mode in ("intent", "default", "checked"):
            self.assertEqual(diagnostics(mode, "close"), [])
            for left, right in zip(
                diagnostics(mode, "open"), diagnostics(mode, "restored"), strict=True
            ):
                for key in ("range", "message", "severity"):
                    self.assertEqual(left[key], right[key])

    def test_projections_and_unchanged(self):
        full = self.msg("full", "open")["result"]
        self.assertEqual(
            full["items"], self.msg("checked", "open")["params"]["diagnostics"]
        )
        self.assertEqual(len(full["items"]), 7)
        compact = self.msg("compact", "open")["result"]
        self.assertEqual(
            compact["items"],
            [
                {k: r[k] for k in ("severity", "range", "message")}
                for r in full["items"]
            ],
        )
        for mode in ("compact", "full"):
            self.assertEqual(
                self.msg(mode, "unchanged")["result"],
                dict(kind="unchanged", resultId=full["resultId"]),
            )
            self.assertNotEqual(
                self.msg(mode, "identical")["result"]["resultId"], full["resultId"]
            )
            self.assertEqual(
                self.msg(mode, "focus")["result"]["items"][0]["subject"], "spec"
            )
        for mode in ("lint", "located"):
            self.assertEqual(self.msg(mode, "recovery")["result"], full)
            self.assertEqual(
                self.msg(mode, "open")["result"], self.msg("full", "lines")["result"]
            )
        lines = self.msg("lint", "open")["result"]
        self.assertEqual(
            [x[:2] for x in lines["items"]], [x["data"]["span"] for x in full["items"]]
        )
        self.assertEqual(
            [x[-1] for x in lines["items"]],
            [
                "no contracts",
                "no ensures",
                "contract only",
                "unused parameter",
                "ensures true",
                "never reassigned",
                "never reassigned",
            ],
        )
        self.assertEqual(lines["incomplete"], 0)
        self.assertEqual(len(self.msg("full", "inventory")["result"]["items"]), 7)

    def test_transaction(self):
        (action,) = self.msg("checked", "action")["result"]
        (change,) = action["edit"]["documentChanges"]
        self.assertEqual(len(change["edits"]), 3)
        self.assertEqual(change["textDocument"]["version"], 4)
        self.assertFalse(self.msg("checked", "stale")["result"])
        self.assertEqual(self.msg("checked", "fixed")["params"]["diagnostics"], [])
        passed = self.msg("checked", "repair_delta")["result"]
        self.assertTrue(passed["passed"])
        self.assertEqual(
            passed["after"], history.digest(e.l.REPAIR.replace(b"_hint", b"hint"))
        )
        self.assertEqual(passed["counts"]["removed"], 1)
        failed = self.msg("checked", "regression")["result"]
        self.assertFalse(failed["passed"])
        self.assertEqual(
            failed["counts"], dict(added=1, removed=1, dropped=0, retained=0)
        )
