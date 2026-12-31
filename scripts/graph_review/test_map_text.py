"""Opt-in bounded UTF-8 map proof and real witness replay."""

import importlib.util
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

HERE = Path(__file__).resolve().parent
SPX = os.environ.get("SPX", "")
TMPDIR = os.environ.get("TMPDIR", "")
SOLVER = str(Path(sys.executable).absolute())
SOURCE = (HERE / "map-text.spx").read_text()


@unittest.skipUnless(
    SPX
    and Path(SPX).is_absolute()
    and TMPDIR
    and Path(TMPDIR).is_absolute()
    and importlib.util.find_spec("z3"),
    "absolute SPX and TMPDIR plus z3 required",
)
class MapText(unittest.TestCase):
    def test_string_key_map_proof_replay_and_bounds(self):
        with tempfile.TemporaryDirectory(prefix="map-text-", dir=TMPDIR) as work:
            root = Path(work).resolve()
            source, receipt = root / "input.spx", root / "full.json"

            def run(text, code, *extra):
                source.write_text(text)
                out = subprocess.run(
                    [
                        SPX,
                        "verify",
                        "--contracts",
                        str(source),
                        "--solver",
                        SOLVER,
                        "--scratch",
                        str(root),
                        "--full",
                        *map(str, extra),
                    ],
                    cwd=root,
                    capture_output=True,
                    timeout=120,
                )
                self.assertEqual(out.returncode, code, (out.stdout[-1000:], out.stderr))
                if code == 2:
                    self.assertEqual(out.stdout, b"")
                    return None, None
                return out.stdout, json.loads(out.stdout)

            raw, good = run(SOURCE, 0)
            self.assertEqual(good["status"], "proved")
            self.assertEqual(good["engine"], "map_contracts")
            scope = good["analysis"]["scope"]
            self.assertEqual(scope["map"], "Map<string, i64>")
            self.assertEqual(scope["max_replay_bytes_per_string"], 256)
            self.assertEqual(scope["max_borrowed_length"], 4)
            rows = {r["id"]: r for r in good["analysis"]["functions"]}
            for id in ("map_text.lookup", "map_text.empty_nul", "map_text.unicode"):
                self.assertEqual(rows[id]["status"], "proved")
            self.assertEqual(
                {o["length"] for o in rows["map_text.lookup"]["obligations"]}, {0, 1, 2}
            )
            receipt.write_bytes(raw)
            replay, _ = run(SOURCE, 0, "--replay", receipt)
            self.assertEqual(replay, raw)
            run(SOURCE + "\n", 2, "--replay", receipt)

            constrained = SOURCE.replace(
                "    requires map_len(counts) <= 2",
                "    requires map_len(counts) <= 2\n"
                '    requires key == "é" && map_has(counts, "é") && map_get_or(counts, "é", 0) == 7',
            )
            wrong = constrained.replace(
                "{\n    map_get_or(counts, key, 0)\n}", "{\n    0\n}", 1
            )
            self.assertNotEqual(wrong, constrained)
            _, bad = run(wrong, 3)
            self.assertEqual(bad["status"], "refuted")
            row = next(
                r for r in bad["analysis"]["functions"] if r["id"] == "map_text.lookup"
            )
            failure = next(o for o in row["obligations"] if o["status"] == "refuted")
            replay = failure["replay"]
            self.assertEqual(replay["mode"], "interpreter_trace")
            self.assertEqual(replay["failure"]["phase"], "ensures")
            self.assertEqual(replay["status"]["code"], 2)
            self.assertEqual(replay["args"], [[["é", 7]], "é"])
            self.assertTrue(replay["trace"])
            # Swapping a byte-distinct key or value invalidates the receipt.
            for forged in (["e\u0301", 7], ["é", 8]):
                replay["args"][0][0] = forged
                receipt.write_text(
                    json.dumps(
                        bad, ensure_ascii=False, sort_keys=True, separators=(",", ":")
                    )
                    + "\n"
                )
                run(wrong, 2, "--replay", receipt)

            unbounded = SOURCE.replace("    requires map_len(counts) <= 2\n", "")
            _, incomplete = run(unbounded, 4)
            self.assertEqual(incomplete["status"], "incomplete")
            self.assertEqual(incomplete["engine"], "map_contracts")


if __name__ == "__main__":
    unittest.main()
