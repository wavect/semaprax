"""Lint action selection, exact preview replay and opt-in real compiler checks."""

import copy
import os
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import actions
from lint_support import lint_evidence, lint_fixes
from positions import Index
import projection
from wire import compact

URI = "untitled:input.spx"
SOURCE = 'module demo;\r\n@id("app.main") fn main() -> i64 {\r\n    let _hint = 8;\r\n    _hint + _hint\r\n}\r\n'.encode()
RENAMED = SOURCE.replace(b"_hint", b"hint")


def inputs(source, encoding, highlights):
    rows = []
    for code, a, b in highlights:
        rows.append(
            dict(
                code=code,
                severity="warning",
                location=dict(start=a, end=b),
                help=None,
                message="checked warning",
            )
        )
    pub = projection.publish(URI, 1, source, rows, encoding)
    for row in pub["params"]["diagnostics"]:
        row["data"]["lintEpoch"] = 1
    request = dict(
        textDocument=dict(uri=URI, version=1),
        range=Index(source, encoding).range(0, len(source)),
        context=dict(
            diagnostics=copy.deepcopy(pub["params"]["diagnostics"]), only=["quickfix"]
        ),
    )
    return pub, request


def rename_plan():
    edits = [
        dict(
            code="SPX-LINT002",
            line=1 + SOURCE.count(b"\n", 0, i),
            start=i,
            end=i + 1,
            replacement="",
        )
        for i, v in enumerate(SOURCE)
        if v == ord("_")
    ]
    return dict(
        schema="semaprax.lint-rename.v1",
        revision=projection.digest(b"old"),
        source=projection.digest(SOURCE),
        status="ready",
        edits=edits,
        candidate=dict(
            source=projection.digest(RENAMED),
            revision=projection.digest(b"new"),
            remaining=0,
        ),
    )


class LintFixes(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.compiler = self.root / "compiler"
        self.compiler.write_text("fixture")
        a = SOURCE.index(b"_hint +")
        self.pub, self.request = inputs(SOURCE, "utf-16", [("SPX-LINT002", a, a + 5)])

    def offer(self, request):
        return lint_fixes.offer(
            self.compiler, self.root, SOURCE, "utf-16", self.pub, request
        )

    def test_exact_echo_before_spawn(self):
        mutations = [
            lambda p: p["textDocument"].update(version=True),
            lambda p: p["context"].update(only=["source.fixAll"]),
            lambda p: p["context"].update(diagnostics=[]),
            lambda p: p["context"]["diagnostics"].append(
                p["context"]["diagnostics"][0]
            ),
            lambda p: p.update(range=Index(SOURCE).range(0, 1)),
            lambda p: p["context"]["diagnostics"][0].update(message="changed"),
            lambda p: p["context"]["diagnostics"][0]["data"].update(version=True),
            lambda p: p["context"]["diagnostics"][0]["data"].update(source="stale"),
            lambda p: p["context"]["diagnostics"][0]["data"].update(lintEpoch=True),
            lambda p: p["context"]["diagnostics"][0]["data"].update(lintEpoch=2),
        ]
        with patch.object(actions._resident, "invoke") as invoke:
            for mutate in mutations:
                request = copy.deepcopy(self.request)
                mutate(request)
                self.assertEqual(self.offer(request), [])
            invoke.assert_not_called()

    def test_malformed_plans_and_wrong_previews_fail_closed(self):
        def run(plan, preview):
            with patch.object(
                actions._resident,
                "invoke",
                side_effect=[(0, compact(plan) + b"\n"), (0, preview)],
            ):
                return self.offer(self.request)

        self.assertEqual(len(run(rename_plan(), RENAMED)), 1)
        self.assertEqual(run(rename_plan(), RENAMED + b" "), [])
        for mutate in (
            lambda p: p.update(source=projection.digest(b"stale")),
            lambda p: p.update(status="manual"),
            lambda p: p["edits"].pop(),
            lambda p: p["edits"].reverse(),
            lambda p: p["edits"][0].update(start=True),
            lambda p: p["edits"][0].update(replacement="other"),
            lambda p: p["edits"][1].update(end=len(SOURCE) + 1),
            lambda p: p["edits"][1].update(code="SPX-LINT003"),
            lambda p: p["candidate"].update(remaining=False),
            lambda p: p["candidate"].update(source=projection.digest(b"changed")),
        ):
            plan = rename_plan()
            mutate(plan)
            self.assertEqual(run(plan, RENAMED), [])
        self.assertEqual(list(self.root.iterdir()), [self.compiler])

    def check_live(self, source, highlights, expected, encoding):
        evidence, rows = lint_evidence.analyze(
            Path(os.environ["SPX"]), self.root, source
        )
        self.assertIsNotNone(evidence, rows)
        pub = projection.publish(URI, 1, source, rows, encoding)
        selected = []
        for row in pub["params"]["diagnostics"]:
            row["data"]["lintEpoch"] = 1
            if (
                row["data"]["span"]
                and (row["code"], *row["data"]["span"]) in highlights
            ):
                selected.append(copy.deepcopy(row))
        self.assertEqual(len(selected), len(highlights), pub)
        request = dict(
            textDocument=dict(uri=URI, version=1),
            range=Index(source, encoding).range(0, len(source)),
            context=dict(diagnostics=selected),
        )

        def run():
            return lint_fixes.offer(
                Path(os.environ["SPX"]), self.root, source, encoding, pub, request
            )

        output = run()
        if expected is None:
            self.assertEqual(output, [])
            return
        self.assertEqual(len(output), 1)
        action = output[0]
        self.assertEqual(action["kind"], "quickfix")
        self.assertNotIn("command", action)
        (change,) = action["edit"]["documentChanges"]
        self.assertEqual(change["textDocument"], request["textDocument"])
        index = Index(source, encoding)
        candidate = source
        for edit in reversed(change["edits"]):
            a = index.offset(edit["range"]["start"])
            b = index.offset(edit["range"]["end"])
            candidate = candidate[:a] + edit["newText"].encode() + candidate[b:]
        self.assertEqual(candidate, expected)
        if len(highlights) > 1:
            request["context"]["diagnostics"].pop()
            self.assertEqual(run(), [])
        self.assertEqual(list(self.root.iterdir()), [self.compiler])

    @unittest.skipUnless(os.environ.get("SPX"), "requires local compiler")
    def test_live_batch_and_rename(self):
        source = ("// 🐝 café\r\n" + SOURCE.decode()).encode()
        batch = source.replace(
            b"    let _hint = 8;", b"    1 + 2;\r\n    let orphan = 4;"
        ).replace(b"_hint + _hint", b"1")
        for encoding in ("utf-8", "utf-16"):
            a = source.index(b"_hint +")
            self.check_live(
                source,
                [("SPX-LINT002", a, a + 5)],
                source.replace(b"_hint", b"hint"),
                encoding,
            )
            a, b = batch.index(b"1 + 2"), batch.index(b"orphan")
            self.check_live(
                batch,
                [("SPX-LINT001", a, a + 5), ("SPX-LINT003", b, b + 6)],
                batch.replace(b"    1 + 2;\r\n", b"").replace(b"orphan", b"_orphan"),
                encoding,
            )

    @unittest.skipUnless(os.environ.get("SPX"), "requires local compiler")
    def test_live_collision_and_shared_line_stay_manual(self):
        source = SOURCE.replace(b"let _hint", b"let hint = 3; let _hint").replace(
            b"+ _hint", b"+ hint"
        )
        a = source.index(b"_hint +")
        self.check_live(source, [("SPX-LINT002", a, a + 5)], None, "utf-16")
        source = SOURCE.replace(b"let _hint = 8;", b"42; // keep").replace(
            b"_hint + _hint", b"0"
        )
        a = source.index(b"42")
        self.check_live(source, [("SPX-LINT001", a, a + 2)], None, "utf-16")
