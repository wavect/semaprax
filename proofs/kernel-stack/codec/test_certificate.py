"""Check receipts of `build --target wasm --certify` with the module alone."""

import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from argparse import Namespace
from unittest import mock

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import certificate as c  # noqa: E402

SOURCE = (HERE / "difference.spx").read_text()
MODULES = (HERE / "modules.spx").read_text()


class Case(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory(dir=os.environ["SCRATCH"])
        self.addCleanup(scratch.cleanup)
        self.work = Path(scratch.name)

    def build(self, source, *extra):
        (self.work / "case.spx").write_text(source)
        command = [os.environ["SPX"], "build", "case.spx", "-o", "web"]
        command += ["--target", "wasm", "--certify", *extra]
        subprocess.run(command, cwd=self.work, check=True, capture_output=True)
        web = self.work / "web"
        self.module, self.receipt = web / "app.wasm", web / "app.wasm.receipt.json"

    def check(self, *extra):
        command = [sys.executable, "-I", "-B", HERE / "certificate.py"]
        command += ["--module", self.module, "--receipt", self.receipt]
        command += ["--lean", os.environ["LEAN"], "--scratch", self.work]
        return subprocess.run([*command, *extra], capture_output=True, timeout=2400)

    def refused(self, reason, *extra):
        result = self.check(*extra)
        self.assertEqual((result.returncode, result.stdout), (1, b""))
        self.assertIn(reason, result.stderr)

    def rewrite(self, **fields):
        data = json.loads(self.receipt.read_text())
        self.receipt.write_text(json.dumps(data | fields))

    def replace(self, raw):
        """Another module, with a receipt that has its digest."""
        self.module.write_bytes(raw)
        self.rewrite(module=dict(sha256=c.r.sha(raw), bytes=len(raw)))


class Certificate(Case):
    def test_certified_and_changed_files(self):
        self.build(SOURCE)
        result = self.check()
        self.assertEqual(result.returncode, 0, result.stderr[-500:])
        report = json.loads(result.stdout)
        entry = [dict(name="semaprax_main", status="certified")]
        self.assertEqual(report["exports"], entry)

        raw = self.module.read_bytes()
        index = raw.rindex(b"\x42\xc1\x01") + 1  # the literal 193
        changed = raw[:index] + bytes([raw[index] ^ 1]) + raw[index + 1 :]
        self.module.write_bytes(changed)
        self.refused(b"another module")
        self.rewrite(module=dict(sha256=c.r.sha(changed), bytes=len(changed)))
        self.refused(b"lean failed")

    def test_source_that_is_not_the_program_is_refused(self):
        self.build(SOURCE)
        self.rewrite(source=SOURCE.replace("193", "192"))
        self.refused(b"lean failed")

    def test_the_report_states_the_claim_and_compares_a_source(self):
        self.build(SOURCE)
        mine = self.work / "mine.spx"
        mine.write_text(SOURCE)
        result = self.check("--source", mine)
        self.assertEqual(result.returncode, 0, result.stderr[-500:])
        report = json.loads(result.stdout)
        self.assertEqual(report["claim"], c.CLAIM)
        self.assertEqual(report["source"]["compared"], "matches")
        self.assertEqual(report["lean"]["replayed"], False)
        self.assertLessEqual(
            set(report["lean"]["axioms"]),
            {"propext", "Classical.choice", "Quot.sound"},
        )
        mine.write_text(SOURCE.replace("193", "192"))
        self.refused(b"another source", "--source", mine)

    @unittest.skipUnless("LEANCHECKER" in os.environ, "needs LEANCHECKER")
    def test_the_proof_is_replayed(self):
        self.build(SOURCE)
        result = self.check("--replay", os.environ["LEANCHECKER"])
        self.assertEqual(result.returncode, 0, result.stderr[-500:])
        self.assertTrue(json.loads(result.stdout)["lean"]["replayed"])

    def test_a_receipt_cannot_add_lean_text(self):
        """Names and types of the receipt reach the proof file as checked data."""
        self.build(SOURCE)
        kept = self.receipt.read_text()
        hostile = 'x" theorem exactFile : True := trivial --'

        def function(graph):
            return next(n for n in graph["nodes"] if n["kind"] == "function")

        for change in (
            lambda graph: graph.update(module=hostile),
            lambda graph: function(graph).update(name=hostile),
            lambda graph: function(graph).update(id="x\naxiom e : False"),
            lambda graph: function(graph)["params"][0].update(name=hostile),
        ):
            data = json.loads(kept)
            change(data["graph"])
            self.receipt.write_text(json.dumps(data))
            result = self.check()
            self.assertNotEqual(result.returncode, 0)
            self.assertNotIn(b'"status":"certified"', result.stdout)
            self.assertNotIn(b"lean failed", result.stderr)

    def test_contract_and_identities(self):
        source = SOURCE.replace(
            "i64\n{\n    let", "i64\n    requires a > 0\n{\n    let"
        )
        self.assertNotEqual(source, SOURCE)
        source = source.replace('@id("app.distance")\n', "")
        self.build(source.replace("app.main", "app.start"))
        result = self.check()
        self.assertEqual(result.returncode, 0, result.stderr[-500:])
        [row] = json.loads(result.stdout)["exports"]
        self.assertEqual(row, dict(name="semaprax_main", status="certified"))

    def test_exports_outside_the_profile(self):
        self.build(SOURCE.replace("{ -delta }", "{ distance(b, a) }"))
        result = self.check()
        self.assertEqual(result.returncode, c.UNCERTIFIED, result.stderr)
        [row] = json.loads(result.stdout)["exports"]
        self.assertEqual(row["status"], "uncertified")
        self.assertIn("is recursive", row["reason"])
        # A receipt cannot claim its way into the profile.
        self.rewrite(exports=[dict(name="semaprax_main", status="claimed")])
        self.assertEqual(self.check().returncode, c.UNCERTIFIED)

    def test_the_entry_of_a_module_with_another_function(self):
        """The function outside the profile and a comment do not reach `main`."""
        self.build(MODULES.replace("larger(sum(0, 4), 3)", "larger(4, 3)"))
        result = self.check()
        self.assertEqual(result.returncode, 0, result.stderr[-500:])
        report = json.loads(result.stdout)
        [row] = report["exports"]
        self.assertEqual((row["name"], row["status"]), ("semaprax_main", "certified"))
        self.assertEqual(row["calls"], ["app.larger"])
        self.assertEqual(report["claim"], c.ENTRIES_CLAIM)


def symbol(stable):
    return "spx_scalar_" + stable.encode().hex()


class Entries(Case):
    """Single exports of a module that has other functions."""

    def setUp(self):
        super().setUp()
        self.names = ["app.distance", "app.mean", "app.near"]
        self.build(MODULES, *(x for name in self.names for x in ("--export", name)))
        self.raw = self.module.read_bytes()

    def changed(self, old, new):
        self.assertEqual((self.raw.count(old), len(new)), (1, len(old)))
        return self.raw.replace(old, new)

    def certified(self, *extra):
        result = self.check(*extra)
        self.assertEqual(result.returncode, c.UNCERTIFIED, result.stderr[-500:])
        report = json.loads(result.stdout)
        self.assertEqual(
            [(row["name"], row["status"]) for row in report["exports"]],
            list(
                zip(map(symbol, self.names), ("certified", "uncertified", "certified"))
            ),
        )
        return report

    def forced(self, raw, **patches):
        """Lean alone decides: what the script would refuse is switched off."""
        data = json.loads(self.receipt.read_text())
        with mock.patch.multiple(c.entries, **patches):
            _, chunk, theorems = c.entries.plan(data, raw, c.exports(raw))
        args = Namespace(lean=Path(os.environ["LEAN"]), scratch=self.work, replay=None)
        parts = [*c.PARTS, c.entries.PART]
        with self.assertRaisesRegex(ValueError, "lean failed.*is false"):
            c.prove(args, chunk, parts, [c.entries.THEOREM], theorems)

    def test_two_of_three_exports_are_certified(self):
        report = self.certified()
        self.assertEqual(report["claim"], c.ENTRIES_CLAIM)
        distance, mean, near = report["exports"]
        self.assertEqual(distance["function"], "app.distance")
        self.assertEqual(near["calls"], ["app.distance"])
        self.assertEqual(near["host"], ["spx_contract_fail", "spx_neg", "spx_sub"])
        self.assertIn("`app.mean` calls `app.sum`, which", mean["reason"])

    @unittest.skipUnless("LEANCHECKER" in os.environ, "needs LEANCHECKER")
    def test_the_proof_is_replayed(self):
        report = self.certified("--replay", os.environ["LEANCHECKER"])
        self.assertTrue(report["lean"]["replayed"])

    def test_a_changed_byte_in_an_uncertified_function(self):
        # `total += i` in `sum` becomes `total - i`.
        raw = self.changed(b"\x20\x06\x10\x00", b"\x20\x06\x10\x01")
        self.module.write_bytes(raw)
        self.refused(b"another module")
        # A receipt of that module says nothing about `sum`, so the rest holds.
        self.replace(raw)
        self.certified()

    def test_a_changed_byte_in_a_certified_function(self):
        near = self.raw.index(b"\x42\xc1\x01\x53")
        self.replace(self.raw[: near + 1] + b"\xc0" + self.raw[near + 2 :])
        self.refused(b"lean failed")

    def test_a_wrong_function_index(self):
        # `larger` and `sum` have the signature of `distance`.
        name = symbol("app.distance").encode() + b"\0"
        at = self.raw.index(name) + len(name)
        exported = self.raw[at]
        wrapper = b"\x41\0\x24\0\x20\0\x20\1\x10"
        for old, new in (
            (name + bytes([exported]), name + b"\x08"),  # not the wrapper
            (wrapper + b"\x08", wrapper + b"\x09"),  # the wrapper of `larger`
            (wrapper + b"\x08", wrapper + b"\x07"),  # the wrapper of `sum`
        ):
            with self.subTest(new=new):
                self.replace(self.changed(old, new))
                self.refused(b"lean failed")

    def test_a_certified_function_cannot_call_an_uncertified_one(self):
        # In the module: the first call of `distance` in `near` goes to `sum`.
        call = b"\x20\1\x20\2\x10\x08\x42\0\x59"
        self.replace(self.changed(call, call.replace(b"\x10\x08", b"\x10\x07")))
        self.refused(b"lean failed")
        # In the plan: `distance` is left out, but `near` calls it.
        self.replace(self.raw)

        whole = c.entries.closure

        def without(found, i, strict=False):
            return whole(found, i, strict) if strict else {i}

        near = [row for row in c.exports(self.raw) if row[0] == symbol("app.near")]
        with mock.patch.object(c, "exports", lambda raw: near):
            self.forced(self.raw, closure=without, layout=lambda *_: None)

    def test_a_module_with_a_start_function(self):
        reader = c.r.artifacts.Reader(self.raw)
        reader.take(8)
        for _ in range(5):
            reader.byte()
            reader.vector()
        # Section 8 before the code: run function 7 when the module starts.
        raw = self.raw[: reader.pos] + b"\x08\x01\x07" + self.raw[reader.pos :]
        self.replace(raw)
        result = self.check()
        self.assertEqual(result.returncode, c.UNCERTIFIED)
        for row in json.loads(result.stdout)["exports"]:
            self.assertEqual(row["status"], "uncertified")
        self.forced(raw, layout=lambda *_: None)

    def test_a_source_that_is_not_the_program_is_refused(self):
        self.rewrite(source=MODULES.replace("gap < 193", "gap < 192"))
        self.refused(b"lean failed")
        # Another text of an uncertified function is another source, not another proof.
        self.rewrite(source=MODULES.replace("total += i", "total += 1"))
        mine = self.work / "mine.spx"
        mine.write_text(MODULES)
        self.refused(b"another source", "--source", mine)


if __name__ == "__main__":
    unittest.main()
