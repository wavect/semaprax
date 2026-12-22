"""Frozen package handoff, hostile inputs and optional checked diamond replay."""

import io
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

import handoff
import handoff_fixture
import review
from test_review import fake_lock, lock_payload

SPX = os.getenv("SPX")
HELPER = os.getenv("SPX_SUBJECT_HELPER")


def graph():
    return dict(
        declared=[dict(name="app", range="=1"), dict(name="z", range="^1")],
        subjects=[
            dict(
                name=name,
                version="1",
                subject_digest=review.digest(name.encode()),
                dependencies=[dict(package=d, range="^1") for d in dependencies],
            )
            for name, dependencies in [
                ("z", ()),
                ("b", ("z",)),
                ("app", ("b", "a")),
                ("a", ("z",)),
            ]
        ],
    )


class Closure(unittest.TestCase):
    def test_multiple_roots_and_diamond(self):
        rows = handoff.ordered(graph())
        self.assertEqual([x["name"] for x in rows], ["z", "a", "b", "app"])
        self.assertEqual([x["direct"] for x in rows], ["^1", None, None, "=1"])
        self.assertEqual(
            rows[0]["paths"], [["app", "a", "z"], ["app", "b", "z"], ["z"]]
        )
        shuffled = graph()
        shuffled["declared"].reverse()
        shuffled["subjects"].reverse()
        self.assertEqual(rows, handoff.ordered(shuffled))

    def test_no_partial_closure(self):
        g = graph()
        g["declared"].append(dict(name="absent", range="^1"))
        with self.assertRaisesRegex(ValueError, "direct dependency"):
            handoff.ordered(g)
        g = graph()
        g["subjects"].pop()
        with self.assertRaisesRegex(ValueError, "dependency missing"):
            handoff.ordered(g)
        g = graph()
        g["subjects"][0]["dependencies"].append(dict(package="app", range="^1"))
        with self.assertRaisesRegex(ValueError, "cyclic"):
            handoff.ordered(g)
        g = graph()
        g["subjects"].append(dict(name="unused", dependencies=[]))
        with self.assertRaisesRegex(ValueError, "unreachable"):
            handoff.ordered(g)

    def test_lines_are_whole_and_bound_to_the_full_receipt(self):
        rows = handoff.ordered(graph())
        full = review.encode(dict(schema=handoff.SCHEMA, project=dict(subjects=rows)))
        lines = handoff.listing(full, 1024)
        self.assertEqual(lines, handoff.listing(full, len(lines)))
        self.assertTrue(lines.endswith(b"\n"))
        self.assertEqual(
            list(map(json.loads, lines.splitlines())),
            [[handoff.LINES, review.digest(full), 4]]
            + [
                [r["name"], r["version"], r["direct"], r["subject_digest"]]
                for r in rows
            ],
        )
        with self.assertRaisesRegex(ValueError, "budget"):
            handoff.listing(full, len(lines) - 1)


class Frozen(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.scratch = Path(temp.name).resolve()
        self.project = self.scratch / "source"
        self.project.mkdir()
        (self.project / "semaprax.toml").write_text(
            'schema = "semaprax.manifest.v1"\n[modules]\nsources = ["a.spx"]\n'
        )
        (self.project / "a.spx").write_text("held")
        payload = lock_payload()
        payload["source"]["files"] = [dict(path="a.spx")]
        payload["interface"] = dict(digest="sha256:example")
        self.raw = fake_lock(payload)
        self.lock = self.project / "semaprax.lock"
        self.lock.write_bytes(self.raw)
        self.compiler = self.scratch / "mock"
        self.compiler.write_bytes(b"binary")
        self.args = (self.compiler, self.project, self.scratch)

    def test_stale_lock_and_mutation_during_replay(self):
        self.lock.write_bytes(self.raw + b"\n")
        with patch.object(review, "compiler_lock", return_value=self.raw):
            with self.assertRaisesRegex(ValueError, "different project lock"):
                handoff.generate(*self.args)
        self.lock.write_bytes(self.raw)

        def mutate(*args):
            self.lock.write_bytes(b"changed")
            return self.raw

        with patch.object(review, "compiler_lock", side_effect=mutate):
            with self.assertRaisesRegex(ValueError, "project lock changed"):
                handoff.generate(*self.args)

    def test_missing_oversized_and_linked_lock(self):
        self.lock.unlink()
        with self.assertRaises(FileNotFoundError):
            handoff.generate(*self.args)
        self.lock.symlink_to(self.compiler)
        with self.assertRaisesRegex(ValueError, "symlink"):
            handoff.generate(*self.args)
        self.lock.unlink()
        self.lock.write_bytes(b"x" * (handoff.MAX_LOCK + 1))
        with self.assertRaisesRegex(ValueError, "oversized"):
            handoff.generate(*self.args)

    def test_opaque_receipts_and_caps_fail_without_output(self):
        saved = self.scratch / "saved"
        args = [
            "--compiler",
            str(self.compiler),
            "--project",
            str(self.project),
            "--scratch",
            str(self.scratch),
        ]
        with patch.object(review, "compiler_lock", return_value=self.raw):
            original = handoff.generate(*self.args)
            for raw in (
                original + b" ",
                b'{"project":"../../outside","project":true}',
                b"\xff",
            ):
                saved.write_bytes(raw)
                output = io.BytesIO()
                with (
                    patch.object(sys, "stdout", buffer=output),
                    patch.object(sys, "stderr", new=io.StringIO()) as err,
                ):
                    self.assertEqual(handoff.main([*args, "--verify", str(saved)]), 1)
                    self.assertEqual(output.getvalue(), b"")
                    self.assertIn("stale or different handoff", err.getvalue())
            for flags in ([], ["--full"]):
                output = io.BytesIO()
                with (
                    patch.object(sys, "stdout", buffer=output),
                    patch.object(sys, "stderr", new=io.StringIO()) as err,
                ):
                    self.assertEqual(
                        handoff.main([*args, *flags, "--max-bytes", "1"]), 1
                    )
                    self.assertEqual(output.getvalue(), b"")
                    self.assertIn("budget", err.getvalue())

    def test_binding_of_source_and_tool_beyond_lock(self):
        with patch.object(review, "compiler_lock", return_value=self.raw):
            first = handoff.generate(*self.args)
            self.compiler.write_bytes(b"new")
            second = handoff.generate(*self.args)
            self.assertNotEqual(first, second)
            (self.project / "a.spx").write_text("held\n")
            self.assertNotEqual(second, handoff.generate(*self.args))


@unittest.skipUnless(SPX and HELPER, "set SPX and SPX_SUBJECT_HELPER for real subjects")
class RealDiamond(unittest.TestCase):
    def cli(self, project, *flags, fail=False):
        result = subprocess.run(
            [
                sys.executable,
                "-I",
                "-B",
                handoff.__file__,
                "--project",
                project,
                "--scratch",
                project.parent,
                "--compiler",
                SPX,
                *flags,
            ],
            capture_output=True,
            timeout=200,
        )
        self.assertEqual(result.returncode, int(fail), result.stderr)
        if fail:
            self.assertEqual(result.stdout, b"")
            self.assertIn(b"stale or different handoff", result.stderr)
        else:
            self.assertEqual(result.stderr, b"")
        return result.stdout

    def test_relocation_and_same_version_replacement(self):
        with tempfile.TemporaryDirectory() as work:
            scratch = Path(work).resolve()
            original = scratch / "original"
            handoff_fixture.make_diamond(original, Path(SPX), Path(HELPER))

            def contents(project):
                return {
                    p.relative_to(project): p.read_bytes()
                    for p in project.rglob("*")
                    if p.is_file()
                }

            old = contents(original)
            full = self.cli(original, "--full")
            self.assertEqual(contents(original), old)
            self.assertNotIn(str(scratch).encode(), full)
            saved = scratch / "receipt.json"
            saved.write_bytes(full)
            original.rename(scratch / "relocated")
            relocated = scratch / "relocated"
            lines = self.cli(relocated, "--verify", saved)
            self.assertEqual(lines, handoff.listing(full, 1024))
            self.assertEqual(contents(relocated), old)
            rows = json.loads(full)["project"]["subjects"]
            self.assertEqual(
                [x["name"] for x in rows], ["acme.d", "acme.b", "acme.c", "acme.a"]
            )
            self.assertEqual(
                rows[0]["paths"],
                [["acme.a", "acme.b", "acme.d"], ["acme.a", "acme.c", "acme.d"]],
            )
            replacement = scratch / "new"
            handoff_fixture.make_diamond(replacement, Path(SPX), Path(HELPER), leaf=2)
            self.assertNotEqual(
                (replacement / "vendor/acme.d.json").read_bytes(),
                (relocated / "vendor/acme.d.json").read_bytes(),
            )
            # The replacement has a valid newly rendered lock. Only the old handoff must fail.
            self.cli(replacement, "--verify", saved, fail=True)
            print(f"handoff bytes full={len(full)} lines={len(lines)}")
