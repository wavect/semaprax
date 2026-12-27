"""Offline-only checks for the disposable forwarding probe. No Rust execution."""
from copy import deepcopy
import json
from pathlib import Path
import sys
import unittest
from unittest.mock import patch

with patch.object(sys, "path", [str(Path(__file__).resolve().parents[1]), *sys.path]):
    import opt3406 as probe

FIXTURE = Path(__file__).resolve().parents[2] / "docs/evidence/opt-legacy-20261227/forecast-d57ffc5cb"
VECTOR = "src/cleanup_plan/renewal_profile/ordinary/vector.rs"
NOMINAL = "src/hir/identity_resolution/nominal.rs"


def paired(text, calls):
    lines = []
    for line in text.splitlines(keepends=True):
        if line.startswith((probe.shipping.ROW, probe.shipping.SHIFT_ROW)):
            first = json.loads(line.split(" ", 1)[1])["first"]
            data = None if first is None else dict(requested=first["requested"], calls=calls(first))
            lines.append(probe.MARK + json.dumps(dict(first=first, forwarding=data)) + "\n")
        lines.append(line)
    return "".join(lines)


def synthetic(first):
    # Synthetic sites on real source lines, never an attribution of the archive.
    if first["file"] == probe.IDENTITY:
        return [dict(role="identity", forwarded=104, file=NOMINAL, line=334, column=32), None]
    return [dict(role="scratch", forwarded=24672, file=VECTOR, line=204, column=43), None]


class Forwarding(unittest.TestCase):
    def setUp(self):
        self.old = (FIXTURE / "shipping.txt").read_text()
        self.raw = paired(self.old, synthetic)

    def test_exact_pins_line_offsets_and_unchanged_taps(self):
        changes = probe.patches()
        for path in probe.SITES:
            source, changed = changes[path]
            self.assertEqual(source.count(b"\n"), changed.count(b"\n"))
            self.assertEqual(changed.count(b"#[track_caller]"), source.count(b"#[track_caller]") + 1)
            with self.assertRaises(ValueError):
                probe.site_patch(path, source + b" ")
        old, new = changes[probe.image.BUILD]
        self.assertEqual(old.count(b"\n"), new.count(b"\n"))
        for mark in (b'OPT3387 ', b'OPT3401 '):
            self.assertEqual([x for x in old.splitlines() if mark in x],
                             [x for x in new.splitlines() if mark in x])
        self.assertEqual(new.count(b"OPT3406 "), 1)
        self.assertLess(new.index(b"core.into_parts();"), new.index(b"OPT3406 "))
        self.assertEqual(changes[probe.IDENTITY][1].splitlines()[100], b"    if reserve(Some(budget), bytes) {")
        self.assertIn(b"if budget.first_refusal.get().is_none() { opt3406::note(budget, length);",
                      changes[probe.catalog.LEDGER][1])

    def test_old_transcript_bytes_and_unattributed_same_size(self):
        clean, traces = probe.extract(self.raw)
        self.assertEqual(clean, self.old)
        self.assertIn("branch::SCRATCH_BYTES", traces["Catalog23"]["forwarding"]["text"])
        self.assertIn("owner.reserve", traces["Normalizer"]["forwarding"]["text"])
        self.assertIsNone(traces["Normalizer"]["inner_payer"])
        other, unknown = probe.extract(paired(self.old, lambda _: [None, None]))
        self.assertEqual(other, self.old)
        self.assertIsNone(unknown["Catalog23"]["forwarding"])
        # The old transcript omits ShiftSim and cannot become new evidence.
        with self.assertRaises(ValueError):
            probe.read((FIXTURE / "measure.txt").read_text(), self.raw)

    def test_three_owner_control_and_original_diagnostic_parity(self):
        # Supply a synthetic ShiftSim observation to the two-owner example.
        # Its earlier successful attempt must not own the static refusal.
        owner = (FIXTURE / "measure.txt").read_text()
        start = "running 1 test\n"
        shift = start + owner.split(start)[2].replace("failures:", "successes:\nsuccesses:\nfailures:", 1)
        marker = probe.shipping.SHIFT_ROW + json.dumps(dict(
            initial=probe.shipping.CAP, consumed=1024, mode=1, modules=16, forecast=12345678, first=None))
        shift = shift.replace("thread '", marker + "\nthread '", 1)
        cli = self.old.rindex(probe.shipping.ROW)
        clean = (self.old[:cli] + shift + self.old[cli:]).replace(
            "- Normalizer —", f"- ShiftSim15 — {probe.shipping.REFUSED}\n- Normalizer —")
        raw = paired(clean, synthetic)
        recovered, rows = probe.read(owner, raw)
        self.assertEqual(recovered, clean)
        self.assertEqual(rows["ShiftSim15"]["outcome"], "static_refused")
        self.assertIsNone(rows["ShiftSim15"]["trace"])
        self.assertEqual(rows["Normalizer"]["trace"]["forwarding"]["role"], "identity")
        with self.assertRaises(ValueError):
            probe.read(owner.replace("5014 remaining", "5015 remaining"), raw)

    def test_missing_duplicate_unpaired_or_mismatched_event(self):
        lines = self.raw.splitlines(keepends=True)
        index = next(i for i, line in enumerate(lines) if line.startswith(probe.MARK))
        mark = lines[index]
        for replacement in ["", mark * 2, mark + "\n", mark.replace('"first":', '"first":null,"first":'),
                            mark.replace('"forwarding": null', '"forwarding": {}')]:
            with self.subTest(replacement=replacement), self.assertRaises(ValueError):
                probe.extract(self.raw.replace(mark, replacement, 1))
        with self.assertRaises(ValueError):
            probe.extract(self.raw + mark)

    def test_bad_forwarding_fields_and_uncorroborated_sites(self):
        event = next(json.loads(line.removeprefix(probe.MARK)) for line in self.raw.splitlines()
                     if line.startswith(probe.MARK) and "24672" in line)
        for key, value in [("forwarded", 12336), ("role", "identity"), ("column", 3), ("line", False), ("file", "../x.rs"),
                           ("file", probe.catalog.RUST_FN), ("extra", True)]:
            bad = deepcopy(event)
            bad["forwarding"]["calls"][0][key] = value
            with self.subTest(key=key, value=value), self.assertRaises(ValueError):
                probe.reconcile(bad, event["first"])
        for update in [dict(requested=24672.0), dict(requested=12336), dict(calls=[]), dict(new=True)]:
            bad = deepcopy(event)
            bad["forwarding"].update(update)
            with self.assertRaises(ValueError):
                probe.reconcile(bad, event["first"])
        with self.assertRaises(ValueError):
            probe.reconcile(event, dict(event["first"], remaining=4204))


if __name__ == "__main__":
    unittest.main()
