"""Opt-in bounded map lookup/group contract proof and replay."""

import importlib.util
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

HERE = Path(__file__).resolve().parent
SPX = os.environ.get("SPX", "")
SOLVER = str(Path(sys.executable).absolute())
TMPDIR = os.environ.get("TMPDIR", "")
SOURCE = (HERE / "map-counts.spx").read_text()


@unittest.skipUnless(
    SPX
    and Path(SPX).is_absolute()
    and TMPDIR
    and Path(TMPDIR).is_absolute()
    and importlib.util.find_spec("z3"),
    "absolute SPX and TMPDIR plus z3 required",
)
class MapContracts(unittest.TestCase):
    def test_map_lookup_group_and_replay(self):
        with tempfile.TemporaryDirectory(prefix="map-contracts-", dir=TMPDIR) as work:
            root = Path(work).resolve()
            source, receipt = root / "maps.spx", root / "full.json"

            def verify(text, code, *extra):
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

            raw, good = verify(SOURCE, 0)
            self.assertEqual(good["status"], "proved")
            self.assertEqual(good["engine"], "map_contracts")
            self.assertEqual(good["authority"], "none")
            rows = {r["id"]: r for r in good["analysis"]["functions"]}
            self.assertEqual(rows["counts.get"]["status"], "proved")
            self.assertEqual(rows["counts.group"]["status"], "proved")
            self.assertEqual(
                {o["length"] for o in rows["counts.get"]["obligations"]}, set(range(5))
            )
            self.assertTrue(
                all(o["status"] == "proved" for o in rows["counts.get"]["obligations"])
            )
            receipt.write_bytes(raw)
            replay, _ = verify(SOURCE, 0, "--replay", receipt)
            self.assertEqual(replay, raw)
            verify(SOURCE + "\n", 2, "--replay", receipt)

            body = "{\n    counts.get_or(key, 0)\n}"
            for label, replacement, id in [
                ("miss", "{\n    counts.get_or(key, 1)\n}", "counts.get"),
                (
                    "hit",
                    "{\n    if map_has<i64, i64>(counts, key) { 0 } else { counts.get_or(key, 0) }\n}",
                    "counts.get",
                ),
                ("duplicate", None, "counts.group"),
            ]:
                changed = (
                    SOURCE.replace("m.insert(b, n + 1);", "m.insert(b, 1);")
                    if replacement is None
                    else SOURCE.replace(body, replacement)
                )
                self.assertNotEqual(changed, SOURCE, label)
                _, failure = verify(changed, 3)
                self.assertEqual(failure["status"], "refuted", label)
                row = next(r for r in failure["analysis"]["functions"] if r["id"] == id)
                self.assertEqual(row["status"], "refuted", label)
                failed = next(o for o in row["obligations"] if o["status"] == "refuted")
                replay = failed["replay"]
                self.assertEqual(replay["mode"], "interpreter_trace")
                self.assertEqual(replay["failure"]["phase"], "ensures")
                self.assertEqual(replay["status"]["domain_id"], "semaprax.contract.v1")
                self.assertEqual(replay["status"]["code"], 2)
                self.assertTrue(replay["trace"])
                if label == "miss":
                    self.assertEqual(replay["args"][0], [])
                elif label == "hit":
                    table, key = replay["args"]
                    self.assertNotEqual(dict(table)[key], 0)
                else:
                    a, b, key = replay["args"]
                    self.assertEqual(a, b)
                    self.assertEqual(key, b)
            wrong = SOURCE.replace(
                "result == if a == b { 1usize } else { 2usize }", "result == 2usize"
            )
            _, bad = verify(wrong, 3)
            row = next(
                r for r in bad["analysis"]["functions"] if r["id"] == "counts.size"
            )
            a, b = row["obligations"][0]["replay"]["args"]
            self.assertEqual(a, b)
            # A full table still admits replacement. A second distinct key
            # requires more capacity. Only the former has a total result.
            small = SOURCE.replace("map_new<i64, i64>(2);", "map_new<i64, i64>(1);", 1)
            _, risk = verify(small, 4)
            self.assertEqual(risk["analysis"]["reason"], "map operation may fail")
            same = small.replace(
                "fn grouped(a: i64, b: i64, key: i64) -> i64",
                "fn grouped(a: i64, b: i64, key: i64) -> i64\n    requires a == b",
            )
            verify(same, 0)
            for unsafe in [
                SOURCE.replace(
                    "map_key_at<i64, i64>(m, 0)", "map_value_at<i64, i64>(m, m.len())"
                ),
                SOURCE.replace("m.get_or(b, 0)", "m.get_or(a, a + 1)"),
            ]:
                self.assertNotEqual(unsafe, SOURCE)
                _, result = verify(unsafe, 4)
                self.assertEqual(result["analysis"]["reason"], "map operation may fail")
            wide = SOURCE.replace("counts.len() <= 4", "counts.len() <= 5")
            _, incomplete = verify(wide, 4)
            self.assertEqual(incomplete["status"], "incomplete")
            self.assertEqual(incomplete["engine"], "map_contracts")

    def test_solver_unknown_and_unrecognized_operation(self):
        sys.path.insert(0, str(HERE))
        self.addCleanup(sys.path.pop, 0)
        import compiler_verify
        import map_contracts
        import review

        data = SOURCE.encode()
        compiler = Path(SPX)
        raw, binary = review.compile_snapshot(compiler, data)

        def check(wire):
            return compiler_verify.check(compiler, data, wire, binary, None)

        with patch.object(
            map_contracts.z3.Solver, "check", return_value=map_contracts.z3.unknown
        ):
            result = check(raw)
        self.assertEqual(
            (result["status"], result["reason"]), ("incomplete", "solver_unknown")
        )
        graph = review.decode(raw)
        node = next(n for n in graph["nodes"] if n.get("id") == "counts.get")
        node["body"]["tail"]["callee"] = "forged.get_or"
        self.assertEqual(check(review.encode(graph))["status"], "incomplete")


if __name__ == "__main__":
    unittest.main()
