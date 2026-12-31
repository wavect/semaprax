"""Opt-in backend audit of concretely exercised contract cases."""

import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import backends  # noqa: E402
import exercise_backends  # noqa: E402

SPX = os.environ.get("SPX", "")
CLANG = os.environ.get("CLANG", "")
NODE = os.environ.get("NODE", "")
PY = os.environ.get("PY", "")
TMPDIR = os.environ.get("TMPDIR", "")
SOURCE = """module exercise;
@id("exercise.narrow") fn narrow(x:i64)->i64
    requires x == 123456789
    ensures result == x
{ x }
@id("exercise.flag") fn flag(x:bool)->bool ensures result == x { x }
@id("exercise.main") fn main()->i64 ensures result == 42 { 42 }
"""


class Decision(unittest.TestCase):
    def test_rank_replay_only_accepts_bounded_id_arguments(self):
        def replay(fields):
            row = dict(id="walk.left", induction=dict(fields=fields))
            return exercise_backends.proof_options(
                dict(engine="record_contracts", analysis=dict(functions=[row]))
            )

        self.assertEqual(
            replay(["walk.first", "walk.second"]),
            [
                "--record-rank",
                "walk.left",
                "walk.first",
                "--record-rank",
                "walk.left",
                "walk.second",
            ],
        )
        for bad in [["--solver"], ["a\x00b"], ["a"] * 9, [None], "abc"]:
            with self.assertRaises(ValueError):
                replay(bad)

    def test_build_refusal_has_safe_guidance(self):
        tool = Path(sys.executable)
        for lane in ["native", "wasm"]:
            with self.subTest(lane=lane), tempfile.TemporaryDirectory() as work:
                root = Path(work)
                private = b"/private/secret input\n"
                with patch.object(
                    backends.check,
                    "run_command",
                    return_value=(1, private, b"stderr" + private),
                ) as run:
                    refused = backends.execute_sample(lane, tool, tool, root)
                    run.assert_called_once()
                    self.assertEqual(refused["status"], "build_refused")
                    self.assertEqual(refused["stage"], "build")
                    self.assertEqual(refused["stdout"], backends.review.digest(private))
                    self.assertEqual(
                        refused["stderr"], backends.review.digest(b"stderr" + private)
                    )
                    self.assertNotIn("secret", json.dumps(refused))
                    self.assertIn(
                        "--clang /usr/bin/clang" if lane == "native" else "Core Wasm",
                        refused["hint"],
                    )
                    self.assertEqual(
                        refused["tool"],
                        "compiler_and_clang" if lane == "native" else "compiler",
                    )
                    self.assertEqual(
                        backends.execute_sample(lane, tool, root / "absent", root),
                        dict(status="tool_unavailable"),
                    )
                    run.assert_called_once()

    def test_equal_lanes_must_also_equal_expected(self):
        lanes = {
            name: {"status": "observed", "outcome": backends.scalar("7")}
            for name in backends.LANES
        }
        self.assertEqual(exercise_backends.decision(lanes, "7"), "agreed_return")
        self.assertEqual(exercise_backends.decision(lanes, "8"), "disagreement")
        lanes["wasm"] = dict(status="timeout")
        self.assertEqual(exercise_backends.decision(lanes, "7"), "incomplete")
        lanes["native"]["outcome"] = backends.scalar("6")
        self.assertEqual(exercise_backends.decision(lanes, "7"), "disagreement")

    def test_incomplete_execution_preserves_artifact(self):
        for result, status in [
            ((0, b'{"status":"trap"}\n', b""), "trap"),
            ((2, b"", b"error"), "process_failure"),
            ((0, b"x", b""), "malformed"),
            (ValueError("compiler timeout"), "timeout"),
        ]:
            with self.subTest(status=status), tempfile.TemporaryDirectory() as work:
                root = Path(work).resolve()
                (root / "pkg").mkdir()
                (root / "pkg/app.wasm").write_bytes(b"fixture")
                tool = Path(sys.executable)
                with patch.object(
                    backends.check, "run_command", side_effect=[(0, b"", b""), result]
                ):
                    record = backends.execute_sample("wasm", tool, tool, root)
                self.assertEqual(
                    record,
                    dict(status=status, artifact=backends.review.digest(b"fixture")),
                )


@unittest.skipUnless(
    all(p and Path(p).is_absolute() for p in (SPX, CLANG, NODE, PY, TMPDIR)),
    "absolute SPX, CLANG, NODE, PY with z3, and TMPDIR required",
)
class LiveExerciseBackends(unittest.TestCase):
    def test_exercised_cases_are_bound_to_receipt_and_source(self):
        with tempfile.TemporaryDirectory(
            prefix="exercise-backends-", dir=TMPDIR
        ) as work:
            root = Path(work).resolve()
            source, receipt = root / "input.spx", root / "receipt.json"
            source.write_text(SOURCE)
            proof = subprocess.run(
                [
                    SPX,
                    "verify",
                    "--contracts",
                    str(source),
                    "--exercise",
                    "--full",
                    "--solver",
                    PY,
                    "--scratch",
                    str(root),
                ],
                cwd=root,
                capture_output=True,
                timeout=120,
            )
            self.assertEqual(proof.returncode, 0, (proof.stdout, proof.stderr))
            receipt.write_bytes(proof.stdout)

            def audit(function, case, *extra, execute=True):
                args = [
                    sys.executable,
                    "-IB",
                    str(HERE / "exercise_backends.py"),
                    "--compiler",
                    SPX,
                    "--source",
                    str(source),
                    "--scratch",
                    str(root),
                    "--clang",
                    CLANG,
                    "--node",
                    NODE,
                    "--solver",
                    PY,
                    "--receipt",
                    str(receipt),
                    "--function",
                    function,
                    "--case",
                    str(case),
                    *extra,
                ]
                if execute:
                    args.append("--execute")
                return subprocess.run(args, cwd=root, capture_output=True, timeout=120)

            for function, index, expected in [
                ("exercise.narrow", 0, "123456789"),
                ("exercise.flag", 1, "true"),
            ]:
                out = audit(function, index)
                self.assertEqual(out.returncode, 0, (out.stdout, out.stderr))
                result = json.loads(out.stdout)
                self.assertEqual(result["status"], "agreed_return")
                self.assertEqual(result["expected"], expected)
                self.assertEqual(
                    set(result["lanes"]), {"interpreter", "native", "wasm"}
                )
                for name, lane in result["lanes"].items():
                    self.assertEqual(lane["status"], "observed")
                    if name != "interpreter":
                        self.assertTrue(lane["artifact"].startswith("sha256:"))

            report = json.loads(proof.stdout)
            row = next(
                r
                for r in report["exercise"]["functions"]
                if r["id"] == "exercise.narrow"
            )
            make = exercise_backends.body_replay.caller

            def edited(data, node, args):
                return make(data, node, ["123456788"])

            with patch.object(exercise_backends.body_replay, "caller", edited):
                with self.assertRaisesRegex(ValueError, "wrong integer"):
                    exercise_backends.wrapper(
                        Path(SPX), source.read_bytes(), report, row, row["cases"][0]
                    )

            denied = audit("exercise.narrow", 1)
            self.assertEqual((denied.returncode, denied.stdout), (2, b""))
            self.assertIn(b"unexercised case", denied.stderr)
            denied = audit("exercise.narrow", 0, execute=False)
            self.assertEqual((denied.returncode, denied.stdout), (2, b""))
            original = receipt.read_bytes()
            receipt.write_bytes(original + b" ")
            denied = audit("exercise.narrow", 0)
            self.assertEqual((denied.returncode, denied.stdout), (2, b""))
            receipt.write_bytes(original)
            source.write_text(SOURCE + "\n")
            denied = audit("exercise.narrow", 0)
            self.assertEqual((denied.returncode, denied.stdout), (2, b""))

    def test_structured_recursive_exercises_and_tampering(self):
        graph = HERE.parent / "graph_review"
        profiles = [
            (
                "record-mutual.spx",
                "walk.left",
                (
                    "--record-rank",
                    "walk.left",
                    "walk.remaining",
                    "--record-rank",
                    "walk.right",
                    "walk.remaining",
                ),
            ),
            ("variant-induction.spx", "clock.down", ("--variant-induction",)),
        ]
        with tempfile.TemporaryDirectory(
            prefix="structured-backends-", dir=TMPDIR
        ) as work:
            root = Path(work).resolve()
            source, receipt = root / "input.spx", root / "receipt.json"

            def audit(function, index):
                return subprocess.run(
                    [
                        sys.executable,
                        "-IB",
                        str(HERE / "exercise_backends.py"),
                        "--compiler",
                        SPX,
                        "--source",
                        str(source),
                        "--scratch",
                        str(root),
                        "--clang",
                        CLANG,
                        "--node",
                        NODE,
                        "--solver",
                        PY,
                        "--receipt",
                        str(receipt),
                        "--function",
                        function,
                        "--case",
                        str(index),
                        "--execute",
                    ],
                    cwd=root,
                    capture_output=True,
                    timeout=120,
                )

            for filename, function, flags in profiles:
                with self.subTest(profile=filename):
                    text = (graph / filename).read_text()
                    if filename == "variant-induction.spx":
                        text = text.replace("count: 64", "count: 3")
                    source.write_text(text)
                    proof = subprocess.run(
                        [
                            SPX,
                            "verify",
                            "--contracts",
                            str(source),
                            "--solver",
                            PY,
                            "--scratch",
                            str(root),
                            "--exercise",
                            "--exercise-limit",
                            "6",
                            "--strict-coverage",
                            "--full",
                            *flags,
                        ],
                        cwd=root,
                        capture_output=True,
                        timeout=120,
                    )
                    self.assertEqual(proof.returncode, 0, (proof.stdout, proof.stderr))
                    original = proof.stdout
                    report = json.loads(original)
                    receipt.write_bytes(original)
                    row = next(
                        r
                        for r in report["exercise"]["functions"]
                        if r["id"] == function
                    )
                    if filename == "record-mutual.spx":
                        indexes = [
                            next(
                                i
                                for i, c in enumerate(row["cases"])
                                if c["origin"] == "step"
                            )
                        ]
                        self.assertEqual(
                            {f["id"] for f in row["cases"][0]["fields"]},
                            {"walk.position", "walk.remaining", "walk.flag"},
                        )
                    else:
                        indexes = [
                            next(
                                i
                                for i, c in enumerate(row["cases"])
                                if c["args"][0]["case"] == variant
                                and c["args"][0]["fields"].get("clock.count", "1")
                                == "1"
                            )
                            for variant in ("clock.tick", "clock.idle")
                        ]
                    for index in indexes:
                        out = audit(function, index)
                        self.assertEqual(out.returncode, 0, (out.stdout, out.stderr))
                        result = json.loads(out.stdout)
                        self.assertEqual(result["status"], "agreed_return")
                        self.assertEqual(
                            result["expected"], row["cases"][index]["expected"]
                        )
                        self.assertEqual(
                            set(result["lanes"]), {"interpreter", "native", "wasm"}
                        )
                        self.assertEqual(
                            result["case_wrapper"], row["cases"][index]["wrapper"]
                        )
                        if filename == "record-mutual.spx":
                            self.assertEqual(
                                result["fields"], row["cases"][index]["fields"]
                            )
                            self.assertEqual(result["expected"], "true")
                        if filename == "variant-induction.spx":
                            self.assertIsInstance(result["expected"], dict)
                            for lane in result["lanes"].values():
                                self.assertEqual(lane["outcome"], {"returned": "1"})
                        for name in ("native", "wasm"):
                            self.assertTrue(
                                result["lanes"][name]["artifact"].startswith("sha256:")
                            )

                    changed = json.loads(original)
                    selected = next(
                        r
                        for r in changed["exercise"]["functions"]
                        if r["id"] == function
                    )
                    if filename == "record-mutual.spx":
                        selected["cases"][indexes[0]]["fields"][0]["id"] = "walk.forged"
                    else:
                        selected["cases"][indexes[0]]["wrapper_suffix"] += "\n"
                    receipt.write_text(
                        json.dumps(changed, sort_keys=True, separators=(",", ":"))
                        + "\n"
                    )
                    denied = audit(function, indexes[0])
                    self.assertEqual((denied.returncode, denied.stdout), (2, b""))


if __name__ == "__main__":
    unittest.main()
