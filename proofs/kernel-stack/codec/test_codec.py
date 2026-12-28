"""Focused codec replay tests. Set SPX and SCRATCH for a live mutation check."""

import os
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parent))
import codec_replay as cr  # noqa: E402

r = cr.r


def function(body):
    return dict(params=[], ret="i64", body=body, requires=[], ensures=[])


class Validator(unittest.TestCase):
    def test_pinned_v4_and_drift_before_reification(self):
        data = cr.reference()
        self.assertEqual(len(data["cases"]), len(r.CASES))
        original = r.read(cr.STACK / "receipt.json")
        with (
            patch.object(r, "read", return_value=original + b" "),
            self.assertRaisesRegex(ValueError, "v4 receipt drift"),
        ):
            cr.reference()
        parts = dict(source=b"source", graph=b"graph", module=b"wasm", runtime=b"js")
        row = {key: r.sha(value) for key, value in parts.items()}
        for key in parts:
            changed = parts | {key: parts[key] + b"x"}
            with (
                self.subTest(key=key),
                self.assertRaisesRegex(ValueError, f"v4 {key} mismatch"),
            ):
                cr.bind(row, *changed.values())

    def test_both_options_and_admission_are_required(self):
        lean = cr.case(0, [function(("i", 12))], 0, b"\x01").decode()
        self.assertIn("Bridge.admit program 0 = true", lean)
        self.assertIn("(CoreBytes.Codec.sectionOf file).isSome = true", lean)
        self.assertIn(
            "(CoreBytes.Codec.codeSection 256 (Bridge.Build.image program 0)).isSome = true",
            lean,
        )
        self.assertIn(
            "CoreBytes.Codec.sectionOf file = CoreBytes.Codec.codeSection", lean
        )
        self.assertNotIn("native_decide", lean)
        self.assertIn("CoreBytes.Codec.compileFile 256 program 0 = some file", lean)
        self.assertIn("theorem ranked : Bridge.Budgeted program 0 ranks", lean)
        self.assertIn("CoreBytes.Codec.compiled exactFile ranked", lean)
        self.assertNotIn("CoreBytes.decode", lean)
        self.assertNotIn("Bridge.Build.totalFile", lean)

    def test_recursive_case_has_bytes_but_no_rank_claim(self):
        recursive = [function(("call", 0, []))]
        lean = cr.case(4, recursive, 0, b"example").decode()
        self.assertIn("CoreBytes.Codec.compileFile 256 program 0 = some file", lean)
        self.assertNotIn("theorem ranked", lean)
        self.assertNotIn("theorem automatic", lean)
        self.assertNotIn("CoreBytes.Codec.compiled", lean)
        self.assertNotIn("#print axioms automatic", lean)

    def test_exact_rank_coverage(self):
        rows = cr.reference()["cases"]
        unranked = [
            name for name, row in zip(r.CASES, rows, strict=True) if not row["ranked"]
        ]
        self.assertEqual(unranked, ["countdown"])
        self.assertEqual(len(rows) - len(unranked), len(r.CASES) - 1)

    def test_skipped_and_local_edits_and_rejected_source(self):
        edits = dict(skipped=dict(edit=[209, 7, 6]), localCount=dict(edit=[185, 1, 2]))
        lean = cr.negative(edits, 1)
        self.assertIn(
            "runFile (file.set 209 6) 256 0 = some ⟨.returned 64, 0, []⟩", lean
        )
        self.assertIn(
            "sectionOf (file.set 209 6) ≠ CoreBytes.Codec.sectionOf file", lean
        )
        self.assertIn("decode (file.set 185 2)).isNone = true", lean)
        self.assertIn(
            "sectionOf (file.set 185 2) ≠ CoreBytes.Codec.sectionOf file", lean
        )
        self.assertIn(
            "Bridge.admit [⟨[], .int, .boolLit true, [], []⟩] 0 = false", lean
        )
        self.assertIn(
            "Bridge.Build.buildImage [⟨[], .int, .boolLit true, [], []⟩] 0).isNone = true",
            lean,
        )

        for change in ("209 6", "185 2"):
            self.assertIn(
                f"CoreBytes.Codec.compileFile 256 program 1 ≠ some (file.set {change})",
                lean,
            )
        self.assertIn(
            "CoreBytes.Codec.compileFile 256 [⟨[], .int, .boolLit true, [], []⟩] 0 = none",
            lean,
        )

    def test_rebuilt_skip_must_change_exactly_one_literal(self):
        row = cr.reference()["cases"][r.CASES.index("lazy")]
        source = r.read(cr.STACK / "cases/lazy.spx")
        raw = bytes(209) + b"\x07"
        for changed in [raw, bytes(209) + b"\x06\x00"]:
            with (
                patch.object(cr, "build", return_value=(b"graph", changed, b"js")),
                self.assertRaisesRegex(ValueError, "differs from compiler"),
            ):
                cr.mutations(None, Path(), source, raw, row)

    def test_axiom_inventory_rejects_missing_extra_and_unapproved(self):
        shared = {"Bridge.Build.total": []}
        names = [*shared, *cr.GENERAL]
        for i, name in enumerate(r.CASES):
            names.append(f"StackCase{i}.codec")
            names.append(f"StackCase{i}.exactFile")
            if name != "countdown":
                names.append(f"StackCase{i}.automatic")
            if name == "lazy":
                names += [
                    f"StackCase{i}.{n}"
                    for n in ("skipped", "localCount", "notAdmitted")
                ]

        def output(items):
            return "".join(
                f"'{n}' does not depend on any axioms\n" for n in items
            ).encode()

        raw = output(names)
        self.assertEqual(list(cr.audit(raw, shared)), names)
        for bad in (
            output(names[1:]),
            output(names[:-1]),
            output(names + ["Unexpected"]),
            output([k for k in names if k != "CoreBytes.Codec.compiled"]),
            output([k for k in names if k != "StackCase4.exactFile"]),
            output([k for k in names if k != "StackCase0.automatic"]),
            output(names + ["StackCase4.automatic"]),
            raw + raw,
            raw.replace(
                b"does not depend on any axioms", b"depends on axioms: [sorryAx]", 1
            ),
        ):
            with self.assertRaises(ValueError):
                cr.audit(bad, shared)


@unittest.skipUnless(os.getenv("SPX") and os.getenv("SCRATCH"), "set SPX and SCRATCH")
class Live(unittest.TestCase):
    def test_skipped_literal_and_invalid_local_count_from_actual_module(self):
        compiler = Path(os.environ["SPX"])
        row = cr.reference()["cases"][r.CASES.index("lazy")]
        source = r.read(cr.STACK / "cases/lazy.spx")
        with tempfile.TemporaryDirectory(dir=os.environ["SCRATCH"]) as name:
            root = Path(name)
            graph, raw, js = cr.build(compiler, root / "lazy", source)
            cr.bind(row, source, graph, raw, js)
            edits = cr.mutations(compiler, root, source, raw, row)
            self.assertEqual(edits["skipped"]["edit"], [209, 7, 6])
            self.assertEqual(edits["localCount"]["edit"][1:], [1, 2])
            self.assertEqual(
                len(
                    {
                        row["module"],
                        edits["skipped"]["module"],
                        edits["localCount"]["module"],
                    }
                ),
                3,
            )


if __name__ == "__main__":
    unittest.main()
