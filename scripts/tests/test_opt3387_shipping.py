"""Offline transcript controls only. Never invoke either compiler image."""
import json
from pathlib import Path
import sys
import unittest
from unittest.mock import patch

with patch.object(sys, "path", [str(Path(__file__).resolve().parents[1]), *sys.path]):
    import opt3387_shipping as shipping

CAP = 67_108_864
CATALOG = dict(file="src/hir/ids.rs", line=10, column=8, stage="fresh HIR resolution",
               requested=736, remaining=586, floor=0)
NORMAL = dict(file="src/bounded_output.rs", line=345, column=5,
              stage="uncached synthetic AST peak reservation",
              requested=785301, remaining=630171, floor=0)
DENIED = "refused at 64 MiB (unqualified)"


def mapped(first):
    return dict(file=first["file"], line=first["line"] - 2, column=first["column"],
                text="    reserve_optional(budget, length)")


def observer(first):
    used = CAP - first["remaining"] if first else 1024
    return "OPT3387 " + json.dumps(dict(initial=CAP, consumed=used, first=first))


def live(first, modules):
    return (
        "live graph construction, not the static admission pre-charge, exceeded the budget: "
        f"the pre-charge forecast 56476933 bytes for {modules} module(s) and fit within 67108864, "
        "with `src/request.spx` the largest at 20429104 bytes. Reducing reachable source is the "
        "only lever; the forecast itself was not the refusing bound. resolved-core phase first "
        f"sticky ledger refusal: requested {first['requested']} bytes with {first['remaining']} "
        f"remaining and {first['floor']} reserved floor. Authenticated internal stage: {first['stage']}. "
        "These are cumulative reservation bytes, not a retained-memory forecast or process RSS; "
        "the exact inner operation is unknown."
    )


def harness(name, rows=(), help_text=None):
    case = shipping.CASES[name]
    passed = help_text is None
    status = "ok" if passed else "FAILED"
    lines = ["running 1 test", f"test {case} ... {status}"]
    if rows:
        lines.append("successes:")
        if passed:
            lines.extend([f"---- {case} stdout ----", *rows])
        lines.append("successes:")
        if passed:
            lines.append("    " + case)
    if not passed:
        location = shipping.OWNER if name == "Catalog23" else "tests/project/shift.rs:218:6"
        lines.extend(["failures:", f"---- {case} stdout ----", *rows,
                      f"thread '{case}' (123) panicked at {location}:",
                      shipping.ERROR + help_text + '") }]',
                      "note: run with `RUST_BACKTRACE=1` environment variable to display a backtrace",
                      "failures:", "    " + case])
    lines.append(f"test result: {status}. {int(passed)} passed; {int(not passed)} failed; "
                 "0 ignored; 0 measured; 887 filtered out; finished in 1.23s")
    return lines


def log(traced, catalog=CATALOG, normal=NORMAL):
    rows = [observer(None), observer(catalog)] if traced else []
    lines = harness("Catalog23", rows, live(catalog, 18) if catalog else None)
    summary = ["- Catalog23 — " + (DENIED if catalog else "passed")]
    if not traced:
        lines += harness("ShiftSim15", help_text="the static admission pre-charge refused")
        lines += harness("LogLens49")
        summary.extend(["- ShiftSim15 — " + DENIED, "- LogLens49 — passed"])
    else:
        lines.append(observer(normal))
    if normal:
        site = normal if traced else mapped(normal)
        lines.extend(["error[SPX-G171]: Workspace Semantic Graph `builder_bytes` exceeds 67108864",
                      "  help: " + live(normal, 12) +
                      f" Reservation caller: {site['file']}:{site['line']}:{site['column']}."])
        summary.append("- Normalizer — " + DENIED)
    else:
        lines.append("verified project catalog-normalizer (sha256:" + "f" * 64 + ")")
        summary.append("- Normalizer — check passed")
    return "\n".join(["", *lines, "", "## Original 64 MiB diagnostic image", "", *summary, "", ""])


class Shipping(unittest.TestCase):
    def test_terminal_scope_and_original_site(self):
        report = shipping.read(log(False), log(True), mapped)
        self.assertEqual(list(report), ["Catalog23", "Normalizer"])
        for name, first, n in [("Catalog23", CATALOG, 18), ("Normalizer", NORMAL, 12)]:
            data = report[name]
            self.assertEqual(data["first"], {**first, **mapped(first)})
            self.assertEqual(data["consumed"], CAP - first["remaining"])
            self.assertEqual((data["forecast"], data["modules"]), (56476933, n))
            self.assertEqual(data["outcome"], "live_refused")
        self.assertTrue(report["Normalizer"]["help"].endswith("src/bounded_output.rs:343:5."))

    def test_pass_requires_both_owners_and_clear_final_row(self):
        original, traced = (log(side, None, None) for side in (False, True))
        report = shipping.read(original, traced, mapped)
        for data in report.values():
            self.assertEqual(data, dict(help=None, first=None, forecast=None, modules=None,
                                        consumed=1024, outcome="passed"))
        for bad in [log(True), traced.replace("f" * 64, "e" * 64),
                    traced.replace(observer(None), observer(CATALOG)),
                    traced.replace("1 passed; 0 failed", "0 passed; 0 failed"),
                    traced.replace("- Normalizer — check passed", "- Normalizer — passed")]:
            with self.assertRaises(ValueError):
                shipping.read(original, bad, mapped)
        with self.assertRaises(ValueError):
            shipping.read(log(False), traced, mapped)

    def test_every_row_is_checked_including_earlier_attempts(self):
        original, traced = log(False), log(True)
        valid = observer(CATALOG)
        for bad in [
            valid.replace("67108864", "67108863"),
            valid.replace(str(CAP - 586), str(CAP - 587)),
            valid.replace('"requested": 736', '"requested": 586'),
            valid.replace('"remaining": 586', '"remaining": 586, "remaining": 586'),
            valid.replace('"column": 8', '"column": true'),
            valid.replace('"line": 10', '"line": 10.0'),
            valid.replace('"floor": 0', '"floor": -1'),
            valid.replace('"stage":', '"extra": null, "stage":'),
            valid.replace("fresh HIR resolution", "unknown"),
            valid.replace("src/hir", "src/.."),
            valid[:-1], "OPT3387 []",
        ]:
            with self.subTest(bad=bad), self.assertRaises(ValueError):
                shipping.read(original, traced.replace(observer(None), bad), mapped)
        # Equality to the floor-adjusted balance still fits.
        for amount in (576, 577):
            first = dict(CATALOG, requested=amount, floor=10)
            if amount == 576:
                with self.assertRaises(ValueError):
                    shipping.read(log(False, first), log(True, first), mapped)
            else:
                shipping.read(log(False, first), log(True, first), mapped)

    def test_incomplete_reordered_or_disagreeing_evidence(self):
        original, traced = log(False), log(True)
        early, last = observer(None), observer(CATALOG)
        for old, new in [
            (last, ""), (observer(NORMAL), ""), (early + "\n" + last, last + "\n" + early),
            (last, observer(NORMAL)), (last, observer(dict(CATALOG, requested=737))),
            ("345:5.", "343:5."), ("100:6:", "101:6:"), ("18 module", "17 module"),
            ("forecast 56476933", "forecast 56476932"), ("running 1 test", "running 2 tests"),
            ("test result: FAILED.", "test result: ok."), ("- Catalog23 —", "- ShiftSim15 —"),
            ("0 ignored", "1 ignored"), ("successes:\nsuccesses:", "successes:"),
        ]:
            with self.subTest(old=old), self.assertRaises(ValueError):
                self.assertIn(old, traced)
                shipping.read(original, traced.replace(old, new), mapped)
        for bad in [original.replace("343:5.", "342:5."), original.replace("running 1 test", ""),
                    original.replace("LogLens49", "ShiftSim15"), original + last + "\n",
                    original.replace("error[SPX-G171]", "error[SPX-G170]")]:
            with self.assertRaises(ValueError):
                shipping.read(bad, traced, mapped)
        with self.assertRaises(ValueError):
            shipping.read(original, traced, lambda f: dict(mapped(f), column=1))


class Layouts(unittest.TestCase):
    def test_static_prefix_and_live_grammar_stay_bound(self):
        with patch.object(sys, "path", [str(Path(__file__).resolve().parents[1]), *sys.path]):
            import opt3387_image as image
        data = shipping.read(log(False), log(True), mapped)
        shipping_help = data["Normalizer"]["help"]
        changed = shipping_help.replace("630171 remaining", "629539 remaining")
        self.assertNotEqual(changed, shipping_help)
        self.assertEqual(image.bind_layouts(data, image.forecasts.NORMAL, changed), shipping_help)
        for bad in [None, changed.replace("56476933", "56476934"), changed.replace("785301", "1"),
                    changed.replace("synthetic AST", "other AST"), changed[:-1]]:
            with self.assertRaises(ValueError):
                image.bind_layouts(data, image.forecasts.NORMAL, bad)

    def test_disagreeing_real_layouts_still_require_independent_shipping_evidence(self):
        with patch.object(sys, "path", [str(Path(__file__).resolve().parents[1]), *sys.path]):
            import opt3299_forecast as forecasts
            import opt3372_catalog as catalog
        root = Path(__file__).resolve().parents[2] / "docs/evidence/opt-legacy-20261227/forecast-7bbb6ecdd"
        owners = (root / "owners.txt").read_text()
        frozen = shipping.transcript(owners)
        raw = json.loads((root / "catalog.json").read_bytes())
        self.assertEqual(frozen["Catalog23"][0], catalog.owner(owners.encode()))
        self.assertNotEqual(raw["help"], frozen["Catalog23"][0])
        with (root / "rows.jsonl").open() as stream, self.assertRaises(ValueError):
            forecasts.read(stream, owners)
        with self.assertRaises(ValueError):
            shipping.read(owners, owners, mapped)
