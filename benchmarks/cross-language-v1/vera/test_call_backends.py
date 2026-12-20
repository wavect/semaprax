import copy
from pathlib import Path
import unittest
from unittest.mock import patch

import call_backends as controls


class Controls(unittest.TestCase):
    def setUp(self):
        self.source = b"source"
        self.hash = "sha256:" + "a" * 64
        tools = {
            name: self.hash
            for name in (
                "compiler",
                "runner",
                "audit",
                "check",
                "review",
                "regression",
                "policy",
                "impact",
                "run_impacted",
                "native",
                "wasm",
            )
        }
        self.report = {
            "schema": "semaprax.concrete-backends.v1",
            "authority": "none",
            "entry": "app.main",
            "source": controls.digest(self.source),
            "revision": self.hash,
            "graph": self.hash,
            "tools": tools,
            "decision": "agreed_return",
            "lanes": {
                lane: {
                    "status": "observed",
                    "outcome": {"returned": "1"},
                    ("receipt" if lane == "interpreter" else "artifact"): self.hash,
                }
                for lane in controls.LANES
            },
        }

    def validate(self, report):
        return controls.validate(
            controls.encode(report), self.source, {"returned": "1"}, self.hash
        )

    def test_return_and_failure(self):
        result = self.validate(self.report)
        self.assertEqual(result["lanes"]["native"]["outcome"], {"returned": "1"})
        bad = copy.deepcopy(self.report)
        bad["decision"] = "agreed_failure"
        for row in bad["lanes"].values():
            row["outcome"] = {"failure": "requires"}
        result = controls.validate(
            controls.encode(bad), self.source, {"failure": "requires"}, self.hash
        )
        self.assertEqual(result["lanes"]["wasm"]["outcome"], {"failure": "requires"})

    def test_refuses_bad_reports(self):
        mutations = (
            lambda r: r.update(source=self.hash),
            lambda r: r.update(decision="incomplete"),
            lambda r: r["lanes"]["wasm"].update(outcome={"returned": "2"}),
            lambda r: r["lanes"]["native"].update(status="unavailable"),
            lambda r: r["tools"].update(audit="wrong"),
            lambda r: r["lanes"]["interpreter"].update(receipt="/private/path"),
        )
        for mutate in mutations:
            report = copy.deepcopy(self.report)
            mutate(report)
            with self.subTest(mutate=mutate), self.assertRaises(ValueError):
                self.validate(report)
        with self.assertRaises(ValueError):
            controls.validate(b'{"schema":1,"schema":2}', self.source, {}, self.hash)

    def test_discards_untrusted_extras(self):
        self.report["private"] = "/private/path"
        self.report["lanes"]["native"]["extra"] = "/private/path"
        self.assertNotIn(b"/private/path", controls.encode(self.validate(self.report)))

    def test_subprocess_failure_refuses(self):
        class Failed:
            returncode = 1
            stdout = b""
            stderr = b""

        with (
            patch.object(controls, "AUDIT", Path(__file__)),
            patch.object(controls, "HERE", Path(__file__).parent),
            patch.object(Path, "read_bytes", return_value=b"data"),
            patch.object(Path, "is_dir", return_value=True),
            patch.object(controls.subprocess, "run", return_value=Failed()),
        ):
            with self.assertRaisesRegex(ValueError, "audit failed"):
                controls.run(
                    Path("/compiler"), Path("/scratch"), Path("/clang"), Path("/node")
                )
