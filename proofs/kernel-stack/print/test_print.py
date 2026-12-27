"""Projections and packages of printing programs, and individually damaged ones."""

import copy
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import types
import unittest

HERE = Path(__file__).resolve().parent
sys.path[:0] = [str(HERE.parent)]
from reify import fragments, reify  # noqa: E402
import importlib.util  # noqa: E402

_spec = importlib.util.spec_from_file_location("print_replay", HERE / "replay.py")
printing = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(printing)


class Pure(unittest.TestCase):
    def test_templates(self):
        self.assertEqual(fragments("{{{}}} of {}"), ["{", None, "} of ", None])
        self.assertEqual(fragments(""), [])
        for bad in ("{", "}", "{0}", "{}}"):
            with self.assertRaises(ValueError):
                fragments(bad)

    def test_literal_offsets(self):
        raw = bytes.fromhex("00 42 e8 00 41 02 10 07 0b")
        events = [[0, [1, 2], 3], [7, [0x68, 2], None]]
        self.assertEqual(printing.literal(raw, events), (2, 5))
        with self.assertRaises(ValueError):
            printing.literal(raw + raw, events)

    def test_straight_bodies(self):
        end = ("done", ("i", 0))
        self.assertTrue(printing.straight(("when", ("b", True), end, end, end)))
        leave = ("when", ("b", True), ("leave", False), ("close",), end)
        self.assertFalse(printing.straight(leave))
        self.assertEqual(
            printing.talk(("bind", ("i", 1), leave)),
            "(.bind (.intLit (1)) (.when (.boolLit true) (.leave false) (.close) "
            "(.done (.intLit (0)))))",
        )

    def test_programs_of_the_general_theorem(self):
        def fn(body, requires=()):
            return dict(body=body, requires=requires, ensures=())

        end = ("done", ("i", 0))
        call = ("done", ("arith", "add", ("i", 1), ("call", 1, [("i", 2)])))
        spoken = ("print", False, True, ("number", ("call", 1, [])), end)
        self.assertEqual(printing.callees([call, spoken]), {1})
        self.assertEqual("every", printing.general([fn(call), fn(end)]))
        self.assertEqual("every", printing.general([fn(spoken), fn(end)]))
        # A cycle, also through a contract. The last call of a body becomes a loop.
        self.assertEqual("finite", printing.general([fn(end), fn(call)]))
        clause = [("call", 1, [])]
        self.assertEqual("finite", printing.general([fn(end), fn(end, clause)]))
        test = ("b", True)
        again = ("done", ("ite", test, ("i", 0), ("call", 0, [])))
        for body in (again, ("fork", test, end, again)):
            self.assertEqual("ending", printing.general([fn(body)], [0]))

    def test_restart_selection_preserves_nested_and_contract_calls(self):
        def fn(body, requires=(), ensures=()):
            return dict(id="app.loop", body=body, requires=requires, ensures=ensures)

        node = dict(id="app.loop", effects=[])
        call = ("call", 0, [])
        again = ("done", call)
        for body in (again, ("done", ("and", ("b", True), call))):
            self.assertEqual(printing.restarts([fn(body)], [node]), [0])
            self.assertEqual(printing.callees(body, 0), set())
        self.assertEqual(printing.restarts([fn(again, ensures=[("b", True)])], [node]), [])
        printing_node = dict(node, effects=["process.stdout.write"])
        self.assertEqual(printing.restarts([fn(again)], [printing_node]), [])
        for body in (
            ("done", ("call", 0, [call])),
            ("done", ("ite", call, call, ("i", 1))),
            ("done", ("or", call, call)),
            ("act", call, again),
        ):
            self.assertEqual(printing.callees(body, 0), {0})
            self.assertEqual(printing.general([fn(body)], [0]), "deep")
        self.assertEqual(printing.general([fn(again, requires=[call])], [0]), "deep")

    def test_programs_with_loops(self):
        def fn(body):
            return dict(body=body, requires=(), ensures=())

        test, end, close = ("b", True), ("done", ("i", 0)), ("close",)
        call = ("call", 0, [])
        self.assertEqual("ending", printing.general([fn(("loop", test, close, end))]))
        self.assertEqual("ending", printing.general([fn(("give", ("i", 0)))]))
        inner = ("act", call, close)
        self.assertEqual("deep", printing.general([fn(("loop", test, inner, end))]))
        # `return` with a call of the function itself becomes a jump as well.
        early = ("when", test, ("give", call), close, end)
        for body in (
            ("give", call),
            ("count", ("i", 0), ("i", 2), early, end),
            ("set", 0, test, ("done", call)),
        ):
            self.assertTrue(printing.ends_in(body, 0))
            self.assertEqual("ending", printing.general([fn(body)], [0]))


@unittest.skipUnless(os.getenv("SPX"), "set SPX to the semaprax executable")
class Graph(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        path = HERE / "cases/streams.spx"
        output = subprocess.check_output([os.environ["SPX"], "graph", str(path)])
        cls.graph = json.loads(output)

    def test_prints(self):
        (main,) = reify(self.graph, statements=True)
        flags, tree = [], main["body"]
        while tree[0] == "print":
            flags.append(tree[1:3])
            tree = tree[4]
        self.assertEqual(
            flags,
            [(False, True), (True, True), (True, False), (False, True), (False, False)],
        )
        self.assertEqual(tree, ("done", ("i", 0)))

    def test_loops(self):
        path = HERE / "cases/loops.spx"
        output = subprocess.check_output([os.environ["SPX"], "graph", str(path)])
        graph = json.loads(output)
        table, main = reify(graph, statements=True)
        rows = table["body"][2]
        self.assertEqual(rows[:2], ("count", ("i", 1)))
        self.assertEqual(rows[3][:3], ("count", ("i", 1), rows[3][2]))
        # The loop of `for` counts in steps of one.
        for change in (
            {"value": "2"},
            {"value": "0"},
        ):
            damaged = copy.deepcopy(graph)
            loop = damaged["nodes"][-2]["body"]["statements"][3]
            loop["body"]["statements"][1]["value"]["right"].update(change)
            with self.assertRaises(ValueError):
                reify(damaged, statements=True)

    def test_only_with_statements(self):
        with self.assertRaises(ValueError):
            reify(self.graph)

    def test_damaged_projections(self):
        def main(g):
            return g["nodes"][-1]

        def statement(g):
            return main(g)["body"]["statements"][0]

        def value(g):
            return statement(g)["value"]

        damage = {
            "effect": lambda g: main(g)["effects"].append("fs.read"),
            "permit": lambda g: g["permits"].append("fs.read"),
            "stream": lambda g: value(g)["tail"].update(
                operation="core.host.stdin-read", callee="core.host.stdin-read"
            ),
            "count name": lambda g: statement(g)["binding"].update(name="count"),
            "text name": lambda g: value(g)["statements"][0]["binding"].update(
                name="text"
            ),
            "view root": lambda g: value(g)["statements"][1]["value"]["place"].update(
                root="other"
            ),
            "bytes root": lambda g: value(g)["tail"]["args"][0]["place"].update(
                root="other"
            ),
            "text type": lambda g: value(g)["statements"][0]["value"].update(
                type_id="str"
            ),
            "character": lambda g: value(g)["statements"][0]["value"].update(
                value="\x00"
            ),
            "third view": lambda g: value(g)["statements"].append(
                copy.deepcopy(value(g)["statements"][1])
            ),
            "read count": lambda g: main(g)["body"].update(
                tail={
                    "id": main(g)["body"]["tail"]["id"],
                    "type_id": "i64",
                    "ownership_mode": "value",
                    "kind": "place",
                    "place": {
                        "root": statement(g)["binding"]["id"],
                        "projections": [],
                    },
                }
            ),
        }
        for name, change in damage.items():
            with self.subTest(name):
                graph = copy.deepcopy(self.graph)
                change(graph)
                with self.assertRaises(ValueError):
                    reify(graph, statements=True)


@unittest.skipUnless(
    all(os.getenv(k) for k in ("SPX", "NODE", "LEAN")), "needs live tools"
)
class Live(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.work = Path(tmp.name)
        self.args = types.SimpleNamespace(
            compiler=Path(os.environ["SPX"]),
            node=Path(os.environ["NODE"]),
            lean=Path(os.environ["LEAN"]),
            scratch=self.work,
            source=[HERE / "cases/streams.spx"],
            unrun=False,
        )

    def test_else_if_boundaries(self):
        self.args.source = [HERE / "cases/chain.spx"]
        self.args.unrun = True
        common = b"\n".join(map(printing.read, printing.PARTS))
        library = printing.COMMON
        printing.check(
            self.args.lean, self.work, library, common, printing.THEOREMS,
            "-o", f"{library}.olean",
        )
        names = ["distinct", "statements", "returns", "operators", "subtraction", "loopTails"]
        printing.check(
            self.args.lean, self.work, "BranchChecks",
            (HERE / "BranchChecks.lean").read_bytes(),
            ["BranchChecks." + name for name in names],
        )
        files, row = printing.build(self.args, self.work, 0, self.args.source[0].read_bytes())
        self.assertEqual(row["outcome"], {"value": "3"})
        self.assertEqual((row["stdout"], row["stderr"]), ([], []))
        ((content, wanted),) = files
        self.assertEqual(wanted, ["PrintCase0." + n for n in ("ending", "plainEnding", "text")])
        printing.check(self.args.lean, self.work, "Chain", content, wanted)

    def test_template_spelling(self):
        # Use the same library for competing source trees and actual images.
        self.args.source = [HERE / "cases/templates.spx"]
        self.args.unrun = True
        source = self.args.source[0].read_bytes()
        common = b"\n".join(map(printing.read, printing.PARTS))
        library = printing.COMMON
        printing.check(
            self.args.lean, self.work, library, common, printing.THEOREMS,
            "-o", f"{library}.olean",
        )
        names = ["named", "escaped", "joined", "positional"]
        printing.check(
            self.args.lean, self.work, "TemplateChecks",
            (HERE / "TemplateChecks.lean").read_bytes(),
            ["TemplateChecks." + name for name in names],
        )
        files, row = printing.build(self.args, self.work, 0, source)
        self.assertEqual(row["outcome"], {"value": "0"})
        self.assertEqual(bytes(row["stdout"]), b"7\n{n} 7\n{n}7\n{} {n: 1} {1}\n")
        self.assertEqual(row["stderr"], [])
        (image,) = files
        content, wanted = image
        self.assertEqual(wanted, ["PrintCase0." + n for n in ("every", "plainEvery", "text")])
        printing.check(self.args.lean, self.work, "Templates", content, wanted)

    def test_one_file(self):
        (row,) = json.loads(printing.replay(self.args))["cases"]
        self.assertTrue(
            {"PrintCase0.every", "PrintCase0.plainEvery"} <= set(row["axioms"])
        )
        self.assertEqual(bytes(row["stdout"]), b"out\n\n12")
        self.assertEqual(bytes(row["stderr"]), b"err\n\nsixteen letters.")

    def test_without_a_run(self):
        self.args.unrun = True
        self.args.source = [HERE / "cases/twice.spx"]
        (row,) = json.loads(printing.replay(self.args))["cases"]
        names = {"PrintCase0." + n for n in ("finite", "plainFinite", "text")}
        self.assertEqual(set(row["axioms"]), names)
        # The step of a `for` needs no check, so a plain build can have none.
        self.args.source = [HERE / "cases/loops.spx", HERE / "cases/returns.spx"]
        rows = json.loads(printing.replay(self.args))["cases"]
        for i, (row, kind) in enumerate(zip(rows, ("ending", "deep"))):
            names = {n.removeprefix(f"PrintCase{i}.") for n in row["axioms"]}
            self.assertEqual(
                names - {"plainDiffers", "plain" + kind.title()}, {kind, "text"}
            )
            self.assertEqual(len(names), 3)

    def test_quotient_images(self):
        self.args.unrun = True
        self.args.source = [HERE / "cases/quotients.spx"]
        (row,) = json.loads(printing.replay(self.args))["cases"]
        names = {"every", "plainEvery", "text", "swappedDivision", "swappedRemainder"}
        self.assertEqual(set(row["axioms"]), {"PrintCase0." + n for n in names})
        # The host stages both signed results before n / d fails. No output
        # reaches the caller, and the outer division by two is never reached.
        prints = [args for slot, args, _ in row["events"] if slot == 8]
        self.assertEqual(prints, [[-3, 0], [-1, 0]])
        self.assertEqual(row["events"][-1], [3, [-7, 0], None])
        self.assertEqual(row["outcome"], {"status": {
            "schema": "semaprax.status.v1", "domain_id": "semaprax.arithmetic.v1", "code": 4,
        }})
        self.assertEqual(row["stdout"], [])
        self.assertEqual(row["stderr"], [])

    def test_neutral_images(self):
        self.args.unrun = True
        self.args.source = [HERE / "cases/neutral.spx"]
        (row,) = json.loads(printing.replay(self.args))["cases"]
        names = {"every", "plainEvery", "text", "changedAddition", "changedSubtraction"}
        self.assertEqual(set(row["axioms"]), {"PrintCase0." + n for n in names})
        maximum = 2 ** 63 - 1
        self.assertEqual([a for slot, a, _ in row["events"] if slot == 8], [[maximum, 0]] * 2)
        self.assertEqual(row["events"][-1], [3, [maximum, 0], None])
        self.assertEqual(row["outcome"], {"status": {
            "schema": "semaprax.status.v1", "domain_id": "semaprax.arithmetic.v1", "code": 4,
        }})
        self.assertEqual((row["stdout"], row["stderr"]), ([], []))

    def test_self_tail_images(self):
        self.args.unrun = True
        self.args.source = [HERE / "cases/tail.spx"]
        (row,) = json.loads(printing.replay(self.args))["cases"]
        self.assertEqual(row["outcome"], {"value": "45150"})
        self.assertEqual(bytes(row["stdout"]), b"21\n")
        self.assertEqual(row["stderr"], [])
        names = {
            "ending", "plainEnding", "text",
            "certifiedNoTails", "certifiedAlteredLoop",
            "plainNoTails", "plainAlteredLoop",
        }
        self.assertEqual(set(row["axioms"]), {"PrintCase0." + n for n in names})

    def test_a_text_value_is_refused(self):
        path = self.work / "text.spx"
        source = (
            self.args.source[0]
            .read_text()
            .replace(
                '    println("out");\n', '    let text = "out";\n    println(text);\n'
            )
        )
        path.write_text(source)
        self.args.source = [path]
        with self.assertRaises(ValueError):
            printing.replay(self.args)

    def test_changed_runtime_is_refused(self):
        source = self.args.source[0].read_bytes()
        (self.work / "case.spx").write_bytes(source)
        target = ("--target", "wasm", "-o", "web")
        printing.run(self.work, self.args.compiler, "build", "case.spx", *target)
        module = self.work / "web/app.wasm"
        printing.observe(self.args.node, self.work, module)
        runtime = module.with_name("semaprax.js")
        runtime.write_bytes(runtime.read_bytes() + b"\n")
        with self.assertRaises(ValueError):
            printing.observe(self.args.node, self.work, module)


if __name__ == "__main__":
    unittest.main()
