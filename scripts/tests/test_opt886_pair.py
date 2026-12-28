"""Offline transcript controls without Git objects, a compiler or network."""
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch

with patch.object(sys, "path", [str(Path(__file__).resolve().parents[1]), *sys.path]):
    import opt886_pair as pair


def transcript(index, *, refusal=False, reached=None):
    selector = pair.SELECTORS[index]
    lines = ["running 1 test", f"test {selector} ... " + ("FAILED" if refusal else "ok")]
    rows = [f"OPT886_SOURCE {label} {stage} {path} 42 " + "a" * 64
            for label in (("valid",) if index == 0 else ("bytes", "items"))
            for stage in ("initial", "request", "response", "final")
            for path in ("semaprax.toml", "src/app.spx", "src/schema.spx", "src/tests.spx")]
    lines.extend(rows[:reached])
    if refusal:
        lines.extend([f"thread '{selector}' (123) panicked at {pair.fixture.VECTORS}:139:6:",
                      pair.REFUSAL + 'Some("live graph construction") }]',
                      "test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 200 filtered out"])
    else:
        lines.append("test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 200 filtered out")
    return "\n".join(lines) + "\n"


class Pair(unittest.TestCase):
    def read(self, index, body, status=0):
        with tempfile.TemporaryDirectory() as tmp:
            log = Path(tmp) / "case.log"
            log.write_text(body)
            return pair.read_case(log, index, status)

    def test_only_888_reports_the_pinned_compatibility_correction(self):
        for number in ("886", "888"):
            overlay = {pair.fixture.VECTORS: b"probe", pair.fixture.COPIES: b"hook"}
            if number == "888":
                overlay[pair.fixture.DECODER] = b"decoder"
            result = {}
            with patch.object(pair.fixture, "audit", return_value=({}, {}, overlay)) as audit:
                self.assertEqual(pair.audited_inputs(number, result), ({}, overlay))
                audit.assert_called_once_with(number)
            self.assertEqual(result["overlay"], {
                path: pair.fixture.sha256(value).hexdigest() for path, value in overlay.items()})
            if number == "888":
                note = result["historical_compatibility"]
                self.assertIn("E0026", note["reason"])
                self.assertFalse(note["pristine_source"])
            else:
                self.assertNotIn("historical_compatibility", result)

    def test_complete_requires_both_exact_cases_and_matching_48_sources(self):
        before = [self.read(i, transcript(i)) for i in range(2)]
        after = [self.read(i, transcript(i)) for i in range(2)]
        self.assertEqual(pair.compare(before, after), dict(shared_checkpoints=48, qualified=True))
        for bad in (after[:1], after[::-1], after[:1] * 2):
            with self.assertRaises(ValueError):
                pair.compare(before, bad)
        after[1]["checkpoints"][-1]["sha256"] = "b" * 64
        with self.assertRaisesRegex(ValueError, "source mismatch"):
            pair.compare(before, after)

    def test_only_graph_refusal_may_retain_a_partial_prefix(self):
        complete = [self.read(i, transcript(i)) for i in range(2)]
        partial = [self.read(i, transcript(i, refusal=True, reached=16), 101) for i in range(2)]
        self.assertEqual(pair.compare(complete, partial), dict(shared_checkpoints=32, qualified=False))
        self.assertFalse(pair.compare(partial, partial)["qualified"])
        refused = transcript(1, refusal=True)
        self.assertIn("SPX-G171", self.read(1, refused, 101)["refusal"])
        for bad in (refused.replace("SPX-G171", "SPX-H006"), refused.replace("67108864", "42"),
                    transcript(1, refusal=True, reached=3), transcript(1, refusal=True, reached=0)):
            with self.assertRaises(ValueError):
                self.read(1, bad, 101)

    def test_missing_duplicate_reordered_and_wrong_case_refused(self):
        body = transcript(0)
        for bad in (transcript(0, reached=15), body.replace("initial", "request", 1),
                    body.replace("src/tests.spx", "src/app.spx", 1), body.replace("valid", "bytes"),
                    body.replace("1 passed", "0 passed"), body + body, transcript(1),
                    body.replace("a" * 64, "z" * 64), body.replace(pair.SELECTORS[0], pair.SELECTORS[1])):
            with self.assertRaises(ValueError):
                self.read(0, bad)
