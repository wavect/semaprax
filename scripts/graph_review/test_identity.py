"""Compiler identity must be checked before invoking a session compiler."""

import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import hashlib
import importlib.util
import os
import runpy
import shlex

import edit_packet
import preview_edit
import preview_session
import regression
import review


class CompilerIdentityTests(unittest.TestCase):
    def test_mismatch_refuses_before_subprocess(self):
        with tempfile.TemporaryDirectory() as work:
            compiler = Path(work) / "compiler"
            compiler.write_bytes(b"new compiler")
            with patch.object(review.subprocess, "run") as run:
                with self.assertRaisesRegex(ValueError, "compiler drift"):
                    review.compile_snapshot(
                        compiler, b"source", regression.file_digest(Path(__file__))
                    )
                run.assert_not_called()

    def test_mutation_during_subprocess_refuses(self):
        with tempfile.TemporaryDirectory() as work:
            compiler = Path(work) / "compiler"
            compiler.write_bytes(b"compiler")
            expected = regression.file_digest(compiler)

            def mutate(*args, **kwargs):
                compiler.write_bytes(b"modified compiler")
                return type("Result", (), {"returncode": 0})()

            with patch.object(review.subprocess, "run", side_effect=mutate):
                with self.assertRaisesRegex(ValueError, "compiler changed"):
                    review.compile_snapshot(compiler, b"source", expected)


SPX = os.environ.get("SPX")
Z3 = importlib.util.find_spec("z3") is not None
VERA = Path(__file__).resolve().parents[2] / "benchmarks/cross-language-v1/vera"


@unittest.skipUnless(SPX and Z3, "set SPX and install z3-solver")
class IncrementalIdentityTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name).resolve()
        self.addCleanup(setattr, tempfile, "tempdir", tempfile.tempdir)
        tempfile.tempdir = str(self.root)
        self.old = runpy.run_path(str(VERA / "measure.py"))["fixtures"]("semaprax")[
            "identity"
        ]
        self.new = self.old.replace(b"    x\n", b"    x + 0\n")
        self.before = self.root / "saved.spx"
        self.before.write_bytes(self.old)

    def session(self, compiler):
        return preview_session.Session(
            compiler, self.before, "body", self.root, incremental=True
        )

    def wrapper(self):
        compiler = self.root / "compiler"
        compiler.write_text(
            "#!/bin/sh\nexec " + shlex.quote(str(Path(SPX).resolve())) + ' "$@"\n'
        )
        compiler.chmod(0o755)
        return compiler

    def test_live_compiler_hash_count(self):
        compiler = Path(SPX).resolve()
        session = self.session(compiler)
        real_hash = hashlib.file_digest
        count = []

        def observe(stream, *args, **kwargs):
            if Path(stream.name).resolve() == compiler:
                count.append(1)
            return real_hash(stream, *args, **kwargs)

        with patch.object(hashlib, "file_digest", side_effect=observe):
            session.preview(edit_packet.pack(self.old, self.new), 0)
        self.assertEqual(len(count), 2)

    def test_replacement_before_request_refuses_without_publication(self):
        compiler = self.wrapper()
        session = self.session(compiler)
        stats, version = dict(session.stats), session.version
        replacement = self.root / "replacement"
        replacement.write_text("#!/bin/sh\nexit 1\n")
        replacement.chmod(0o755)
        replacement.replace(compiler)
        with self.assertRaisesRegex(ValueError, "compiler drift"):
            session.preview(edit_packet.pack(self.old, self.new), 0)
        self.assertEqual((dict(session.stats), session.version), (stats, version))

    def test_mutation_after_graph_refuses_without_publication(self):
        compiler = self.wrapper()
        session = self.session(compiler)
        stats, version = dict(session.stats), session.version
        import body_proof

        real_prove = body_proof.prove
        changed = []

        def mutate(node):
            if not changed:
                with compiler.open("a") as stream:
                    stream.write("# changed during proof\n")
                changed.append(True)
            return real_prove(node)

        with patch.object(body_proof, "prove", side_effect=mutate):
            with self.assertRaisesRegex(ValueError, "input or tool drift"):
                session.preview(edit_packet.pack(self.old, self.new), 0)
        self.assertTrue(changed)
        self.assertEqual((dict(session.stats), session.version), (stats, version))

    def test_prior_receipt_uses_independent_cold_generation(self):
        compiler = Path(SPX).resolve()
        session = self.session(compiler)
        candidate = self.root / "candidate.spx"
        candidate.write_bytes(self.new)
        prior = review.encode(
            preview_edit.generate(compiler, self.before, candidate, "body")
        )
        stats = dict(session.stats)
        with patch.object(
            preview_edit, "generate", wraps=preview_edit.generate
        ) as cold:
            session.preview(edit_packet.pack(self.old, self.new), 0, prior=prior)
        cold.assert_called_once()
        self.assertEqual(dict(session.stats), stats)


if __name__ == "__main__":
    unittest.main()
