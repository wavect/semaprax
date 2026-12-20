"""Offline controls for the local session work comparison."""

import unittest
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import session_work


class Controls(unittest.TestCase):
    def test_only_tool_hashes_are_masked(self):
        value = {
            "tools": {"python": "sha256:one", "solver": {"version": "4"}},
            "source": "sha256:source",
            "status": "proved",
        }
        changed = {
            "tools": {"python": "sha256:two", "solver": {"version": "4"}},
            "source": "sha256:source",
            "status": "proved",
        }
        pins = {
            "sha256:one": "<changed tool:prove_body.py>",
            "sha256:two": "<changed tool:prove_body.py>",
        }
        self.assertEqual(
            session_work.semantic(value, pins), session_work.semantic(changed, pins)
        )
        changed["tools"]["solver"]["version"] = "5"
        self.assertNotEqual(
            session_work.semantic(value, pins), session_work.semantic(changed, pins)
        )
        changed["tools"]["solver"]["version"] = "4"
        changed["source"] = "sha256:other"
        self.assertNotEqual(
            session_work.semantic(value, pins), session_work.semantic(changed, pins)
        )

    def test_seven_cases_preserve_repeated_bytes(self):
        class Trial:
            @staticmethod
            def sources(language):
                return {
                    name: (language + name).encode()
                    for name in ("unchanged", "spacing", "break", "weaken", "restore")
                }

        for language in ("vera", "semaprax"):
            values = session_work.sources(Trial, language)
            self.assertEqual(len(values), 7)
            self.assertEqual(values["repeat_spacing"], values["spacing"])
            self.assertEqual(values["repeat_restore"], values["restore"])


if __name__ == "__main__":
    unittest.main()
