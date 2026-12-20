"""One checked compiler invocation for independent candidate graphs."""

import importlib.util
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

import batch
import body_replay
import edit_packet
import graph_batch as gb
import preview_session
import regression
import review

SPX = os.environ.get("SPX")
Z3 = importlib.util.find_spec("z3") is not None
BASE = b'module demo;\n@id("app.main") fn main() -> i64 ensures result == 0 { 0 }\n'
GOOD = BASE.replace(b"{ 0 }", b"{ 0 + 0 }")
BAD = BASE.replace(b"{ 0 }", b"{ 1 }")


class Protocol(unittest.TestCase):
    def setUp(self):
        self.sources = (b"a", "π".encode())
        self.request = gb.request(self.sources)
        self.items = [
            dict(
                index=i,
                source=review.digest(s),
                graph=review.encode({"nodes": [], "revision": str(i)}).decode(),
            )
            for i, s in enumerate(self.sources)
        ]
        self.doc = dict(
            schema=gb.SCHEMA, request=review.digest(self.request), items=self.items
        )

    def decode(self, doc):
        return gb.decode(review.encode(doc), self.request, self.sources)

    def test_exact_order_bindings_and_shape(self):
        self.assertEqual(
            self.decode(self.doc)[self.sources[1]], self.items[1]["graph"].encode()
        )
        for doc in (
            dict(self.doc, schema="wrong"),
            dict(self.doc, extra=0),
            dict(self.doc, request=review.digest(self.request[:-1])),
            dict(self.doc, items=self.items[:1]),
            dict(self.doc, items=self.items[::-1]),
        ):
            with self.assertRaises(ValueError):
                self.decode(doc)
        for override in (
            dict(source=self.items[1]["source"]),
            dict(index=False),
            dict(index=1),
            dict(other=0),
            dict(graph="{}"),
            dict(graph="{}\n\n"),
            dict(graph='{"nodes":[],"nodes":[]}\n'),
        ):
            with self.assertRaises(ValueError):
                self.decode(
                    dict(
                        self.doc, items=[dict(self.items[0], **override), self.items[1]]
                    )
                )

    def test_noncanonical_or_oversized(self):
        wire = review.encode(self.doc)
        for malformed in (
            wire + b"\n",
            wire[:-1],
            b'{"schema":"bad",' + wire[1:],
            wire + b"null",
        ):
            with self.assertRaises(ValueError):
                gb.decode(malformed, self.request, self.sources)
        for values in (
            [],
            [b""] * 17,
            [b"\xff"],
            [None],
            [b"a" * (review.MAX_SOURCE + 1)],
        ):
            with self.assertRaises(ValueError):
                gb.request(values)
        with (
            patch.object(gb, "MAX_RESPONSE", len(wire) - 1),
            self.assertRaises(ValueError),
        ):
            self.decode(self.doc)
        with patch.object(review, "MAX_GRAPH", 1), self.assertRaises(ValueError):
            self.decode(self.doc)
        for cap in ("MAX_REQUEST", "MAX_INPUT"):
            with patch.object(gb, cap, 1), self.assertRaises(ValueError):
                gb.request(self.sources)

    def test_compiler_pin_and_drift(self):
        with tempfile.TemporaryDirectory() as d:
            compiler = Path(d) / "compiler"
            compiler.write_bytes(b"first")
            binary = regression.file_digest(compiler)

            def execute(*args, stdout, **kw):
                stdout.write(review.encode(self.doc))
                return subprocess.CompletedProcess(args, 0)

            with patch.object(gb.subprocess, "run", side_effect=execute) as run:
                with self.assertRaisesRegex(ValueError, "compiler drift"):
                    gb.CompiledGraphs(compiler, self.sources, "wrong")
                run.assert_not_called()
                snapshots = gb.CompiledGraphs(compiler, self.sources, binary)
                self.assertEqual(
                    snapshots.take(compiler, binary, b"a"),
                    (self.items[0]["graph"].encode(), binary),
                )
                for path, digest, source in (
                    (compiler, "x", b"a"),
                    (compiler, binary, b"x"),
                    (Path(d) / "other", binary, b"a"),
                ):
                    with self.assertRaises(ValueError):
                        snapshots.take(path, digest, source)

            def drift(*a, **kw):
                compiler.write_bytes(b"changed")
                return execute(*a, **kw)

            with (
                patch.object(gb.subprocess, "run", side_effect=drift),
                self.assertRaisesRegex(ValueError, "compiler changed"),
            ):
                gb.CompiledGraphs(compiler, self.sources, binary)


@unittest.skipUnless(SPX and Z3, "requires SPX and the body solver")
class Live(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name).resolve()
        self.addCleanup(setattr, tempfile, "tempdir", tempfile.tempdir)
        tempfile.tempdir = str(self.root)
        self.compiler = Path(SPX)
        self.before = self.root / "before.spx"
        self.before.write_bytes(BASE)

    def test_equal_graphs_and_reports(self):
        binary = regression.file_digest(self.compiler)
        candidates = [GOOD, BAD, BASE + "// π\n".encode()]
        graphs = gb.CompiledGraphs(self.compiler, candidates, binary)
        for candidate in candidates:
            self.assertEqual(
                graphs.take(self.compiler, binary, candidate),
                review.compile_snapshot(self.compiler, candidate, binary),
            )
        paths = []
        for i, source in enumerate([BASE, *candidates, BAD, GOOD]):
            path = self.root / f"{i}.spx"
            path.write_bytes(source)
            paths.append(path)
        args = [self.compiler, self.before, paths, self.root]
        normal = batch.run(*args)
        with (
            patch.object(body_replay, "replay", wraps=body_replay.replay) as replay,
            patch.object(gb, "invoke", wraps=gb.invoke) as compiled,
        ):
            fast = batch.run(*args, graph_batch=True)
        self.assertEqual((compiled.call_count, replay.call_count), (1, 2))
        self.assertEqual(fast, normal)
        receipt = self.root / "receipt"
        receipt.write_bytes(fast[1])
        with patch.object(gb, "invoke", side_effect=AssertionError):
            self.assertEqual(batch.run(*args, verify=receipt, graph_batch=True), normal)
        cmd = [
            sys.executable,
            "-I",
            "-B",
            batch.__file__,
            "--compiler",
            SPX,
            "--scratch",
            self.root,
            "--before",
            self.before,
            "--graph-batch",
        ]
        for path in paths:
            cmd.extend(["--after", path])
        result = subprocess.run(cmd, capture_output=True, timeout=150)
        self.assertEqual((result.returncode, result.stdout), normal, result.stderr)

    def test_no_partial_results_or_fallback(self):
        s = preview_session.Session(
            self.compiler, self.before, "body", self.root, incremental=True
        )
        before = dict(s.stats)

        def run(*candidates):
            return s.preview_batch(
                [
                    (edit_packet.pack(BASE, value), i)
                    for i, value in enumerate(candidates)
                ],
                graph_batch=True,
            )

        with patch.object(review, "compile_snapshot", side_effect=AssertionError):
            with self.assertRaises(ValueError):
                run(GOOD, b"invalid")
            with (
                patch.object(gb, "invoke", return_value=b"{}\n"),
                self.assertRaises(ValueError),
            ):
                run(GOOD, BAD)
            self.assertEqual((dict(s.stats), s.version), (before, -1))
            with patch.object(gb, "invoke", side_effect=AssertionError):
                replies = run(BASE, BASE)
                self.assertEqual([code for code, _ in replies], [0, 0])
        self.assertEqual(self.before.read_bytes(), BASE)

    def test_encoded_aggregate_limit_discards_all_results(self):
        # Size the fixture by its ordinary output. The inner graph fits
        # comfortably alone, while 16 copies cannot fit the aggregate.
        source = (
            "module many;\n"
            + "".join(
                f'@id("many.f{i}") fn f{i}() -> i64 ensures result == 0 {{ 0 }}\n'
                for i in range(1024)
            )
            + '@id("app.main") fn main() -> i64 { 0 }\n'
        )
        raw = source.encode()
        single, _ = review.compile_snapshot(self.compiler, raw)
        self.assertGreater(len(single) * 16, gb.MAX_RESPONSE)
        out = subprocess.run(
            [self.compiler, "graph", "--batch-json"],
            input=gb.request([raw] * 16),
            capture_output=True,
            timeout=90,
            cwd=self.root,
        )
        self.assertEqual((out.returncode, out.stdout), (2, b""))
        self.assertIn(b"response exceeds", out.stderr)
