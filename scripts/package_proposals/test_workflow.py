"""Exercise real local drafts against the selected compiler without network access."""

import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parent))
import fixtures  # noqa: E402
import workflow as w  # noqa: E402

SPX = Path(os.environ.get("SPX", ""))


def row(root, name, allowed=True):
    return dict(
        name=name, revision=w.snapshot(root / "consumers" / name), local_draft=allowed
    )


@unittest.skipUnless(SPX.is_absolute() and SPX.is_file(), "absolute SPX required")
class Live(unittest.TestCase):
    def test_population(self):
        with tempfile.TemporaryDirectory() as work:
            self.exercise(Path(work).resolve())

    def exercise(self, work):
        root, outbox = work / "inputs", work / "outbox"
        for path in (root, outbox):
            path.mkdir(mode=0o700)

        def run(*args):
            return subprocess.check_output([SPX, *args], cwd=work, timeout=30)

        release = fixtures.setup(run, root)
        population = root / "consumers"
        direct = population / "direct"
        note = direct / "unrelated.txt"
        note.write_text("uncommitted local work")
        broken = shutil.copytree(direct, population / "broken")
        tests = broken / "src/tests.spx"
        self.assertIn(">= 42", tests.read_text())
        tests.write_text(tests.read_text().replace(">= 42", "== 42"))
        run("lock", broken, "--write")
        self.assertTrue(json.loads(run("test", broken, "--json"))["passed"])
        stale = shutil.copytree(direct, population / "stale")
        (stale / "semaprax.lock").write_text("stale")
        entries = [row(root, name) for name in ("broken", "diamond", "direct", "stale")]
        entries.insert(
            1, dict(name="declined", revision=entries[0]["revision"], local_draft=False)
        )
        index = dict(
            schema=w.INDEX,
            consumers=entries,
            release=release,
            issued=1000,
            expires=2000,
        )
        consent = root / "consent.json"
        consent.write_bytes(w.encode(index))
        settings = SimpleNamespace(
            compiler=SPX,
            root=root,
            outbox=outbox,
            pin=w.digest(consent.read_bytes()),
            at=1500,
            release="vendor.base@1.1.0",
            allow_local_drafts=True,
        )
        for override in [
            {"release": "vendor.base@1.2.0"},
            {"pin": "sha256:" + "0" * 64},
            {"at": 2000},
            {"allow_local_drafts": False},
        ]:
            with patch.dict(vars(settings), override), self.assertRaises(ValueError):
                w.execute(settings)
        self.assertEqual(list(outbox.iterdir()), [])
        before = w.snapshot(population)
        result = w.execute(settings)
        self.assertEqual(result["status"], "partial")
        results = result["consumers"]
        self.assertEqual(
            [(r["status"], r.get("stage")) for r in results],
            [
                ("refused", "tests"),
                ("declined", None),
                ("prepared", None),
                ("prepared", None),
                ("refused", "lock"),
            ],
            result,
        )
        self.assertEqual(result["outbound"], 0)
        self.assertEqual(
            results[2]["paths"],
            [["vendor.left", "vendor.base"], ["vendor.right", "vendor.base"]],
        )
        self.assertEqual(results[3]["paths"], [["vendor.base"]])
        for r in results[2:4]:
            folder = outbox / r["draft"]
            self.assertFalse((folder / "project/unrelated.txt").exists())
            proposal = json.loads((folder / "proposal.json").read_bytes())["proposal"]
            self.assertEqual(proposal["direct"], r["name"] == "direct")
            self.assertEqual(proposal["release"]["version"], "1.1.0")
            self.assertEqual(proposal["tests"]["passed"], True)
            self.assertIn("consumer.tests.test_value", proposal["tests"]["cases"])
            self.assertEqual(
                proposal["changes"][0]["capabilities"], {"added": [], "removed": []}
            )
            for file, field in (
                ("semaprax.toml", "manifest"),
                ("semaprax.lock", "lock"),
            ):
                self.assertEqual(
                    w.digest((folder / "project" / file).read_bytes()), proposal[field]
                )
        self.assertEqual(w.snapshot(population), before)
        self.assertEqual(len(list(outbox.iterdir())), 2)
        self.assertEqual(note.read_text(), "uncommitted local work")

        # A refreshed population index cannot cause repeat deliveries.
        index["consumers"] = entries[2:4]
        consent.write_bytes(w.encode(index))
        settings.pin = w.digest(consent.read_bytes())
        cli = [
            sys.executable,
            "-IB",
            w.__file__,
            "prepare",
            "--compiler",
            SPX,
            "--root",
            root,
            "--outbox",
            outbox,
            "--pin",
            settings.pin,
            "--release",
            settings.release,
            "--at",
            "1500",
            "--allow-local-drafts",
        ]
        again = json.loads(subprocess.check_output(cli, timeout=30))
        self.assertEqual(
            [r["status"] for r in again["consumers"]], ["already_prepared"] * 2
        )
        self.assertEqual(len(list(outbox.iterdir())), 2)
        note.write_text("edited after consent")
        self.assertEqual(w.execute(settings)["consumers"][1]["status"], "refused")
        note.write_text("uncommitted local work")
        (outbox / results[3]["draft"] / "project/semaprax.lock").write_text("altered")
        self.assertEqual(w.execute(settings)["consumers"][1]["status"], "refused")
        self.assertEqual(w.snapshot(population), before)

        # Simulate withdrawal and release drift between testing and delivery.
        index["consumers"] = entries[3:4]
        consent.write_bytes(w.encode(index))
        settings.pin = w.digest(consent.read_bytes())
        settings.outbox = work / "fresh"
        settings.outbox.mkdir(mode=0o700)
        catalog = root / "catalog/index.json"
        for victim in (consent, catalog, note):
            old = victim.read_bytes()

            def change(*args):
                victim.write_bytes(old + b" ")
                args[2].mkdir()
                return {"tests": {}}

            with patch.object(w.candidate, "prepare", side_effect=change):
                denied = w.execute(settings)["consumers"][0]
            self.assertEqual(
                (denied["status"], denied["stage"]), ("refused", "dispatch")
            )
            self.assertEqual(list(settings.outbox.iterdir()), [])
            victim.write_bytes(old)


if __name__ == "__main__":
    unittest.main()
