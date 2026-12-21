"""Verify the tenth study and both earlier editor replays offline."""

import json
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
import discovery as d
import scale
import scale_rename

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "intent"))
import editor_history


PINS = {
    "intent": "sha256:35a59f914155787903234e4c3e1c42a09b068adff683d4c38a2cf8921d9c102f",
    "scale": "sha256:978fd367d5d6a663589b27d962f439eca6379c6f6ee0d7dbcd9c04f1571f3525",
    "tenth": "sha256:caeb9c4897ddb82cd1fad8c82f5de1baea02ab09afa4314bc0cead3879422f75",
    "discovery": "sha256:a0aa86700ffee0dfb6f8c368bd6b5cc3c0d63e1b58a036e4d5b764a4c3164dd3",
    "ninth": "sha256:7857cb6cadf348de009ac8a22ad2184c55012a4f84eb22922ed426a524757386",
    "workspace": d.PRIOR,
}


def archive(testcase, name):
    raw = (d.c.HERE / (name + ".json")).read_bytes()
    testcase.assertEqual(d.c.digest(raw), PINS[name], name)
    return json.loads(raw)


def check_history(testcase, data, discovery, workspace):
    raw = (d.c.HERE.parent / "intent" / "intent.json").read_bytes()
    testcase.assertEqual(d.c.digest(raw), PINS["intent"])
    history = json.loads(raw)["history"]
    testcase.assertEqual(set(history), {"schema", "tools", "scale_digest"})
    testcase.assertEqual(history["schema"], "semaprax.intent.history.v1")
    tools = history["tools"]
    testcase.assertEqual(set(tools), set(data["tools"]))
    testcase.assertEqual(tools["baseline"], data["tools"]["baseline"])
    inner = d.c.digest(d.encode(workspace | {"tools": tools}))
    middle = d.c.digest(d.encode(discovery | {"tools": tools, "replay": inner}))
    expected = data | {"tools": tools, "replay": middle}
    testcase.assertEqual(history["scale_digest"], d.c.digest(d.encode(expected)))
    # Keep every tenth-study driver pinned, including project_calls.py.
    # Only the contract integration and its four direct callers changed.
    old = data["tools"]["drivers"]
    current = tools["drivers"]
    changed = {
        f"scripts/editor_lsp/{name}.py"
        for name in ("server", "project", "project_session", "session")
    }
    testcase.assertEqual(
        set(current), set(old) | {"scripts/editor_lsp/project_contracts.py"}
    )
    for path in old.keys() - changed:
        testcase.assertEqual(current[path], old[path], path)
    for path, digest in editor_history.current_drivers(testcase, current).items():
        testcase.assertEqual(d.c.digest((d.c.ROOT / path).read_bytes()), digest, path)


def check_scale_replay(testcase):
    """Rebuild the digest chain without executing the archived tools."""
    data = archive(testcase, "scale")
    previous = archive(testcase, "discovery")
    workspace = archive(testcase, "workspace")
    testcase.assertEqual(data["schema"], "semaprax.thera.scale.v1")
    testcase.assertEqual(data["thera_revision"], d.c.THERA)
    testcase.assertEqual(data["baseline"], PINS["discovery"])
    testcase.assertEqual(previous["baseline"], PINS["workspace"])
    tools = data["tools"]
    testcase.assertEqual(tools["baseline"], workspace["tools"]["baseline"])
    # All observations are retained. The nested digest changes because the
    # editor and compiler pins used for the live replay belong to this run.
    inner = d.c.digest(d.encode(workspace | {"tools": tools}))
    replay = previous | {"tools": tools, "replay": inner}
    testcase.assertEqual(data["replay"], d.c.digest(d.encode(replay)))
    old = previous["tools"]["drivers"]
    current = tools["drivers"]
    changed = {
        f"scripts/editor_lsp/{name}.py"
        for name in (
            "launch",
            "module_rename",
            "modules",
            "project",
            "server",
            "session",
            "worker",
        )
    }
    added = {
        "scripts/editor_lsp/project_rename.py",
        "scripts/editor_lsp/project_session.py",
    }
    testcase.assertEqual(set(current), set(old) | added)
    for path in old.keys() - changed:
        testcase.assertEqual(current[path], old[path], path)
    check_history(testcase, data, previous, workspace)
    for drivers in (previous["drivers"], data["drivers"]):
        for path, sha in drivers.items():
            testcase.assertEqual(d.c.digest((d.c.ROOT / path).read_bytes()), sha, path)
    for module in (scale, scale_rename):
        path = Path(module.__file__).resolve().relative_to(d.c.ROOT)
        testcase.assertIn(str(path), data["drivers"])


class Scale(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.data = json.loads((d.c.HERE / "scale.json").read_bytes())

    def test_pins_and_replay(self):
        check_scale_replay(self)
        paired = archive(self, "tenth")
        for key in ("compiler", "runtime", "sdk", "frontend"):
            self.assertEqual(self.data["tools"][key], paired["tools"][key])
        self.assertEqual(paired["tools"]["drivers"], d.live.local_pins())

    def test_rename(self):
        scale_rename.check(self, self.data["rename"])

    def test_lookup_and_wide(self):
        scale.verify(self.data)

    def test_outcomes(self):
        paired = archive(self, "tenth")
        previous = archive(self, "ninth")
        self.assertEqual(paired["thera_revision"], d.c.THERA)
        for key in ("upstream", "totals"):
            self.assertEqual(paired[key], previous[key])
        self.assertEqual(set(paired["cases"]), set(previous["cases"]))
        for key, value, _ in d.live.sources():
            row = paired["cases"][key]
            prior = previous["cases"][key]
            self.assertEqual(row["source"], prior["source"])
            self.assertEqual(row["expected"], prior["expected"])
            self.assertEqual(row.get("thera"), prior.get("thera"))
            d.c.agree(row["spx"]["lanes"], value)
