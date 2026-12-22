"""Exercise the stand-alone codec and the all-or-nothing compiler CLI."""

import json
import os
from pathlib import Path
import subprocess
import sys
import unittest

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import codec  # noqa: E402
import measure  # noqa: E402

OTHER = """module calculator.ops;

@id("legacy.offset")
fn adjust(initial: i64, delta: i64) -> i64
{
    initial + delta
}

@id("example.start")
fn start() -> i64
{
    adjust(2, 3)
}
"""
ADJUST = ["legacy.offset", "adjust", "initial delta", "initial + delta"]


class Codec(unittest.TestCase):
    def test_independent_names_ids_and_arities(self):
        files = {"another": OTHER}
        raw = codec.wire(
            [
                "i64v1",
                "calculator.ops",
                {"another": [ADJUST, ["example.start", "start", "", "adjust(2, 3)"]]},
            ]
        )
        self.assertEqual(codec.unpack(raw), files)
        self.assertEqual(codec.pack(files), raw)

    def test_unsupported_sources_are_never_reformatted(self):
        for changed in (
            OTHER.rstrip("\n"),
            OTHER.replace("i64", "u64"),
            OTHER.replace("delta: i64", "delta"),
            OTHER.replace("    initial", "  initial"),
            OTHER.replace("calculator.ops", "calculator.other"),
        ):
            with self.assertRaises(ValueError):
                codec.pack({"first": OTHER, "second": changed})

    def test_bad_envelope(self):
        for bad in (
            b"",
            b"\xff",
            b"[]",
            b"{}",
            b"[" * 3000 + b"]" * 3000,
            b'["i64v1","a",{"x":[],"x":[]}]',
            codec.wire(["i64v1", None, {"x": [ADJUST]}]),
            codec.wire(["i64v1", "a", {"../escape": [ADJUST]}]),
            codec.wire(["i64v1", "a", {"x": [ADJUST]}]) + b"{}",
            codec.wire(["i64v1", "a" * 8000, {f"x{i}": [ADJUST] for i in range(10)}]),
        ):
            with self.assertRaises(ValueError):
                codec.unpack(bad)

    def test_bad_declarations(self):
        for rows in (
            [],
            "x",
            [None],
            [ADJUST[:3]],
            [ADJUST + [1]],
            [ADJUST, ["legacy.offset", "again", "", "1"]],
            [ADJUST, ["other", "adjust", "", "1"]],
            [['broken"', "f", "", "0"]],
            [["a", "f", "x x", "x"]],
            [["a", "f", "x  y", "x"]],
            [["a", "f", "", 0]],
            [["a", "f", "", ""]],
            [["a", "f", "", "0\n}"]],
            [["a", "f", "", "x" * 8192]],
        ):
            with self.assertRaises(ValueError):
                codec.unpack(codec.wire(["i64v1", "elsewhere", {"x": rows}]))


class Trial(unittest.TestCase):
    def test_trial_and_inputs_are_pinned(self):
        for changed in (
            "results.json",
            "collection.json",
            "file-ailang.json",
            "file-ailang.txt",
            "file-spx.json",
            "file-spx.txt",
        ):

            def read(path):
                return path.read_bytes() + (b" " if path.name == changed else b"")

            with (
                self.subTest(changed=changed),
                self.assertRaisesRegex(ValueError, "drift"),
            ):
                measure.verified_banks(read)

    def test_peer_answer_and_both_engines_must_match(self):
        def saved():
            return json.loads((HERE.parent / "results.json").read_bytes())["batches"][
                "file-ailang"
            ]["rows"]

        engines = ("evaluator", "strict_vm")
        rows = measure.verified_banks(Path.read_bytes)["ailang"]
        for engine in engines:
            evidence = saved()
            evidence[-1]["tasks"]["compose"]["raw"]["phases"][engine]["extra"] = (
                "failed"
            )
            with self.assertRaisesRegex(ValueError, "unverified file"):
                measure.check_rows(rows, evidence, engines)
        files = json.loads(rows[-1]["answer"])
        files["compose"] += " "
        rows[-1]["answer"] = json.dumps(files)
        with self.assertRaisesRegex(ValueError, "unverified file"):
            measure.check_rows(rows, saved(), engines)


@unittest.skipUnless(os.getenv("SPX") and os.getenv("SCRATCH"), "set SPX and SCRATCH")
class Live(unittest.TestCase):
    def invoke(self, action, raw, expected=0):
        proc = subprocess.run(
            [
                sys.executable,
                "-I",
                "-B",
                HERE / "packet.py",
                action,
                "--compiler",
                os.environ["SPX"],
                "--scratch",
                os.environ["SCRATCH"],
            ],
            input=raw,
            capture_output=True,
            timeout=180,
        )
        self.assertEqual(proc.returncode, expected, proc.stderr)
        if expected:
            self.assertIn(b"packet refused:", proc.stderr)
            self.assertEqual(proc.stdout, b"")
        return proc.stdout

    def test_checked_cli(self):
        original = json.loads((HERE.parent / "file-spx.json").read_bytes())["rows"][0][
            "answer"
        ].encode()
        raw = self.invoke("pack", original)
        self.assertEqual(self.invoke("unpack", raw), original)
        bundle = json.loads(self.invoke("prepare", raw))
        self.assertEqual(
            {k: v["source"] for k, v in bundle["files"].items()}, json.loads(original)
        )
        self.invoke(
            "pack", original.replace(b"bench.validation.validate", b"fake.name"), 2
        )
        packet = json.loads(raw)
        packet[2]["compose"][0][3] = "0"
        self.invoke("prepare", codec.wire(packet), 2)
        packet[2]["compose"].pop(0)
        self.invoke("unpack", codec.wire(packet), 2)


if __name__ == "__main__":
    unittest.main()
