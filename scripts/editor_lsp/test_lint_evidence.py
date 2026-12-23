"""Lint evidence, failure isolation and editor coordinate regressions."""

from copy import deepcopy
import os
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

from lint_support import lint_evidence as lint
from positions import Index, MAX_SOURCE
from projection import digest, publish
from wire import compact

SOURCE = 'module lint;\r\n@id("app.😀") fn main() -> i64 { 42; 42; 0 }\r\n'.encode()


def report():
    return dict(
        schema="semaprax.lint-review.v1",
        source=digest(SOURCE),
        revision=digest(b"graph"),
        authority="none",
        complete=True,
        compiler_warnings=0,
        total=2,
        functions=[dict(id="app.😀", persistent=True, skipped=None)],
        counts={"SPX-LINT001": 2},
        findings=[
            dict(
                code="SPX-LINT001",
                function="app.😀",
                subject=digest(b"42"),
                start=start,
                end=start + 2,
                line=2,
            )
            for start in [SOURCE.index(b"42"), SOURCE.rindex(b"42")]
        ],
    )


class Evidence(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory(dir=os.environ.get("TMPDIR"))
        self.addCleanup(temp.cleanup)
        self.scratch = Path(temp.name)
        self.compiler = Path(__file__).resolve()

    def check(self, source=SOURCE):
        result = lint.analyze(self.compiler, self.scratch, source)
        self.assertEqual(list(self.scratch.iterdir()), [])
        return result

    def unavailable(self, source=SOURCE):
        review, rows = self.check(source)
        self.assertIsNone(review)
        self.assertEqual(len(rows), 1)
        self.assertEqual(rows[0]["code"], "SPX-LINT-UNAVAILABLE")
        self.assertEqual(rows[0]["severity"], "warning")
        self.assertIsNone(rows[0]["location"])
        self.assertNotIn(str(self.scratch), str(rows))

    def test_exact_snapshot_and_editor_positions(self):
        def invoke(cmd, stdin, work, limit):
            self.assertEqual(
                cmd,
                [
                    str(self.compiler),
                    "check",
                    "probe.spx",
                    "--lint",
                    "--review",
                    "--json",
                ],
            )
            self.assertEqual((stdin, work.parent, limit), (b"", self.scratch, 1 << 20))
            self.assertEqual((work / "probe.spx").read_bytes(), SOURCE)
            return 0, compact(report()) + b"\n"

        with patch.object(lint._resident, "invoke", side_effect=invoke):
            doc, rows = self.check()
        self.assertEqual(doc, report())
        self.assertEqual(len(rows), 2)
        for encoding, codec, width in [
            ("utf-16", "utf-16-le", 2),
            ("utf-8", "utf-8", 1),
        ]:
            diagnostics = publish("untitled:lint", 17, SOURCE, rows, encoding)[
                "params"
            ]["diagnostics"]
            for d, f in zip(diagnostics, doc["findings"], strict=True):
                self.assertEqual(d["severity"], 2)
                self.assertEqual(d["data"]["source"], digest(SOURCE))
                self.assertEqual(d["data"]["version"], 17)
                for key in ("start", "end"):
                    prefix = SOURCE[SOURCE.index(b"\n") + 1 : f[key]].decode()
                    self.assertEqual(
                        d["range"][key],
                        dict(line=1, character=len(prefix.encode(codec)) // width),
                    )

    def test_rejects_bad_evidence_without_publishing_partial_findings(self):
        valid = report()
        for path, value in [
            (("source",), digest(b"stale")),
            (("revision",), "bad"),
            (("authority",), "edit"),
            (("schema",), "other"),
            (("extra",), True),
            (("total",), 1),
            (("compiler_warnings",), False),
            (("counts",), {"SPX-LINT001": 2.0}),
            (("complete",), 1),
            (("functions",), valid["functions"] * 2),
            (("functions", 0, "skipped"), "unsupported_body"),
            (("functions", 0, "persistent"), False),
            (("findings",), valid["findings"][::-1]),
            (("findings",), valid["findings"][:1] * 2),
            (("findings", 1, "code"), "SPX-LINT014"),
            (("findings", 1, "subject"), digest(b"43")),
            (("findings", 1, "function"), "not-present"),
            (("findings", 0, "line"), 1),
            (("findings", 0, "start"), True),
            (("findings", 0, "start"), SOURCE.index("😀".encode()) + 1),
            (("findings", 1, "end"), SOURCE.rindex(b"\n")),
            (("findings", 1, "end"), len(SOURCE) + 1),
        ]:
            with self.subTest(path=path, value=value):
                changed = deepcopy(valid)
                current = changed
                for field in path[:-1]:
                    current = current[field]
                current[path[-1]] = value
                with patch.object(
                    lint._resident, "invoke", return_value=(0, compact(changed) + b"\n")
                ):
                    self.unavailable()

    def test_transport_and_scratch_failures(self):
        raw = compact(report()) + b"\n"
        for reply in [
            (1, raw),
            (0, raw[:-1]),
            (0, raw + b"\n"),
            (0, b'{"total":2,' + raw[1:]),
            (0, b" " * (1 << 20) + raw),
            (0, b"\xff\n"),
        ]:
            with patch.object(lint._resident, "invoke", return_value=reply):
                self.unavailable()

        def tamper(cmd, stdin, work, limit):
            (work / "probe.spx").write_bytes(b"changed")
            return 0, raw

        for failure in (
            tamper,
            subprocess.TimeoutExpired("lint", 1),
            OSError(str(self.scratch)),
        ):
            with patch.object(lint._resident, "invoke", side_effect=failure):
                self.unavailable()
        with patch.object(lint._resident, "invoke") as invoke:
            self.unavailable(b"x" * (MAX_SOURCE + 1))
            self.unavailable(b"\xff")
            invoke.assert_not_called()

    @unittest.skipUnless(os.environ.get("SPX"), "SPX compiler path not set")
    def test_live_repeated_copy_names_the_text(self):
        self.compiler = Path(os.environ["SPX"]).resolve()
        source = b"""module lint;
@id("find") fn find(view: borrow str) -> i64
    ensures result >= 0
{ let mut at = 0; while at < 3 { at = string_find(view, "a", at) + 1; } at }
@id("app.main") fn main() -> i64 { 0 }
"""
        doc, rows = self.check(source)
        self.assertIsNotNone(doc, rows)
        # Usage analysis skips a function with a view parameter.
        self.assertEqual(
            [r["code"] for r in rows], ["SPX-LINT011", "SPX-LINT-INCOMPLETE"]
        )
        self.assertEqual(doc["findings"][0]["subject"], "view")

    @unittest.skipUnless(os.environ.get("SPX"), "SPX compiler path not set")
    def test_live_unread_values_name_the_local_or_the_call(self):
        self.compiler = Path(os.environ["SPX"]).resolve()
        source = b"""module lint;
@id("valid") fn valid(n: i64) -> bool ensures result == (n > 0) { n > 0 }
@id("app.main") fn main() -> i64 { let ok = valid(1); valid(2); 0 }
"""
        doc, rows = self.check(source)
        self.assertIsNotNone(doc, rows)
        self.assertEqual([r["code"] for r in rows], ["SPX-LINT014"] * 2)
        self.assertEqual([f["subject"] for f in doc["findings"]], ["ok", "valid"])

    @unittest.skipUnless(os.environ.get("SPX"), "SPX compiler path not set")
    def test_live_logic_rules_name_the_kind_of_finding(self):
        self.compiler = Path(os.environ["SPX"]).resolve()
        source = b"""module lint;
permit { fs.read }
@id("f") fn f(n: i64) -> i64
    ensures n > 0
{ let x = match n { 1 => 1, 1 => 2, _ => 3, }; if n > 1 && n < 0 { x } else { f(n) } }
@id("g") fn g(n: i64) -> i64 uses { fs.read }
    requires n > 0
{ if n > 1 { n } else { n } }
@id("h") fn h(n: i64) -> i64 uses { fs.read } { g(0) }
@id("app.main") fn main() -> i64 { 0 }
"""
        doc, rows = self.check(source)
        self.assertIsNotNone(doc, rows)
        found = {f["code"]: f["subject"] for f in doc["findings"]}
        self.assertEqual(
            found,
            {
                "SPX-LINT015": "arm",
                "SPX-LINT016": "false",
                "SPX-LINT017": "ensures",
                "SPX-LINT018": "recursion",
                "SPX-LINT019": "fs.read",
                "SPX-LINT020": "g",
                "SPX-LINT021": "branches",
            },
        )

    @unittest.skipUnless(os.environ.get("SPX"), "SPX compiler path not set")
    def test_live_all_rules_and_incomplete_coverage(self):
        self.compiler = Path(os.environ["SPX"]).resolve()
        source = """module lint;
@id("bare") fn bare() -> i64 { 1 }
@id("lower") fn lower(spec: i64, dead: i64) -> i64
    requires spec >= 0
{ let mut stuck = 1; stuck }
@id("app.😀") fn main() -> i64
    ensures (true)
{ let _hint = 8; let unused = 0; 42; _hint }
""".replace("\n", "\r\n").encode()
        doc, rows = self.check(source)
        self.assertIsNotNone(doc, rows)
        self.assertTrue(doc["complete"])
        self.assertEqual(
            sorted(r["code"] for r in rows), [f"SPX-LINT00{i}" for i in range(1, 10)]
        )
        index = Index(source)
        for row, f in zip(rows, doc["findings"], strict=True):
            self.assertEqual(row["code"], f["code"])
            self.assertTrue(row["message"])
            self.assertEqual(
                index.range(**row["location"]), index.range(f["start"], f["end"])
            )
        for text in [
            b"module lint; fn main() -> i64 { 0 }\n",
            b'module lint; @id("app.main") fn main() -> i64 { let offset = 2; let callback = fn(value:i64)->i64 { value + offset }; callback(40) }\n',
        ]:
            partial, warnings = self.check(text)
            self.assertIsNotNone(partial, warnings)
            self.assertFalse(partial["complete"])
            self.assertEqual(warnings[-1]["code"], "SPX-LINT-INCOMPLETE")
            self.assertIsNone(warnings[-1]["location"])
        self.unavailable(b'module lint; @id("app.main") fn main() -> i64 { missing }\n')
