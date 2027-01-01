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

    def test_lookup_helper_and_replayed_failures(self):
        here = Path(__file__).resolve().parent
        program = (here / "list-lookup.spx").read_text()
        with tempfile.TemporaryDirectory(prefix="list-lookup-", dir=TMPDIR) as work:
            root = Path(work).resolve()
            source = root / "lookup.spx"
            # The proof covers the same helper shipped to the consumer.
            library = root / "standard.spx"
            library.write_bytes(
                (here.parents[1] / "std/list/src/list.spx").read_bytes()
            )
            subprocess.run([SPX, "fmt", str(library)], check=True, cwd=root, timeout=60)
            helper = program[
                program.index('@id("std.list.get_or")') : program.index(
                    '@id("proof.read")'
                )
            ].strip()
            self.assertIn(helper, library.read_text())

            def verify(text, code, engine="list_lookup"):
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
                        "--full",
                    ],
                    cwd=root,
                    capture_output=True,
                    timeout=120,
                )
                self.assertEqual(out.returncode, code, (out.stdout[-1000:], out.stderr))
                data = json.loads(out.stdout)
                self.assertEqual(data["engine"], engine)
                return data["analysis"]

            good = verify(program, 0)
            self.assertEqual(good["expanded"], ["std.list.get_or"])
            self.assertEqual(
                good["functions"][0]["obligations"],
                [dict(length=i, status="proved") for i in range(9)],
            )
            self.assertEqual(len(good["instances"]), 1)
            # Preserve the original monomorphic proof and its zero-on-miss trial.
            mono = (
                program.replace("get_or<T>", "get_or")
                .replace("Vec<T>", "Vec<i64>")
                .replace("fallback: T) -> T", "fallback: i64) -> i64")
            )
            self.assertEqual(verify(mono, 0)["expanded"], ["std.list.get_or"])
            replay = verify(mono.replace("else { fallback }", "else { 0 }", 1), 3)[
                "functions"
            ][0]["obligations"][-1]["replay"]
            self.assertNotEqual(replay["args"][2], 0)
            self.assertGreaterEqual(replay["args"][1], len(replay["args"][0]))
            bools = program.replace("Vec<i64>", "Vec<bool>").replace(
                "fallback: i64) -> i64", "fallback: bool) -> bool"
            )
            # Only the i64 signature selects the bounded lookup engine.
            unsupported = verify(bools, 4, "record_contracts")
            self.assertEqual(unsupported["status"], "incomplete")
            for before, after, domain in [
                (
                    "else { fallback }",
                    "else { if values.len() > 0 { values[0] } else { fallback } }",
                    "semaprax.contract.v1",
                ),
                ("index < values", "index <= values", "semaprax.vec.v1"),
                ("index < values.len()", "index < 0usize", "semaprax.contract.v1"),
            ]:
                bad = verify(program.replace(before, after, 1), 3)
                failure = bad["functions"][0]["obligations"][-1]
                replay = failure["replay"]
                self.assertEqual(replay["mode"], "interpreter_trace")
                self.assertEqual(replay["status"]["domain_id"], domain)
                values, index, fallback = replay["args"]
                self.assertEqual(len(values), failure["length"])
                if domain == "semaprax.vec.v1":
                    self.assertEqual(index, len(values))
                    self.assertEqual(replay["failure"]["phase"], "body")
                elif before == "else { fallback }":
                    self.assertNotEqual(fallback, values[0])
                    self.assertGreaterEqual(index, len(values))
                else:
                    self.assertNotEqual(values[index], fallback)
            self.assertEqual(
                verify(program.replace("<= 8", "<= 9"), 4)["status"], "incomplete"
            )

        sys.path.insert(0, str(here))
        self.addCleanup(sys.path.pop, 0)
        import compiler_verify
        import list_lookup
        import review

        compiler = Path(SPX)
        raw, binary = review.compile_snapshot(compiler, program.encode())
        with patch.object(
            list_lookup.z3.Solver, "check", return_value=list_lookup.z3.unknown
        ):
            result = compiler_verify.check(
                compiler, program.encode(), raw, binary, None
            )
        self.assertEqual(
            (result["status"], result["reason"]), ("incomplete", "solver_unknown")
        )

        for field in ("execution_instance", "source_revision", "body_reference"):
            graph = review.decode(raw)
            graph["generic_instance_ownership"][0][field] = "wrong"
            result = compiler_verify.check(
                compiler, program.encode(), review.encode(graph), binary, None
            )
            self.assertEqual(result["status"], "incomplete", field)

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


class VectorWitnessShape(unittest.TestCase):
    def test_exact_constructor_elements_and_binding_chain(self):
        import copy

        sys.path.insert(0, str(Path(__file__).resolve().parent))
        self.addCleanup(sys.path.pop, 0)
        import list_replay

        vector_type = list_replay.VECTOR

        def expr(identity, kind, ty, ownership="value", **fields):
            return dict(
                id=identity, kind=kind, type_id=ty, ownership_mode=ownership, **fields
            )

        def constructor(values):
            def place(identity, root):
                return expr(
                    identity,
                    "place",
                    vector_type,
                    "own",
                    place=dict(root=root, projections=[]),
                )

            def item(index, value):
                if value < 0 and value != -(1 << 63):
                    return expr(
                        f"item{index}",
                        "unary",
                        "i64",
                        op="-",
                        value=expr(f"inner{index}", "int", "i64", value=str(-value)),
                    )
                return expr(f"item{index}", "int", "i64", value=str(value))

            statements = []
            for i in range(len(values) + 1):
                args = (
                    [expr("capacity", "usize", "usize", value=str(len(values)))]
                    if i == 0
                    else [place(f"prior{i}", f"v{i - 1}"), item(i, values[i - 1])]
                )
                statements.append(
                    dict(
                        kind="let",
                        binding=dict(
                            id=f"v{i}",
                            name=f"_if{i + 1}",
                            type_id=vector_type,
                            ownership_mode="own",
                        ),
                        value=expr(
                            f"call{i}",
                            "call",
                            vector_type,
                            "own",
                            callee="core.vec.with-capacity"
                            if i == 0
                            else "core.vec.push",
                            args=args,
                        ),
                    )
                )
            return expr(
                "vector",
                "vec_constructor",
                vector_type,
                "own",
                element=dict(kind="primitive", name="i64"),
                count=len(values),
                statements=statements,
                tail=place("tail", f"v{len(values)}"),
            )

        for values in ([], [0], [-(1 << 63), -1, 2, 2, (1 << 63) - 1]):
            list_replay.check_vector(constructor(values), values)
        values = [-1, 2, 2]
        good = constructor(values)
        mutations = [
            lambda v: v["statements"][1]["value"]["args"][1].update(op="!"),
            lambda v: v["statements"][2]["value"]["args"][1].update(value="3"),
            lambda v: v["statements"][2]["value"]["args"][0]["place"].update(root="v0"),
            lambda v: v["statements"][0]["value"]["args"][0].update(value="4"),
            lambda v: v["statements"][1]["binding"].update(ownership_mode="value"),
            lambda v: v["statements"][1]["value"].update(callee="core.vec.get"),
            lambda v: v["tail"]["place"].update(root="v2"),
            lambda v: v.update(element=dict(kind="primitive", name="bool")),
            lambda v: v["statements"][2]["value"]["args"][1].update(type_id="usize"),
        ]
        for mutate in mutations:
            bad = copy.deepcopy(good)
            mutate(bad)
            with self.subTest(mutation=mutate), self.assertRaises(ValueError):
                list_replay.check_vector(bad, values)
        with self.assertRaises(ValueError):
            list_replay.check_vector(good, [2, -1, 2])


if __name__ == "__main__":
    unittest.main()
