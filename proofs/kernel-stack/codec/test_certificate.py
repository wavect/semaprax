"""Check receipts of `build --target wasm --certify` with the module alone."""

import json
import os
from pathlib import Path
import re
import shutil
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
STATEMENTS = (HERE / "statements.spx").read_text()
PRINTS = """module test.prints;

permit { process.stdout.write, process.stderr.write }

@id("app.steps")
fn steps(n: i64) -> i64
{
    let mut now = n;
    let mut count = 0;
    while now != 1 {
        if now % 2 == 0 { now /= 2; } else { now = 3 * now + 1; }
        count += 1;
    }
    count
}

@id("app.half")
fn half(n: f64) -> f64
{
    n / 2.0
}

@id("app.main")
fn main() -> i64
{
    for i in 1..=3 {
        println("{i}: {} steps", steps(i));
        if i == 2 { eprintln("two"); }
    }
    0
}
"""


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

    def uncertified(self, reason):
        """No export has a proof, each for this reason."""
        result = self.check()
        self.assertEqual(result.returncode, c.UNCERTIFIED, result.stderr[-500:])
        report = json.loads(result.stdout)
        self.assertEqual((report["claim"], report["lean"]), (None, None))
        for row in report["exports"]:
            self.assertEqual(row["status"], "uncertified")
            self.assertIn(reason, row["reason"])

    def rewrite(self, **fields):
        data = json.loads(self.receipt.read_text())
        self.receipt.write_text(json.dumps(data | fields))

    def replace(self, raw):
        """Another module, with a receipt that has its digest."""
        self.module.write_bytes(raw)
        self.rewrite(module=dict(sha256=c.r.sha(raw), bytes=len(raw)))


class Certificate(Case):
    def test_a_weaker_guard_cannot_replace_the_certified_postcondition(self):
        node = shutil.which(os.environ.get("NODE", "node"))
        self.assertIsNotNone(node, "set NODE to the Node executable")
        root = self.work

        def checked(label, comparison, expected):
            self.work = root / label
            self.work.mkdir()
            self.build(f"""module demo;

@id("demo.copy")
fn copy(x: i64) -> i64
    requires x >= 0
    ensures x {comparison} 0 || result == x
{{
    0
}}

@id("demo.main")
fn main() -> i64
{{
    copy(7)
}}
""")
            result = self.check("--source", self.work / "case.spx")
            self.assertEqual(result.returncode, 0, result.stderr[-500:])
            report = json.loads(result.stdout)
            self.assertEqual(report["source"]["compared"], "matches")
            self.assertEqual(report["claim"], c.CLAIM)
            self.assertEqual(
                report["exports"],
                [dict(name="semaprax_main", status="certified", ends="proved")],
            )
            self.assertEqual(
                c.r.artifacts.observe(Path(node).resolve(), self.work, self.module),
                expected,
            )
            return self.module.read_bytes()

        weak = checked("weak", ">=", dict(value="0"))
        failure = dict(schema="semaprax.status.v1", domain_id="semaprax.contract.v1", code=2)
        strong = checked("strong", "<", dict(status=failure))
        # A single i64.lt_s becomes i64.ge_s. Keep the strong source and
        # graph, replacing only the module and its receipt length and digest.
        self.assertEqual(
            [(a, b) for a, b in zip(strong, weak, strict=True) if a != b],
            [(0x53, 0x59)],
        )
        self.replace(weak)
        self.refused(b"lean failed", "--source", self.work / "case.spx")

    def test_certified_and_changed_files(self):
        self.build(SOURCE)
        result = self.check()
        self.assertEqual(result.returncode, 0, result.stderr[-500:])
        report = json.loads(result.stdout)
        entry = [dict(name="semaprax_main", status="certified", ends="proved")]
        self.assertEqual(report["exports"], entry)

        raw = self.module.read_bytes()
        index = raw.rindex(b"\x42\xc1\x01") + 1  # the literal 193
        changed = raw[:index] + bytes([raw[index] ^ 1]) + raw[index + 1 :]
        self.module.write_bytes(changed)
        self.refused(b"another module")
        self.rewrite(module=dict(sha256=c.r.sha(changed), bytes=len(changed)))
        self.refused(b"lean failed")

    def test_the_toolchain_explains_and_runs_the_exported_checker(self):
        self.build(SOURCE)
        tools = self.work / "checker with spaces"
        cli = [os.environ["SPX"], "certificate"]
        explained = subprocess.run(
            [*cli, "explain", self.module], capture_output=True, check=True
        )
        self.assertIn(b'export "semaprax_main": claimed', explained.stdout)
        self.assertIn(b"No proof ran", explained.stdout)
        subprocess.run([*cli, "export-checker", tools], capture_output=True, check=True)
        args = [
            *cli, "verify", self.module, "--python", sys.executable,
            "--checker", tools / "kernel-stack/codec/certificate.py",
            "--lean", os.environ["LEAN"], "--scratch", self.work,
            "--source", self.work / "case.spx",
        ]
        # Only the named interpreter can launch the checker.
        env = os.environ | {"PATH": ""}
        result = subprocess.run(args, env=env, capture_output=True, timeout=2400)
        self.assertEqual(result.returncode, 0, result.stderr[-500:])
        report = json.loads(result.stdout)
        self.assertEqual(report["source"]["compared"], "matches")
        self.assertEqual(report["exports"][0]["status"], "certified")
        self.module.write_bytes(self.module.read_bytes() + b"\0")
        result = subprocess.run(args, env=env, capture_output=True, timeout=60)
        self.assertEqual((result.returncode, result.stdout), (1, b""))
        self.assertIn(b"another module", result.stderr)

    def test_the_receipt_cannot_supply_a_verdict_or_remove_the_exports(self):
        self.build(SOURCE)
        data = json.loads(self.receipt.read_text())
        name = data["exports"][0]["name"]
        for patch in (
            dict(exports=[]),
            dict(exports={}),
            dict(exports=[dict(name=name, status="certified")]),
            dict(exports=[dict(name=name, status="uncertified", reason=42)]),
            dict(exports=data["exports"] * 2),
            dict(graph=None),
            dict(module=data["module"] | {"bytes": float(data["module"]["bytes"])}),
        ):
            with self.subTest(patch=patch):
                self.receipt.write_text(json.dumps(data | patch))
                self.refused(b"receipt")
        self.receipt.write_text('{"schema":"forged",' + json.dumps(data)[1:])
        self.refused(b"duplicate field")

    def test_source_that_is_not_the_program_is_refused(self):
        self.build(SOURCE)
        self.rewrite(source=SOURCE.replace("193", "192"))
        self.uncertified("has another source text than the model gives to it")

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

        # A quoted source line reaches the proof only as an array of bytes.
        data = json.loads(kept)
        data["source"] += hostile + "\naxiom injected : False\n"
        proof, judge = c.claim(data, self.module.read_bytes())
        for chunk in (proof, judge):
            self.assertNotIn(hostile, chunk)
            self.assertNotIn("axiom injected", chunk)
            self.assertIn(c.r.array(data["source"].encode()), chunk)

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
        self.assertEqual(
            row, dict(name="semaprax_main", status="certified", ends="proved")
        )

    def test_exports_outside_the_profile(self):
        self.build(
            SOURCE.replace("{ -delta }", "{ if 0.5 < 1.0 { delta } else { 0 } }")
        )
        self.uncertified("is outside the profile (")
        # A receipt cannot claim its way into the profile.
        self.rewrite(exports=[dict(name="semaprax_main", status="claimed")])
        self.uncertified("is outside the profile (")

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


class Floating(Case):
    def example(self, file, stable):
        self.build((HERE.parent / "float" / file).read_text(), "--export", stable)
        receipt = json.loads(self.receipt.read_text())
        self.assertEqual(receipt["exports"][0]["status"], "uncertified")
        self.assertEqual(receipt["source"], (self.work / "case.spx").read_text())

    def certified(self, stable, *extra, operator="-"):
        result = self.check("--source", self.work / "case.spx", *extra)
        self.assertEqual(result.returncode, 0, result.stderr[-500:])
        report = json.loads(result.stdout)
        self.assertEqual(report["claim"], c.floating.claim(operator))
        self.assertEqual(report["source"]["compared"], "matches")
        self.assertEqual(report["exports"], [dict(
            name=symbol(stable), function=stable, status="certified", ends="proved",
            calls=[], host=[], depth_limit="not reached",
        )])
        self.assertEqual(report["lean"]["replayed"], "--replay" in extra)
        self.assertLessEqual(set(report["lean"]["axioms"]), {"propext", "Classical.choice", "Quot.sound"})
        return report["claim"]

    def test_default_export_keeps_the_integer_profile(self):
        self.build((HERE.parent / "float" / "difference.spx").read_text())
        raw = self.module.read_bytes()
        data = c.receipt(self.receipt.read_bytes(), raw)
        self.assertEqual(c.exports(raw), [(c.ENTRY, "function")])
        self.assertIsNone(c.floating.candidate(data, raw, [c.ENTRY]))
        plan = c.entries.plan(data, raw, c.exports(raw))
        self.assertEqual(plan.rows[0]["function"], "main")
        self.assertTrue(plan.chunk)

    def test_subtraction_and_changed_operation(self):
        self.example("difference.spx", "app.diff")
        replay = ["--replay", os.environ["LEANCHECKER"]] if "LEANCHECKER" in os.environ else []
        claim = self.certified("app.diff", *replay)
        self.assertIn("f64.sub (0xa1)", claim["ends"])
        self.assertIn("f64.sub", " ".join(claim["assumes"]))
        raw = self.module.read_bytes()
        sub = b"\x20\x00\x20\x01\xa1"
        self.assertEqual(raw.count(sub), 1)
        self.replace(raw.replace(sub, sub[:-1] + b"\xa0"))
        self.refused(b"the file does not have the code of the source")

    def test_reversed_operands_and_renamed_export(self):
        self.example("projected.spx", "geometry.shift")
        self.certified("geometry.shift")
        raw = self.module.read_bytes()
        body = b"\x20\x01\x20\x00\xa1"
        self.assertEqual(raw.count(body), 1)
        self.replace(raw.replace(body, b"\x20\x00\x20\x01\xa1"))
        self.refused(b"the file does not have the code of the source")

    def binary(self, operator, instruction, opcode, reverse=False):
        file, stable = (
            ("projected.spx", "geometry.shift") if reverse else ("difference.spx", "app.diff")
        )
        source = (HERE.parent / "float" / file).read_text()
        self.assertEqual(source.count(" - "), 1)
        self.build(source.replace(" - ", f" {operator} "), "--export", stable)
        receipt = json.loads(self.receipt.read_text())
        self.assertEqual(receipt["exports"][0]["status"], "uncertified")
        replay = ["--replay", os.environ["LEANCHECKER"]] if "LEANCHECKER" in os.environ else []
        claim = self.certified(stable, *replay, operator=operator)
        self.assertIn(f"{instruction} (0x{opcode:02x})", claim["ends"])
        self.assertIn(instruction, " ".join(claim["assumes"]))
        raw = self.module.read_bytes()
        reads = b"\x20\x01\x20\x00" if reverse else b"\x20\x00\x20\x01"
        body = reads + bytes([opcode])
        self.assertEqual(raw.count(body), 1)
        # Another admitted, well-typed operation must still fail with a new digest.
        self.replace(raw.replace(body, reads + b"\xa1"))
        self.refused(b"the file does not have the code of the source")

    def test_addition(self):
        self.binary("+", "f64.add", 0xA0)

    def test_reversed_addition(self):
        self.binary("+", "f64.add", 0xA0, reverse=True)

    def test_multiplication(self):
        self.binary("*", "f64.mul", 0xA2)

    def test_reversed_multiplication(self):
        self.binary("*", "f64.mul", 0xA2, reverse=True)

    def test_division(self):
        self.binary("/", "f64.div", 0xA3)

    def test_reversed_division(self):
        self.binary("/", "f64.div", 0xA3, reverse=True)

    def test_a_graph_cannot_replace_the_operator(self):
        self.example("difference.spx", "app.diff")
        data = json.loads(self.receipt.read_text())
        graph = data["graph"]
        fn = next(node for node in graph["nodes"] if node["id"] == "app.diff")
        expr = fn["body"]["tail"]
        self.assertEqual(expr["op"], "-")
        expr["op"] = "+"
        self.rewrite(graph=graph)
        result = self.check()
        self.assertEqual(result.returncode, c.UNCERTIFIED, result.stderr[-500:])
        self.assertIsNone(json.loads(result.stdout)["claim"])
        expr["op"] = 'sub⟩\naxiom forged : False'
        self.assertIsNone(c.floating.candidate(data, self.module.read_bytes(), [symbol("app.diff")]))

    def test_a_graph_cannot_supply_lean_text_or_change_operand_order(self):
        self.example("difference.spx", "app.diff")
        data = json.loads(self.receipt.read_text())
        graph = data["graph"]
        fn = next(node for node in graph["nodes"] if node["id"] == "app.diff")
        expr = fn["body"]["tail"]
        expr["left"], expr["right"] = expr["right"], expr["left"]
        self.rewrite(graph=graph)
        result = self.check()
        self.assertEqual(result.returncode, c.UNCERTIFIED, result.stderr[-500:])
        self.assertIsNone(json.loads(result.stdout)["claim"])
        fn["name"] = 'a"\naxiom forged : False'
        self.assertIsNone(c.floating.candidate(data, self.module.read_bytes(), [symbol("app.diff")]))


class CopyExport(Case):
    """The one-field Copy projection with a private Wasm frame."""

    SOURCE = """module aff.core;

@id("aff.pair")
record Pair {
    @id("aff.pair.left")
    left: i64,
}

@id("aff.first")
fn first(value: i64) -> i64
{
    let pair = Pair { left: value };
    pair.left
}

@id("aff.main")
fn main() -> i64
{
    0
}
"""

    def setUp(self):
        super().setUp()
        self.build(self.SOURCE, "--export", "aff.first")
        receipt = json.loads(self.receipt.read_text())
        self.assertEqual(receipt["source"], self.SOURCE)
        self.assertEqual(receipt["exports"][0]["status"], "uncertified")

    @unittest.skipUnless("LEANCHECKER" in os.environ, "needs LEANCHECKER")
    def test_first_is_certified_with_fresh_replay(self):
        result = self.check("--source", self.work / "case.spx", "--replay", os.environ["LEANCHECKER"])
        self.assertEqual(result.returncode, 0, result.stderr[-500:])
        report = json.loads(result.stdout)
        self.assertEqual(report["claim"], c.copy_export.CLAIM)
        self.assertIn("aff.first", report["claim"]["scope"])
        self.assertEqual(report["source"]["compared"], "matches")
        self.assertEqual(report["exports"], [dict(
            name="spx_scalar_6166662e6669727374", function="aff.first",
            status="certified", ends="proved", calls=[], host=[], depth_limit="not reached",
        )])
        self.assertIs(report["lean"]["replayed"], True)
        self.assertLessEqual(
            set(report["lean"]["axioms"]), {"propext", "Classical.choice", "Quot.sound"}
        )

    def test_a_changed_result_load_is_refused_with_a_fresh_digest(self):
        raw = bytearray(self.module.read_bytes())
        self.assertEqual(raw[932:935], b"\x29\x03\x00")  # i64.load align=8 offset=0
        raw[934] = 8
        self.replace(bytes(raw))
        self.refused(b"the file does not have the code of the source")

    def test_a_changed_projection_is_refused_with_the_original_module(self):
        graph = json.loads(self.receipt.read_text())["graph"]
        fn = next(node for node in graph["nodes"] if node["id"] == "aff.first")
        field, = fn["body"]["tail"]["place"]["projections"]
        self.assertEqual(field["field"], "aff.pair.left")
        field["field"] = "aff.pair.right"
        self.rewrite(graph=graph)
        self.refused(b"Copy graph")


class SumExport(Case):
    """Three source constructors with a common scalar ABI and private layout."""

    SOURCES = {
        "option": """module aff.core;

@id("aff.first")
fn first(value: i64) -> i64
{
    let item = Option<i64>::Some { value: value };
    match item { Some(kept) => kept, _ => 0, }
}

@id("aff.main")
fn main() -> i64
{
    0
}
""",
        "result": """module aff.core;

@id("aff.first")
fn first(value: i64) -> i64
{
    let item = Result<i64, i64>::Err { error: value };
    match item { Err(kept) => kept, _ => 0, }
}

@id("aff.main")
fn main() -> i64
{
    0
}
""",
        "choice": """module aff.core;

@id("aff.choice")
variant Choice {
    @id("aff.empty")
    Empty,
    @id("aff.full")
    Full {
        @id("aff.payload")
        value: i64,
    },
}

@id("aff.first")
fn first(value: i64) -> i64
{
    let item = Choice::Full { value: value };
    match item { Choice::Full { value: kept } => kept, _ => 0, }
}

@id("aff.main")
fn main() -> i64
{
    0
}
""",
    }

    def example(self, kind):
        self.build(self.SOURCES[kind], "--export", "aff.first")
        data = json.loads(self.receipt.read_text())
        self.assertEqual(data["source"], self.SOURCES[kind])
        self.assertEqual(data["exports"][0]["status"], "uncertified")
        return data

    def test_selected_payloads_share_code_but_use_distinct_source_proofs(self):
        image = None
        for kind, label in [("option", "Option::Some"), ("result", "Result::Err"),
                            ("choice", "Choice::Full")]:
            with self.subTest(kind=kind), tempfile.TemporaryDirectory(dir=self.work) as case:
                previous = self.work
                self.work = Path(case)
                try:
                    self.example(kind)
                    raw = self.module.read_bytes()
                    if image is None:
                        image = raw
                    self.assertEqual(raw, image)
                    replay = ["--replay", os.environ["LEANCHECKER"]] if (
                        kind == "option" and "LEANCHECKER" in os.environ
                    ) else []
                    result = self.check("--source", self.work / "case.spx", *replay)
                    self.assertEqual(result.returncode, 0, result.stderr[-700:])
                    report = json.loads(result.stdout)
                    self.assertEqual(report["source"]["compared"], "matches")
                    self.assertIn(label, report["claim"]["meaning"])
                    self.assertIn("[65480, 65536)", report["claim"]["ends"])
                    self.assertEqual(report["exports"], [dict(
                        name=symbol("aff.first"), function="aff.first", status="certified",
                        ends="proved", calls=[], host=[], depth_limit="not reached",
                    )])
                    self.assertEqual(report["lean"]["replayed"], bool(replay))
                    self.assertLessEqual(set(report["lean"]["axioms"]),
                                         {"propext", "Classical.choice", "Quot.sound"})
                finally:
                    self.work = previous

    def test_changed_tag_with_a_fresh_digest_is_refused(self):
        self.example("option")
        raw = bytearray(self.module.read_bytes())
        self.assertEqual(raw[327:332], bytes([0x41, 1, 0x36, 2, 0]))
        raw[328] = 0
        self.replace(bytes(raw))
        self.refused(b"the file does not have the code of the source")

    def test_identical_bytes_do_not_make_the_source_graph_interchangeable(self):
        self.example("result")
        self.rewrite(source=self.SOURCES["option"])
        self.refused(b"Copy graph")


class ReadOnly(Case):
    """Two closed main calls, with a separate verdict for exported memory."""

    SOURCES = {
        "list": """module aff.core;

@id("aff.main")
fn main() -> i64
{
    let list = list_cons(42, list_nil());
    match list_uncons(list) { ListStep::Nil {} => 0, ListStep::Cons { head, tail } => head, }
}
""",
        "literal": r"""module aff.core;

@id("aff.main")
fn main() -> i64
{
    string_len(str"é\u{0}x")
}
""",
    }

    def example(self, kind):
        self.build(self.SOURCES[kind])
        receipt = json.loads(self.receipt.read_text())
        self.assertEqual(receipt["source"], self.SOURCES[kind])
        self.assertEqual(receipt["exports"][0]["status"], "uncertified")

    def main_report(self, expected, *extra):
        result = self.check("--source", self.work / "case.spx", *extra)
        self.assertEqual(result.returncode, expected, result.stderr[-700:])
        report = json.loads(result.stdout)
        self.assertEqual(report["source"]["compared"], "matches")
        self.assertIn("semaprax_main", report["claim"]["scope"])
        self.assertEqual(report["lean"]["replayed"], "--replay" in extra)
        self.assertLessEqual(
            set(report["lean"]["axioms"]), {"propext", "Classical.choice", "Quot.sound"}
        )
        main, *rest = report["exports"]
        self.assertEqual(main["name"], "semaprax_main")
        self.assertEqual(main["status"], "certified")
        self.assertEqual(main["ends"], "proved")
        return rest

    def test_list_main_returns_the_head(self):
        self.example("list")
        replay = ["--replay", os.environ["LEANCHECKER"]] if "LEANCHECKER" in os.environ else []
        self.assertEqual(self.main_report(0, *replay), [])

    def test_literal_main_does_not_certify_the_memory_export(self):
        self.example("literal")
        memory, = self.main_report(c.UNCERTIFIED)
        self.assertEqual(memory["name"], "__spx_byte_memory")
        self.assertEqual(memory["status"], "uncertified")
        self.assertTrue(memory["reason"])

    def test_changed_list_capacity_comparison_with_fresh_digest_is_refused(self):
        self.example("list")
        raw = self.module.read_bytes()
        # Changing ge_u to gt_u skips the first required growth at 65536.
        growth = bytes.fromhex("23 03 41 10 76 3f 00 4f")
        self.assertEqual(raw.count(growth), 1)
        self.replace(raw.replace(growth, growth[:-1] + b"\x4b"))
        self.refused(b"the file does not have the code of the source")

    def test_changed_list_head_with_fresh_digest_is_refused(self):
        self.example("list")
        raw = self.module.read_bytes()
        head = b"\x42\x2a\x21\x07"  # i64.const 42, local.set 7
        self.assertEqual(raw.count(head), 1)
        self.replace(raw.replace(head, b"\x42\x2b\x21\x07"))
        self.refused(b"the file does not have the code of the source")

    def test_changed_literal_bytes_with_same_length_and_fresh_digest_are_refused(self):
        self.example("literal")
        raw = self.module.read_bytes()
        data = "é\0x".encode()
        self.assertEqual(raw.count(data), 1)
        # Keep valid UTF-8 and the same length, including the embedded NUL.
        self.replace(raw.replace(data, "è\0x".encode()))
        self.refused(b"the file does not have the code of the source")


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
            plan = c.entries.plan(data, raw, c.exports(raw))
        self.assertFalse(plan.wide)
        args = Namespace(lean=Path(os.environ["LEAN"]), scratch=self.work, replay=None)
        parts = [*c.PARTS, c.entries.PART]
        with self.assertRaisesRegex(ValueError, "lean failed.*is false"):
            lean = c.Lean(args, self.work, parts)
            lean.prove(plan.chunk, [c.entries.THEOREM], plan.theorems)

    def test_two_of_three_exports_are_certified(self):
        report = self.certified()
        self.assertEqual(report["claim"], c.ENTRIES_CLAIM)
        self.assertIn("no start function", " ".join(report["claim"]["rest"]))
        self.assertIn("other functions", " ".join(report["claim"]["assumes"]))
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

    def test_duplicated_graph_id_cannot_redirect_an_export(self):
        graph = json.loads(self.receipt.read_text())["graph"]
        functions = [node for node in graph["nodes"] if node["kind"] == "function"]
        functions[1]["id"] = functions[0]["id"]
        self.rewrite(graph=graph)
        self.refused(b"receipt graph identity")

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
            self.forced(self.raw, closure=without, layout=lambda *_: 7)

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
        self.forced(raw, layout=lambda *_: 7)

    def test_a_source_that_is_not_the_program_is_refused(self):
        # `near` has another text, and the proof for `distance` holds.
        self.rewrite(source=MODULES.replace("gap < 193", "gap < 192"))
        result = self.check()
        self.assertEqual(result.returncode, c.UNCERTIFIED, result.stderr[-500:])
        distance, mean, near = json.loads(result.stdout)["exports"]
        self.assertEqual(distance["status"], "certified")
        self.assertEqual((mean["status"], near["status"]), ("uncertified",) * 2)
        self.assertIn("another source text", near["reason"])
        # Another text of an uncertified function is another source, not another proof.
        self.rewrite(source=MODULES.replace("total += i", "total += 1"))
        mine = self.work / "mine.spx"
        mine.write_text(MODULES)
        self.refused(b"another source", "--source", mine)


class Statements(Case):
    """Assignments, loops, early exits, prints and recursion."""

    OTHER = b"the file does not have the code of the source"

    def module_of_exports(self, *names):
        self.build(STATEMENTS, *(x for name in names for x in ("--export", name)))
        self.raw = self.module.read_bytes()

    def changed(self, old, new):
        self.assertEqual((self.raw.count(old), len(new)), (1, len(old)))
        self.replace(self.raw.replace(old, new))

    def accepted(self, *extra):
        result = self.check(*extra)
        self.assertEqual(result.returncode, 0, result.stderr[-500:])
        report = json.loads(result.stdout)
        self.assertEqual(report["claim"], c.STATEMENTS_CLAIM)
        self.assertLessEqual(
            set(report["lean"]["axioms"]),
            {"propext", "Classical.choice", "Quot.sound"},
        )
        return report["exports"]

    def test_each_export_says_whether_its_runs_end(self):
        names = [
            "app.fib",
            "app.first",
            "app.gcd",
            "app.larger",
            "app.power",
            "app.total",
            "app.within",
        ]
        self.module_of_exports(*names)
        mine = self.work / "mine.spx"
        mine.write_text(STATEMENTS)
        rows = self.accepted("--source", mine)
        found = {row["function"]: (row["ends"], row["depth_limit"]) for row in rows}
        self.assertEqual(
            found,
            {
                "app.fib": ("not claimed", "can be reached"),
                "app.first": ("proved", "not reached"),
                "app.gcd": ("not claimed", "not reached"),
                "app.larger": ("proved", "not reached"),
                "app.power": ("proved", "not reached"),
                "app.total": ("not claimed", "not reached"),
                "app.within": ("proved", "not reached"),
            },
        )

    def test_while_exits_on_the_first_turn(self):
        source = (HERE / "one-turn.spx").read_text()
        self.build(source, "--export", "app.bump", "--export", "app.early")
        self.raw = self.module.read_bytes()
        rows = self.accepted("--source", self.work / "case.spx")
        self.assertEqual(
            {row["function"]: (row["ends"], row["depth_limit"]) for row in rows},
            {"app.bump": ("proved", "not reached"), "app.early": ("proved", "not reached")},
        )
        # Replace the guard's i64.const 61 with 60 and refresh the digest.
        self.changed(b"\x42\x3d\x53", b"\x42\x3c\x53")
        self.refused(self.OTHER)

    def test_counter_distance_must_decrease(self):
        source = (HERE / "counter.spx").read_text()
        self.build(source, "--export", "app.climb", "--export", "app.stuck")
        self.raw = self.module.read_bytes()
        rows = self.accepted("--source", self.work / "case.spx")
        self.assertEqual(
            {row["function"]: (row["ends"], row["depth_limit"]) for row in rows},
            {"app.climb": ("proved", "not reached"), "app.stuck": ("not claimed", "not reached")},
        )
        # Change only the real counter's bound, then refresh the module digest.
        self.changed(b"\x42\x39\x53", b"\x42\x38\x53")
        self.refused(self.OTHER)

    def test_a_changed_byte_in_a_loop(self):
        self.module_of_exports("app.power")
        # The import of the multiplication becomes the one of the addition.
        self.assertEqual(self.raw.count(b"\x10\x02\x21"), 1)
        self.changed(b"\x10\x02\x21", b"\x10\x00\x21")
        self.refused(self.OTHER)
        # Without the first computation the proof fails too.
        with mock.patch.object(c.Lean, "judge", lambda self, text: [True] * 2):
            args = [self.module, self.receipt, None, None]
            names = ("module", "receipt", "source", "replay")
            args = Namespace(**dict(zip(names, args)), scratch=self.work)
            args.lean = Path(os.environ["LEAN"])
            with self.assertRaisesRegex(ValueError, "lean failed.*covers.*is false"):
                c.verify(args)

    def test_a_changed_byte_in_a_recursive_function(self):
        self.module_of_exports("app.fib")
        # `n < 2` becomes `n < 3`.
        self.changed(b"\x42\x02\x53", b"\x42\x03\x53")
        self.refused(self.OTHER)

    def test_a_changed_byte_in_a_self_tail_call(self):
        self.module_of_exports("app.total")
        # The two arguments go to each other's parameter.
        self.changed(b"\x21\x01\x21\x00\x0c\x01", b"\x21\x00\x21\x01\x0c\x01")
        self.refused(self.OTHER)

    def test_a_changed_byte_in_a_let_of_an_expression(self):
        self.module_of_exports("app.within")
        # The import of the subtraction in `gap` becomes the one of the addition.
        self.changed(b"\x10\x01\x21", b"\x10\x00\x21")
        self.refused(self.OTHER)

    def test_a_let_that_the_source_model_does_not_read(self):
        body = "1 + if true { let b = 2; b } else { 3 }"
        self.build(STATEMENTS.replace("larger(power(2, 5), gcd(12, 18))", body))
        self.uncertified("has a `let` inside an operand or a condition")

    def test_a_large_frame_counts_as_two_calls(self):
        """The model counts one, so its depth limit would not be that of the module."""
        sums = f"    t = {' + '.join(['n'] * 97)};\n" * 16
        body = f"{{\n    let mut t = 0;\n{sums}    1 + large(n - t)\n}}\n"
        source = STATEMENTS.replace(
            '@id("app.larger")',
            f'@id("app.large")\nfn large(n: i64) -> i64\n{body}\n@id("app.larger")',
        )
        self.build(source, "--export", "app.large", "--export", "app.gcd")
        self.raw = self.module.read_bytes()
        self.assertEqual(c.entries.frames(self.raw).count(2), 1)
        result = self.check()
        self.assertEqual(result.returncode, c.UNCERTIFIED, result.stderr[-500:])
        rows = json.loads(result.stdout)["exports"]
        found = {row["name"]: row.get("reason") for row in rows}
        reason = "`app.large` has a large frame and counts as 2 nested calls"
        self.assertEqual(sorted(found.values(), key=str), [None, reason])
        # Lean does not depend on this reading of the module.
        with mock.patch.object(c.entries, "frames", lambda raw: []):
            args = [self.module, self.receipt, None, None]
            names = ("module", "receipt", "source", "replay")
            args = Namespace(**dict(zip(names, args)), scratch=self.work)
            args.lean = Path(os.environ["LEAN"])
            with self.assertRaisesRegex(ValueError, self.OTHER.decode()):
                c.verify(args)

    def test_a_loop_cannot_claim_that_it_ends(self):
        self.module_of_exports("app.gcd")
        data = json.loads(self.receipt.read_text())
        with mock.patch.object(c.statements, "steady", lambda tree: True):
            plan = c.entries.plan(data, self.raw, c.exports(self.raw))
        self.assertEqual([row["ends"] for row in plan.rows], ["proved"])
        args = Namespace(lean=Path(os.environ["LEAN"]), scratch=self.work, replay=None)
        parts = [*c.PARTS, c.entries.PART, *c.statements.PARTS]
        with self.assertRaisesRegex(ValueError, "lean failed.*steady.*is false"):
            lean = c.Lean(args, self.work, parts)
            lean.prove(plan.chunk, c.statements.THEOREMS, plan.theorems)

    def test_prints_through_loop_exits_and_fallthrough(self):
        self.build((HERE.parent / "print/cases/exits.spx").read_text())
        [row] = self.accepted()
        self.assertEqual((row["function"], row["status"]), ("exits.main", "certified"))
        self.assertEqual(row["calls"], ["exits.find"])
        self.assertEqual((row["ends"], row["depth_limit"]), ("not claimed", "not reached"))
        self.assertIn("spx_print_literal_v1", row["host"])
        self.assertIn("spx_print_i64_v1", row["host"])

    def test_an_automatic_entry_inside_a_multiline_string(self):
        # The formatter adds an explicit id on build. Use the actual graph
        # of the unformatted module to exercise the automatic declaration.
        declaration = "fn main() -> i64\n{\n    let mut n = 1;\n    n = 3;\n    n\n}\n"
        source = "module m;\n\n" + declaration
        self.build(source)

        def cli(verb, name):
            return subprocess.run(
                [os.environ["SPX"], verb, name], cwd=self.work,
                check=True, capture_output=True,
            ).stdout

        graph = json.loads(cli("graph", "case.spx"))
        self.assertEqual(graph["entrypoint"], "auto:m.main")
        self.assertEqual(cli("run", "case.spx"), b"3\n")
        mine = self.work / "mine.spx"
        hidden = ('module m;\n\n fn main() -> i64 { let ignored = string_len_chars("\n'
                  + declaration + '"); 7 }\n')
        mine.write_text(hidden)
        self.assertEqual(cli("run", mine), b"7\n")
        self.rewrite(graph=graph, source=hidden)
        result = self.check("--source", mine)
        self.assertEqual(result.returncode, c.UNCERTIFIED, result.stderr[-500:])
        report = json.loads(result.stdout)
        self.assertEqual(report["source"]["compared"], "matches")
        self.assertIsNone(report["claim"])
        (row,) = report["exports"]
        self.assertEqual(row["status"], "uncertified")
        self.assertIn("another source text", row["reason"])

        # Keep the same module, graph and declaration. A closed literal
        # beside it cannot change the call, even if it mentions its name.
        adjacent = source + '\nfn unrelated() -> i64 { string_len_chars("\nfn main\n") }\n'
        mine.write_text(adjacent)
        self.rewrite(source=adjacent)
        (row,) = self.accepted("--source", mine)
        self.assertEqual(row["function"], "auto:m.main")
        self.assertEqual(row["status"], "certified")

    def test_a_user_print_outside_the_quoted_function(self):
        source = (HERE.parent / "print/cases/streams.spx").read_text()
        self.build(source)
        mine = self.work / "mine.spx"
        for extra, before in [
            ('@id("streams.custom")\nfn println(text: string) -> i64\n{\n    string_len_chars(text)\n}\n', False),
            ('@id("streams.custom")\nfn // split\n\tprintln(text: string) -> i64 { string_len_chars(text) }\n', True),
        ]:
            changed = (source.replace('@id("streams.main")', extra + '@id("streams.main")')
                       if before else source + "\n" + extra)
            self.rewrite(source=changed)
            mine.write_text(changed)
            result = self.check("--source", mine)
            self.assertEqual(result.returncode, c.UNCERTIFIED, result.stderr[-500:])
            report = json.loads(result.stdout)
            self.assertEqual(report["source"]["compared"], "matches")
            self.assertIsNone(report["claim"])
            (row,) = report["exports"]
            self.assertEqual(row["status"], "uncertified")
            self.assertIn("another source text", row["reason"])

    def test_a_changed_printed_integer_with_a_fresh_digest(self):
        self.build((HERE.parent / "print/cases/streams.spx").read_text())
        self.raw = self.module.read_bytes()
        # Change the i64.const 12 stored for string_from_i64 to 13.
        self.changed(b"\x42\x0c\x21", b"\x42\x0d\x21")
        self.refused(self.OTHER)

    def test_prints_beside_a_function_outside_the_profile(self):
        self.build(PRINTS)
        self.raw = self.module.read_bytes()
        [row] = self.accepted()
        self.assertEqual((row["ends"], row["calls"]), ("not claimed", ["app.steps"]))
        self.assertIn("spx_print_literal_v1", row["host"])
        # The text "two" becomes "twp".
        self.changed(b"\x42" + number(b"two\n"), b"\x42" + number(b"twp\n"))
        self.refused(self.OTHER)

    @unittest.skipUnless("LEANCHECKER" in os.environ, "needs LEANCHECKER")
    def test_the_proof_is_replayed(self):
        self.build(PRINTS)
        self.accepted("--replay", os.environ["LEANCHECKER"])


class Shipped(unittest.TestCase):
    def test_an_empty_module_cannot_succeed_without_a_proof(self):
        raw = b"\0asm\1\0\0\0"
        data = dict(
            schema=c.SCHEMA, module=dict(bytes=len(raw), sha256=c.r.sha(raw)),
            exports=[], source="module empty;\n", graph=dict(nodes=[]),
        )
        with self.assertRaisesRegex(ValueError, "receipt fields"):
            c.receipt(json.dumps(data), raw)

    def test_an_extra_axiom_stops_the_report(self):
        line = b"'StackCase0.printed' depends on axioms: [propext, sorryAx]\n"
        with self.assertRaisesRegex(ValueError, "unapproved axiom"):
            c.codec.declarations(line)

    def test_the_compiler_has_the_files_of_this_checker(self):
        """`semaprax certificate export-checker` writes all that a check loads."""
        proofs = HERE.parents[1]
        parts = [
            *c.PARTS, c.entries.PART, *c.statements.PARTS, *c.floating.PARTS, *c.copy_export.PARTS,
            *c.read_only.PARTS,
        ]
        loaded = [getattr(m, "__file__", None) for m in sys.modules.values()]
        paths = [Path(name).resolve() for name in [*parts, *filter(None, loaded)]]
        needed = {
            str(path.relative_to(proofs))
            for path in paths
            if path.is_relative_to(proofs) and path != Path(__file__).resolve()
        }
        table = proofs.parent / "src/cli/certificate/checker.rs"
        shipped = re.findall(r'^    "(kernel.*|wasm.*)"$', table.read_text(), re.M)
        self.assertEqual(shipped, sorted(needed))


def number(text):
    """The signed LEB128 of the word that holds the bytes of `text`."""
    value, found = int.from_bytes(text, "little"), []
    while value > 63:
        found.append(value & 127 | 128)
        value >>= 7
    return bytes([*found, value])


if __name__ == "__main__":
    unittest.main()
