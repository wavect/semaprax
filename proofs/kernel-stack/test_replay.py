"""Run with SPX, NODE and LEAN set to absolute executables."""

import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parent))
import replay as r  # noqa: E402


class Evidence(unittest.TestCase):
    def test_graph_strings_never_become_lean_expressions(self):
        for invalid in ['x")\n#eval "oops', "a b", "auto:a:b", "foo\\", "", None]:
            with self.assertRaises(ValueError):
                r.spelling(invalid)
        with self.assertRaises(ValueError):
            json.loads('{"id":1,"id":2}', object_pairs_hook=r.unique)
        for out in [{"value": "0) --"}, {"value": 1}, {"status": {"code": True}}]:
            with self.assertRaises(ValueError):
                r.proof(0, [], 0, b"", {"outcome": out}, (0, 1), b"", {})

        for value in (False, None, "1) --"):
            with self.assertRaises(ValueError):
                r.observation(
                    {
                        "outcome": {"value": "0"},
                        "events": [[0, [value, 0], 0]],
                        "depth": 0,
                    }
                )

    def test_witness_rejects_bad_names_indices_and_hidden_terms(self):
        function = dict(params=[], ret="i64", body=("i", 1), requires=[], ensures=[])
        r.witness.witness([function], 0)
        for body in [
            ("i", "0) --"),
            ("i", False),
            ("i", 1 << 63),
            ("b", 1),
            ("var", -1),
            ("call", True, []),
            ("call", 1, []),
            ("cmp", "lt", ("b", True), ("b", False)),
            ("arith", "add) --", ("i", 1), ("i", 0)),
            ("ite", ("b", True), ("i", 7), ("bad", 0)),
            ("letIn", ("i", 1), ("var", 1)),
        ]:
            with self.subTest(body=body), self.assertRaises(ValueError):
                r.witness.witness([function | dict(body=body)], 0)
        for clause in (("i", 1), ("var", 0), ("cmp", "gt", ("var", 0), ("i", 0))):
            with self.subTest(clause=clause), self.assertRaises(ValueError):
                # No parameters, and a precondition has no result to read.
                r.witness.witness([function | dict(requires=[clause])], 0)

    def test_call_budget_uses_whole_table_and_syntactic_edges(self):
        def fn(body, requires=(), ensures=()):
            return dict(body=body, requires=requires, ensures=ensures)

        def chain(count):
            return [fn(("i", 0))] + [fn(("call", i - 1, [])) for i in range(1, count)]

        self.assertIn("theorem ranked", r.ranks.witness(chain(256), 255))
        self.assertEqual(r.ranks.witness(chain(257), 256), "")
        self.assertIn("theorem ranked", r.ranks.witness(chain(257), 0))
        for expr in [
            ("call", 0, []),
            ("ite", ("b", True), ("i", 42), ("call", 0, [])),
            ("call", 1, [("call", 0, [])]),
            ("and", ("b", False), ("call", 0, [])),
        ]:
            with self.subTest(expr=expr):
                for looped in (
                    fn(expr),
                    fn(("i", 0), requires=[expr]),
                    fn(("i", 0), ensures=[expr]),
                ):
                    self.assertEqual(r.ranks.witness([looped, fn(("i", 1))], 1), "")
        for bad in [True, -1, 1, "0) --"]:
            with self.assertRaises(ValueError):
                r.ranks.witness([fn(("call", bad, []))], 0)

    def test_axiom_allowlist(self):
        names = [
            "KernelStack." + n
            for n in (
                "subst_cons",
                "call_lift",
                "call_fault",
                "source_steps",
                "simulate",
                "simulateArgs",
                "validated",
                "eventual",
                "run_unique",
                "eval_unique",
                "agree",
            )
        ]
        names += [
            "CoreBytes." + n
            for n in [
                "imported_binary",
                "imported_unary",
                "Inline.binary",
                "Inline.unary",
                "guard_result",
                "restore",
                "independent",
                "file_reset",
                "moreFuel",
                "confirm",
            ]
        ]
        names += [
            "Bridge." + n
            for n in [
                "negateBlock",
                "binaryBlock",
                "Runs.chain",
                "Runs.sticky",
                "pushI",
                "pushB",
                "binary",
                "unary",
                "compareI",
                "compareB",
                "invert",
                "selectArm",
                "localRead",
                "localBind",
                "callFrame",
                "table",
                "simulation",
                "exported",
                "program_sound",
                "measured",
                "certify",
                "graphBudget",
                "stableCall",
                "rankedCall",
                "ranked_sound",
                "typeOfExpr_iff",
                "typesOfArgs_iff",
                "admit_iff",
                "Termination.finite_function",
                "finite_entry",
                "Build.selection",
                "Build.located",
                "Build.aligned",
                "Build.linked",
                "Build.wrapper",
                "Build.accepted",
                "exportedImage",
                "rankedImage",
                "Build.total",
                "Build.boundFile",
                "Build.totalFile",
            ]
        ]
        names += [
            "StackCase0." + n
            for n in [
                "correct",
                "joint",
                "structural",
                "built",
                "certified",
                "refused",
                "drift",
                "badGuard",
                "wrongLimit",
                "plainCertified",
            ]
        ]
        text = b"".join(
            f"'{name}' depends on axioms: [propext]\n".encode() for name in names
        )
        self.assertEqual(list(r.audit(text, 1)), names)
        later = text.replace(b"StackCase0.", b"StackCase6.")
        self.assertIn("StackCase6.built", r.audit(later, 1, start=6))
        with self.assertRaises(ValueError):
            r.audit(text, 1, start=6)
        common, cases = text.split(b"'StackCase0.correct'")
        first = common + b"".join(
            (b"'StackCase0.correct'" + cases).replace(
                b"StackCase0.", f"StackCase{i}.".encode()
            )
            for i in range(6)
        )
        with tempfile.TemporaryDirectory() as work:
            args = ("lean", Path(work), b"base", [b"case"] * 7, set())
            with patch.object(r, "run", side_effect=[first, later]):
                checked, groups = r.check_groups(*args)
                self.assertIn("StackCase6.certified", checked)
                self.assertEqual([x["count"] for x in groups], [6, 1])
            drift = later.replace(b"propext", b"Classical.choice", 1)
            with patch.object(r, "run", side_effect=[first, drift]):
                with self.assertRaisesRegex(ValueError, "inconsistent shared"):
                    r.check_groups(*args)
        with self.assertRaises(ValueError):
            r.audit(text, 1, {0})
        for bad in (
            text + text,
            text.replace(b"Bridge.simulation", b"Bridge.trivial"),
            text.replace(b"StackCase0.certified", b"StackCase0.untested"),
            text.replace(b"StackCase0.built", b"StackCase0.skipped"),
            text.replace(b"propext", b"sorryAx"),
            text.replace(b"propext", b"Lean.ofReduceBool"),
            text.split(b"'StackCase0.drift'")[0],
            text + b"warning: stale\n",
        ):
            with self.assertRaises(ValueError):
                r.audit(bad, 1)


@unittest.skipUnless(
    all(os.getenv(k) for k in ("SPX", "NODE", "LEAN")), "needs live tools"
)
class Live(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.work = Path(tmp.name)
        self.compiler, self.node, self.lean = (
            Path(os.environ[k]) for k in ("SPX", "NODE", "LEAN")
        )

    def compile(self, source, tag):
        work = self.work / tag
        work.mkdir()
        (work / "case.spx").write_bytes(source)
        r.run(work, self.compiler, "build", "case.spx", *r.TARGET, "-o", "web")
        return work / "web/app.wasm"

    def test_complete_decoder_refusals(self):
        path = self.compile((r.HERE / "cases/mixed.spx").read_bytes(), "mixed")
        raw = path.read_bytes()
        edits = {
            "limit_383": (raw.index(bytes.fromhex("41 80 02 4b")) + 1, 255),
            "limit_128": (raw.index(bytes.fromhex("41 80 02 4b")) + 2, 1),
            "limit_high": (raw.index(bytes.fromhex("41 80 02 4b")) + 1, 129),
            "void_inside_body": (raw.index(bytes.fromhex("04 7e 42 2a 05")) + 1, 64),
            "signed_guard": (raw.index(bytes.fromhex("41 80 02 4b")) + 3, 74),
            "reserved_read": (raw.index(bytes.fromhex("21 01 20 01")) + 3, 0),
            "wrong_result_slot": (raw.index(bytes.fromhex("24 00 20 00 0b")) + 3, 1),
            "wrapper_import": (len(raw) - 2, 0),
            "unreachable_in_body": (raw.index(bytes.fromhex("41 00 10 08")), 0),
            "magic": (0, 1),
            "order": (8, 3),
            "bad_length": (9, 27),
            "bad_type": (11, 97),
            "import": (raw.index(b"spx_add"), 100),
            "function_type": (raw.index(bytes.fromhex("03 04 03 03 04 03 06")) + 4, 5),
            "depth_init": (raw.index(bytes.fromhex("01 7f 01 41 00 0b")) + 4, 1),
            "export": (raw.index(b"semaprax_main") + 14, 8),
            "count": (raw.index(bytes.fromhex("0a 88 01 03")) + 3, 2),
            "guard": (raw.index(bytes.fromhex("41 12 10 06")) + 1, 19),
            "unreachable": (raw.index(bytes.fromhex("41 12 10 06")) + 4, 69),
            "slot": (raw.index(bytes.fromhex("21 01 20 01")) + 1, 0),
            "get": (raw.index(bytes.fromhex("21 01 20 01")) + 3, 2),
            "call": (raw.index(bytes.fromhex("41 00 10 08")) + 3, 9),
            "branch": (raw.index(bytes.fromhex("04 7e 42 2a 05")) + 4, 11),
            "else_type": (raw.index(bytes.fromhex("05 42 cd 00")) + 1, 65),
            "bad_signed": (raw.index(bytes.fromhex("05 42 cd 00")) + 2, 130),
            "epilogue": (raw.index(bytes.fromhex("23 00 41 01 6b")) + 4, 106),
            "wrapper": (len(raw) - 6, 1),
            "wrapper_target": (len(raw) - 2, 8),
            "bad_byte": (len(raw) - 1, 267),
        }

        checks = [
            "open CoreBytes",
            "set_option maxHeartbeats 5000000",
            "set_option maxRecDepth 8192",
            f"def fixture : Bytes := {r.array(raw)}",
            "example : (decode fixture).isSome = true := by decide",
        ]
        for key, (index, value) in edits.items():
            self.assertNotEqual(raw[index], value)
            checks.append(
                f"theorem refused_{key} : (decode (fixture.set {index} {value})).isNone = true := by decide"
            )
        for bad in [
            "fixture ++ [0]",
            "fixture ++ [0,1,0]",
            "fixture.take 9 ++ [30,6] ++ (fixture.drop 11).take 25 ++ [96,0,1,126] ++ fixture.drop 36",
            f"fixture.take {raw.index(bytes.fromhex('41 80 02 4b')) + 1} ++ [255,1] ++ fixture.drop {raw.index(bytes.fromhex('41 80 02 4b')) + 3}",
            "fixture.dropLast",
            "fixture.take 9 ++ [154,0] ++ fixture.drop 10",
        ]:
            checks.append(f"example : (decode ({bad})).isNone = true := by decide")
        test = self.work / "Malformed.lean"
        core = r.HERE / "core"
        test.write_bytes(
            b"\n".join(
                [
                    r.read(core / "Wire.lean"),
                    r.read(core / "Decode.lean"),
                    "\n".join(checks).encode(),
                ]
            )
        )
        self.assertEqual(
            r.run(self.work, self.lean, "-j1", test.name, timeout=140), b""
        )

    def test_arithmetic_fault_keeps_nested_frame_and_prior_events(self):
        template = (r.HERE / "cases/calls.spx").read_bytes()
        source = (
            template.replace(b"x - 1", b"7 / x")
            .replace(b"x + 1", b"one(x - 1) + 1")
            .replace(b"two(one(64))", b"two(1)")
        )
        self.artifact = None
        chunk, row = r.build(self, self.work, 0, source)
        self.assertTrue(row["ranked"])
        self.assertEqual(
            row["outcome"],
            {
                "status": {
                    "schema": "semaprax.status.v1",
                    "domain_id": "semaprax.arithmetic.v1",
                    "code": 4,
                }
            },
        )
        self.assertEqual(row["depth"], 3)
        # main -> two -> one. The pending addition never runs.
        self.assertEqual(row["events"], [[1, [1, 1], 0], [3, [7, 0], None]])
        test = self.work / "Nested.lean"
        budgets = b"""
open Bridge StackCase0
-- A higher conservative rank is fine up to 255. A forged bound,
-- missing entry or mismatched inventory must fail, even on this DAG.
example : Budgeted program 2 [0,1,255] = true := by decide
example : Budgeted program 2 [0,1,256] = false := by decide
example : Budgeted program 2 [1,1,2] = false := by decide
example : Budgeted program 3 [0,1,2] = false := by decide
example : Budgeted program 2 [0,1] = false := by decide
example : Budgeted program 2 [0,1,2,3] = false := by decide
"""
        test.write_bytes(b"\n".join([*map(r.read, r.PARTS), chunk, budgets]))
        output = r.run(self.work, self.lean, "-j1", test.name, timeout=140)
        r.audit(output, 1, {0})

    def test_depth_guard_boundary(self):
        template = (r.HERE / "cases/countdown.spx").read_bytes()
        probes = []
        for n in (253, 254, 255):
            # One main frame, n + 1 countdown frames.
            path = self.compile(
                template.replace(b"count(6,", f"count({n},".encode()), str(n)
            )
            observed = r.artifacts.observe(self.node, self.work, path)
            row = r.trace.observe(self.node, self.work, path)
            self.assertEqual(row["outcome"], observed)
            self.assertEqual(row["depth"], 257 if n == 255 else 0)
            # Additions follow the returns, so a refusal records none.
            self.assertEqual(len(row["events"]), n + 1 if n == 255 else 2 * n)
            if n == 255:
                self.assertEqual(row["events"][-1], [6, [18], None])
                self.assertEqual(
                    observed,
                    {
                        "status": {
                            "schema": "semaprax.status.v1",
                            "domain_id": "semaprax.runtime.v1",
                            "code": 1,
                        }
                    },
                )
            else:
                self.assertEqual(observed, {"value": str(n * (n + 1) // 2)})

            probes.append(
                f"#eval decide (CoreBytes.runFile {r.array(path.read_bytes())} 1024 0 = some {r.observation(row)})"
            )
        # At legal depth 256 the arithmetic failure still wins. One
        # further frame would throw on entry before attempting division.
        path = self.compile(
            template.replace(b"count(6, 0)", b"count(254, 32385)").replace(
                b"{ acc }", b"{ acc / n }"
            ),
            "last-division",
        )
        row = r.trace.observe(self.node, self.work, path)
        self.assertEqual(row["depth"], 256)
        self.assertEqual(row["events"][-1], [3, [32385, 0], None])
        self.assertEqual(
            row["outcome"]["status"]["domain_id"], "semaprax.arithmetic.v1"
        )
        self.assertEqual(row["outcome"]["status"]["code"], 4)
        probes.append(
            f"#eval decide (CoreBytes.runFile {r.array(path.read_bytes())} 1024 0 = some {r.observation(row)})"
        )
        # A runtime differential check at the recursion boundary, separate
        # from the ordinary kernel reductions on the admitted corpus.
        test = self.work / "Boundary.lean"
        test.write_bytes(
            b"\n".join(
                [
                    *map(r.read, r.PARTS),
                    b"set_option maxRecDepth 8192",
                    b"set_option maxHeartbeats 5000000",
                    "\n".join(probes).encode(),
                ]
            )
        )
        output = r.run(self.work, self.lean, "-j1", "-s65536", test.name, timeout=140)
        expected = b"true\n" * len(probes)
        self.assertTrue(output.endswith(expected), output[-500:])
        r.audit(output[: -len(expected)], 0)

    def test_kernel_rejects_substituted_source_module_and_status(self):
        source = (r.HERE / "cases/entry.spx").read_bytes()
        self.artifact = None
        chunk, row = r.build(self, self.work, 0, source)
        self.assertEqual(row["outcome"], {"value": "18"})
        self.assertTrue(row["ranked"])
        module = self.work / "0/web/app.wasm"
        raw = module.read_bytes()
        # Both exports target functions of the right type. Redirect only
        # the reset wrapper and validate the changed binary independently.
        self.assertEqual(raw[-2:], bytes([8, 11]))
        changed = raw[:-2] + bytes([7, 11])
        self.assertEqual(r.artifacts.main_index(changed), 0)
        plain = (self.work / "0/plain/app.wasm").read_bytes()
        self.assertEqual(plain[-2:], bytes([8, 11]))
        module.write_bytes(changed)
        r.run(
            self.work,
            self.node,
            "-e",
            "new WebAssembly.Module(require('node:fs').readFileSync(process.argv[1]))",
            module,
        )
        mutations = [
            (r.array(source), r.array(source.replace(b"other()", b"renamed()"))),
            (r.array(raw), r.array(changed)),
            (r.array(plain), r.array(plain[:-2] + bytes([7, 11]))),
            (".inr (.i (18))", ".inl (.arithmetic 4)"),
        ]
        for original, replacement in mutations:
            self.assertEqual(chunk.count(original.encode()), 1)
            chunk = chunk.replace(original.encode(), replacement.encode())
        # Decode and run the changed module, ruling out rejection by shape
        # alone. Keep each other observable fixed when corrupting the trace.
        controls = f"""
open CoreBytes
set_option maxRecDepth 8192
set_option maxHeartbeats 5000000
example : runFile StackCase0.file 256 0 = some ⟨.returned 17,0,[]⟩ := by decide
def original : CoreBytes.Bytes := {r.array(raw)}
example : runFile original 256 0 ≠ some ⟨.returned 18,1,[⟨0,[17,1],some 18⟩]⟩ := by decide
example : runFile original 256 0 ≠ some ⟨.returned 18,0,[⟨0,[1,17],some 18⟩]⟩ := by decide
"""
        text = b"\n".join([*map(r.read, r.PARTS), chunk, controls.encode()])
        proof = self.work / "Tampered.lean"
        proof.write_bytes(text)
        proc = subprocess.run(
            [self.lean, "-j1", proof.name],
            cwd=self.work,
            capture_output=True,
            timeout=140,
        )
        self.assertNotEqual(proc.returncode, 0)
        log = proc.stdout + proc.stderr
        self.assertEqual(log.count(b"\nis false\n"), 8, log[-1000:])
        self.assertEqual(log.count(b": error:"), 11, log[-1000:])
        self.assert_structural_failure(log, text, "Tampered")
        number = text[: text.index(b"theorem plainGenerated")].count(b"\n") + 2
        self.assertRegex(
            log, rf"Tampered\.lean:{number}:\d+: error: Tactic .rfl. failed".encode()
        )
        for theorem in (
            "printed",
            "emitted",
            "evaluated",
            "ran",
            "executed",
            "consistent",
        ):
            number = next(
                i
                for i, line in enumerate(text.splitlines(), 1)
                if line.startswith(f"theorem {theorem} :".encode())
                and b"by decide" in line
            )
            self.assertRegex(
                log,
                rf"Tampered\.lean:{number}:\d+: error: Tactic `decide` proved that the proposition".encode(),
            )

    def assert_structural_failure(self, log, text, stem):
        generated = next(
            i
            for i, line in enumerate(text.splitlines(), 1)
            if line.startswith(b"theorem generated :")
        )
        self.assertRegex(
            log, rf"{stem}\.lean:{generated}:\d+: error: Tactic .rfl. failed".encode()
        )
        number = next(
            i
            for i, line in enumerate(text.splitlines(), 1)
            if line.startswith(b"  Bridge.table (fs :=")
        )
        self.assertRegex(
            log, rf"{stem}\.lean:{number}:\d+: error: Tactic .rfl. failed".encode()
        )

    def test_same_observations_do_not_excuse_changed_untaken_arm(self):
        source = (r.HERE / "cases/mixed.spx").read_bytes()
        self.artifact = None
        chunk, row = r.build(self, self.work, 0, source)
        original = (self.work / "0/web/app.wasm").read_bytes()
        changed = self.compile(source.replace(b"{ 77 }", b"{ 78 }"), "other")
        other = changed.read_bytes()
        self.assertEqual(sum(a != b for a, b in zip(original, other, strict=True)), 1)
        alt = r.trace.observe(self.node, self.work, changed)
        self.assertEqual(alt, {k: row[k] for k in ("outcome", "events", "depth")})
        self.assertEqual(alt["outcome"], {"value": "42"})
        # Use both layout checks and the independent execution check.
        # The source renderer and reference encoder play no role here.
        snippet = chunk.split(b"theorem consistent")[0] + b"end StackCase0\n"
        self.assertEqual(snippet.count(r.array(original).encode()), 1)
        snippet = snippet.replace(r.array(original).encode(), r.array(other).encode())
        text = b"\n".join([*map(r.read, r.PARTS), snippet])
        path = self.work / "Untaken.lean"
        path.write_bytes(text)
        proc = subprocess.run(
            [self.lean, "-j1", path.name],
            cwd=self.work,
            capture_output=True,
            timeout=140,
        )
        self.assertNotEqual(proc.returncode, 0)
        log = proc.stdout + proc.stderr
        self.assertEqual(log.count(b": error:"), 2, log[-1000:])
        self.assert_structural_failure(log, text, "Untaken")

    def test_forged_rank_does_not_discharge_skipped_call(self):
        # The call to danger is skipped in the actual execution.
        source = (r.HERE / "cases/lazy.spx").read_bytes()
        self.artifact = None
        chunk, row = r.build(self, self.work, 0, source)
        self.assertTrue(row["ranked"])
        self.assertEqual(row["events"], [])
        prefix = chunk.split(b"def result :")[0]
        self.assertEqual(prefix.count(b"def ranks : List Nat := [0, 1]"), 1)
        prefix = prefix.replace(
            b"def ranks : List Nat := [0, 1]", b"def ranks : List Nat := [0, 0]"
        )
        text = b"\n".join([*map(r.read, r.PARTS), prefix, b"end StackCase0\n"])
        path = self.work / "Forged.lean"
        path.write_bytes(text)
        proc = subprocess.run(
            [self.lean, "-j1", path.name],
            cwd=self.work,
            capture_output=True,
            timeout=140,
        )
        self.assertNotEqual(proc.returncode, 0)
        log = proc.stdout + proc.stderr
        self.assertEqual(log.count(b": error:"), 1, log[-1000:])
        number = next(
            i
            for i, line in enumerate(text.splitlines(), 1)
            if line.startswith(b"theorem ranked :")
        )
        self.assertRegex(
            log, rf"Forged\.lean:{number}:\d+: error: Tactic .decide. proved".encode()
        )

    def test_wrong_entry_and_stale_receipt_release_nothing(self):
        source = r.HERE / "cases/entry.spx"
        path = self.compile(source.read_bytes(), "entry")
        raw = path.read_bytes()
        self.assertEqual(r.artifacts.main_index(raw), 1)
        self.assertEqual(raw[-2:], bytes([8, 11]))
        changed = raw[:-2] + bytes([7, 11])
        self.assertEqual(r.artifacts.main_index(changed), 0)
        base = [
            sys.executable,
            "-I",
            "-B",
            r.HERE / "replay.py",
            "--compiler",
            self.compiler,
            "--node",
            self.node,
            "--lean",
            self.lean,
            "--scratch",
            self.work,
            "--source",
            source,
            "--artifact",
            path,
        ]
        receipt = self.work / "receipt"
        receipt.write_bytes(b"{}\n")
        for data, reason in [(changed, b"artifact differs"), (raw, b"stale receipt")]:
            path.write_bytes(data)
            p = subprocess.run(
                [*base, "--verify", receipt], capture_output=True, timeout=140
            )
            self.assertNotEqual(p.returncode, 0)
            self.assertEqual(p.stdout, b"")
            self.assertIn(reason, p.stderr)
            self.assertEqual(receipt.read_bytes(), b"{}\n")


if __name__ == "__main__":
    unittest.main()
