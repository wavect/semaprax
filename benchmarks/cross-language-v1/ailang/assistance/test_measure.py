"""Controls for source-bound editor assistance and replay."""

import copy
import importlib.util
from pathlib import Path
import unittest

spec = importlib.util.spec_from_file_location(
    "assistance", Path(__file__).with_name("measure.py")
)
a = importlib.util.module_from_spec(spec)
spec.loader.exec_module(a)


def expected():
    points = a.positions(a.fixtures("semaprax")[-1])
    signature = {
        "activeSignature": 0,
        "activeParameter": 1,
        "signatures": [
            {
                "label": "compute(left: i64, right: i64) -> i64",
                "documentation": "core.score",
                "parameters": [{"label": "left: i64"}, {"label": "right: i64"}],
            }
        ],
    }
    hints = [
        {"position": points["left"], "label": "left:", "kind": 2, "paddingRight": True},
        {
            "position": points["right"],
            "label": "right:",
            "kind": 2,
            "paddingRight": True,
        },
    ]
    completion = [
        {
            "label": "compare",
            "kind": 3,
            "detail": "app.compare",
            "textEdit": {"range": points["replacement"], "newText": "compare"},
        }
    ]
    return points, signature, hints, completion


class Controls(unittest.TestCase):
    def test_paired_fixtures_and_argument_locations(self):
        ail = a.fixtures("ailang")
        spx = a.fixtures("semaprax")
        self.assertEqual(len(ail), 1)
        self.assertEqual(len(spx), 2)
        self.assertIn(b'@id("core.score")', spx[0])
        self.assertIn(b'@id("core.score") from helper as compute', spx[1])
        self.assertIn(b'@id("app.compare")', spx[1])
        for source in (ail[-1], spx[-1]):
            points = a.positions(source)
            self.assertEqual(points["signature"], points["right"])
            self.assertEqual(
                points["completion"]["character"],
                points["replacement"]["start"]["character"] + 3,
            )
            self.assertEqual(
                points["replacement"]["end"]["character"]
                - points["replacement"]["start"]["character"],
                7,
            )

    def test_precise_signature_hints_and_completion(self):
        points, sig, hints, completion = expected()
        self.assertEqual(a.check_signature(sig)["active_parameter"], 1)
        self.assertEqual(len(a.check_hints(hints, points)), 2)
        self.assertEqual(
            a.check_completion(completion, points)["detail"], "app.compare"
        )
        for mutation in (
            lambda s: s.update(activeSignature=True),
            lambda s: s.update(activeParameter=0),
            lambda s: s["signatures"][0].update(documentation="core.score2"),
            lambda s: s["signatures"][0].update(label="score(left: i64)"),
            lambda s: s["signatures"][0].update(documentation="other"),
            lambda s: s["signatures"][0]["parameters"][1].update(label="wrong"),
        ):
            bad = copy.deepcopy(sig)
            mutation(bad)
            with self.assertRaises(ValueError):
                a.check_signature(bad)
        for mutation in (
            lambda h: h.pop(),
            lambda h: h[0].update(label="wrong"),
            lambda h: h[1].update(position=points["left"]),
            lambda h: h[1].update(paddingRight=False),
        ):
            bad = copy.deepcopy(hints)
            mutation(bad)
            with self.assertRaises(ValueError):
                a.check_hints(bad, points)
        for mutation in (
            lambda c: c.clear(),
            lambda c: c[0].update(command="unexpected"),
            lambda c: c.append({"label": "other"}),
            lambda c: c[0].update(kind=2),
            lambda c: c[0].update(detail="other"),
            lambda c: c[0]["textEdit"].update(range=points["hints"]),
            lambda c: c[0]["textEdit"].update(newText="compute"),
        ):
            bad = copy.deepcopy(completion)
            mutation(bad)
            with self.assertRaises(ValueError):
                a.check_completion(bad, points)

    def test_advertisement_and_replay_mutations(self):
        flags = a.advertised(
            {
                "signatureHelpProvider": {},
                "inlayHintProvider": True,
                "completionProvider": {"triggerCharacters": ["."]},
            }
        )
        self.assertEqual(flags, {"signature": True, "hints": True, "completion": True})
        first = dict(
            advertised=flags,
            diagnostics=[1],
            observations={"signature": {"status": "null"}},
            stderr_sha256="ok",
            sent_wire=[b"one", b"two"],
            received_wire=[b"a", b"b"],
        )
        a.replay(first, copy.deepcopy(first))
        for field, value in (
            ("observations", {}),
            ("diagnostics", []),
            ("sent_wire", [b"one"]),
            ("received_wire", [b"b", b"a"]),
            ("stderr_sha256", "changed"),
        ):
            bad = copy.deepcopy(first)
            bad[field] = value
            with self.assertRaises(ValueError):
                a.replay(first, bad)


if __name__ == "__main__":
    unittest.main()
