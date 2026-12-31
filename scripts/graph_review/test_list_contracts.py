"""Opt-in bounded list contract proof and interpreter replay acceptance."""

import json
import os
from pathlib import Path
import subprocess
import sys
from unittest.mock import patch
import tempfile
import unittest

SPX = os.environ.get("SPX", "")
PY = sys.executable
TMPDIR = os.environ.get("TMPDIR", "")
SOURCE = """module example.lists;
@id("example.sorted")
fn sorted(v: Vec<i64>) -> Vec<i64>
    requires v.len() <= 6usize
    requires forall x in v: x >= 0
    ensures result.len() == v.len()
    ensures forall i in 1..result.len(): result[i - 1] <= result[i]
    ensures forall x in result: x >= 0
{ let mut w = v.clone(); w.sort(); w }
@id("app.main")
fn main() -> i64 ensures result == 0 { 0 }
"""


@unittest.skipUnless(
    all(p and Path(p).is_absolute() for p in (SPX, PY, TMPDIR)),
    "absolute SPX, PY with z3, and TMPDIR required",
)
class ListContracts(unittest.TestCase):
    def test_sort_clone_replay_bounds_and_interpreter(self):
        with tempfile.TemporaryDirectory(prefix="list-contracts-", dir=TMPDIR) as work:
            root = Path(work).resolve()
            source = root / "lists.spx"
            receipt = root / "receipt.json"

            def verify(text, code, *extra):
                source.write_text(text)
                out = subprocess.run(
                    [
                        SPX,
                        "verify",
                        "--contracts",
                        str(source),
                        "--solver",
                        PY,
                        "--scratch",
                        str(root),
                        *map(str, extra),
                    ],
                    cwd=root,
                    capture_output=True,
                    timeout=120,
                )
                self.assertEqual(out.returncode, code, (out.stdout[-900:], out.stderr))
                if code == 2:
                    self.assertEqual(out.stdout, b"")
                    return None, None
                return out.stdout, json.loads(out.stdout)

            raw, good = verify(SOURCE, 0, "--full")
            self.assertEqual(good["status"], "proved")
            self.assertEqual(good["engine"], "list_contracts")
            self.assertEqual(good["authority"], "none")
            receipt.write_bytes(raw)
            _, replay = verify(SOURCE, 0, "--replay", receipt)
            self.assertEqual(replay["status"], "proved")

            unsorted = SOURCE.replace(
                "{ let mut w = v.clone(); w.sort(); w }", "{ v.clone() }"
            )
            verify(unsorted, 2, "--replay", receipt)
            _, bad = verify(unsorted, 3, "--full")
            self.assertEqual(bad["status"], "refuted")
            self.assertEqual(bad["engine"], "list_contracts")
            row = next(
                r for r in bad["analysis"]["functions"] if r["id"] == "example.sorted"
            )
            replay = next(
                o["replay"] for o in row["obligations"] if o["status"] == "refuted"
            )
            self.assertEqual(replay["failure"]["phase"], "ensures")
            self.assertEqual(replay["status"]["code"], 2)
            values = replay["args"][0]
            self.assertIsInstance(values, list)
            index = replay["failure"]["index"]
            self.assertIs(type(index), int)
            self.assertEqual(
                index,
                next(
                    i
                    for i in range(1, len(values))
                    if int(values[i - 1]) > int(values[i])
                ),
            )

            wide = SOURCE.replace("<= 6usize", "<= 9usize")
            _, incomplete = verify(wide, 4, "--full")
            self.assertEqual(incomplete["status"], "incomplete")
            self.assertEqual(incomplete["engine"], "list_contracts")

            self.assertEqual(
                incomplete["analysis"]["reason"], "unsupported list length bound"
            )
            _, excluded = verify(
                SOURCE.replace(
                    "requires forall", "requires v.len() > 6usize\n    requires forall"
                ),
                4,
            )
            self.assertEqual(excluded["reason"], "empty_domain")
            _, unclaimed = verify(
                SOURCE + '@id("other") fn other() -> i64 ensures result == 0 { 1 }\n', 4
            )
            self.assertEqual(unclaimed["reason"], "unsupported list profile")
            for text, domain, index in [
                (SOURCE.replace("1..result", "0..result"), "arithmetic", 0),
                (SOURCE.replace("result[i - 1]", "result[result.len()]"), "vec", 1),
                (
                    SOURCE.replace("in result: x >= 0", "in result: x >= 1"),
                    "contract",
                    0,
                ),
            ]:
                _, explained = verify(text, 3, "--explain")
                (failure,) = explained["failures"]
                self.assertEqual(failure["index"], index)
                self.assertEqual(
                    failure["status"]["domain_id"], f"semaprax.{domain}.v1"
                )

            def execute(text, values, expected, code):
                checks = " && ".join(
                    [f"out.len() == {len(expected)}usize"]
                    + [f"out[{i}usize] == {n}" for i, n in enumerate(expected)]
                )
                main = f"fn main() -> i64 {{ let out = sorted({values}); if {checks} {{ 0 }} else {{ 1 }} }}"
                source.write_text(
                    text.replace("fn main() -> i64 ensures result == 0 { 0 }", main)
                )
                out = subprocess.run(
                    [
                        SPX,
                        "interpret",
                        str(source),
                        "--function",
                        "app.main",
                        "--contract-trace",
                    ],
                    cwd=root,
                    capture_output=True,
                    timeout=30,
                )
                self.assertEqual(out.returncode, code, (values, out.stderr))
                return json.loads(out.stdout)

            for values, expected in [
                ([], []),
                ([3], [3]),
                ([1, 2, 4], [1, 2, 4]),
                ([4, 1, 2, 1], [1, 1, 2, 4]),
            ]:
                self.assertEqual(
                    execute(SOURCE, values, expected, 0)["outcome"],
                    dict(kind="returned", value=0),
                )
            trace = execute(unsorted, [3, 5, 2], [2, 3, 5], 1)
            self.assertEqual(
                trace["outcome"]["status"]["domain_id"], "semaprax.contract.v1"
            )
            self.assertEqual(
                [
                    e["outcome"]
                    for e in trace["events"]
                    if e["function"].endswith("#forall_2_at")
                ],
                ["passed", "failed"],
            )

    def test_unknown_and_helper_integrity(self):
        sys.path.insert(0, str(Path(__file__).resolve().parent))
        self.addCleanup(sys.path.pop, 0)
        import compiler_verify
        import list_contracts
        import review

        data = SOURCE.encode()
        compiler = Path(SPX)
        raw, binary = review.compile_snapshot(compiler, data)

        def check(wire):
            return compiler_verify.check(compiler, data, wire, binary, None)

        with patch.object(
            list_contracts.z3.Solver, "check", return_value=list_contracts.z3.unknown
        ):
            result = check(raw)
        self.assertEqual(
            (result["status"], result["reason"]), ("incomplete", "solver_unknown")
        )
        for name in ("vec_copied_i64", "forall_2"):
            graph = review.decode(raw)
            helper = next(n for n in graph["nodes"] if n.get("name") == name)
            helper["body"]["statements"].pop()
            self.assertEqual(check(review.encode(graph))["status"], "incomplete")


if __name__ == "__main__":
    unittest.main()
