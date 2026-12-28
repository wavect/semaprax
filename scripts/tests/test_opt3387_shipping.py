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


class ExternalFrame(unittest.TestCase):
    path = "/rustc/8bab26f4f68e0e26f0bb7960be334d5b520ea452/library/core/src/ops/function.rs"
    first = dict(file=path, line=166, column=5, requested=24672, remaining=5014,
                 floor=0, stage="HIR final validation")
    expected = dict(file=path, line=166, column=5, external=True, inner_payer=None,
                    symbol="core::ops::FnMut::call_mut",
                    text='    extern "rust-call" fn call_mut(&mut self, args: Args) -> Self::Output;',
                    source_sha256="de71bdb131d527fae027f1eb32fc98cbff261bdc471f6786bbd59d6759814cf3")

    def setUp(self):
        with patch.object(sys, "path", [str(Path(__file__).resolve().parents[1]), *sys.path]):
            import opt3387_image as image
        self.image = image
        self.catalog = image.catalog

    def test_pinned_external_source_without_opening_it_or_merging_balances(self):
        # Use the two different ledger remainders from d57ffc5cb. Only the
        # external declaration and the static forecast agree by construction.
        other = dict(self.first, remaining=4204)
        with patch.object(Path, "read_bytes", side_effect=AssertionError), \
                patch.object(self.catalog, "git", side_effect=AssertionError):
            data = shipping.read(log(False, self.first, None), log(True, self.first, None),
                                 self.image.original_site)
            self.assertEqual(data["Catalog23"]["first"], {**self.first, **self.expected})
            self.assertEqual(self.catalog.mapped_site(other), self.expected)
            self.assertEqual(self.image.bind_layouts(data, "Catalog23", live(other, 18)),
                             live(self.first, 18))
            self.assertNotEqual(data["Catalog23"]["consumed"], CAP - other["remaining"])

    def test_second_rust_source_is_exact_and_cannot_borrow_the_first_digest(self):
        path = "/rustc/88d9e12ae178fab0fb5cc050a94da85685d449ea/library/core/src/ops/function.rs"
        mac = dict(self.first, file=path)
        expected = dict(self.expected, file=path,
                        source_sha256="35369957f4544972df85e2778f15714e3afc4f6a010049f18817aa85eda1521d")
        with patch.object(Path, "read_bytes", side_effect=AssertionError), \
                patch.object(self.catalog, "git", side_effect=AssertionError):
            installed = "/opt/homebrew/Cellar/rust/1.98.0/lib/rustlib/src/rust/library/core/src/ops/function.rs"
            local = dict(mac, file=installed)
            for bad in [installed.replace("1.98.0", "1.98.1"), installed + "/..",
                        installed.replace("/Cellar/", "/Cellar/../Cellar/")]:
                with self.assertRaises(ValueError):
                    self.catalog.mapped_site(dict(local, file=bad))
            for first, source, other in [(self.first, self.expected, expected), (mac, expected, self.expected),
                                         (local, dict(expected, file=installed), self.expected)]:
                with self.subTest(path=first["file"]):
                    data = shipping.read(log(False, first, None), log(True, first, None),
                                         self.image.original_site)
                    self.assertEqual(data["Catalog23"]["first"], {**first, **source})
                    self.assertEqual(self.catalog.mapped_site(first), source)
                    shipping.same_toolchain(data, source)
                    with self.assertRaises(ValueError):
                        shipping.same_toolchain(data, other)
                    suffix = shipping.caller(first).split(" Reservation caller: ")[1]
                    self.assertEqual(self.image.test_caller(suffix), source)
                    cli = {"Normalizer": {"help": live(first, 12) + shipping.caller(first)}}
                    self.assertEqual(self.image.bind_layouts(cli, self.image.forecasts.NORMAL,
                                                           cli["Normalizer"]["help"]),
                                     cli["Normalizer"]["help"])
                    for key in ["file", "source_sha256"]:
                        with self.assertRaises(ValueError):
                            shipping.observation(observer(first), lambda _: dict(source, **{key: other[key]}))
            for bad in [path.replace("88d9", "88d8") + ":166:5.", path + ":166:6.", path + ":166:5.\n"]:
                with self.assertRaises(ValueError):
                    self.image.test_caller(bad)
            for change in [dict(file=path.replace("88d9", "88d8")), dict(line=167),
                           dict(column=5.0), dict(file=path + "/.."), dict(inner_payer="src/hir.rs")]:
                with self.assertRaises(ValueError):
                    self.catalog.mapped_site(dict(mac, **change))

    def test_nearby_frames_and_invented_attribution_are_not_source_evidence(self):
        for changes in [
            dict(file=self.path.replace("8bab", "8bac")), dict(file=self.path + "\n"),
            dict(file=self.path.replace("/core/", "/core/../core/")), dict(file="/tmp/function.rs"),
            dict(file=None), dict(column=4), dict(line=167), dict(column=5.0), dict(line=166.0),
            dict(line=True), dict(remaining=False), dict(floor=-1), dict(requested=1),
            dict(stage="inner callback"), dict(external=False), dict(inner_payer="src/hir.rs"),
            dict(text="reserve_active()"), dict(source_sha256=self.expected["source_sha256"]),
        ]:
            bad = dict(self.first, **changes)
            for reader in (self.catalog.mapped_site, self.image.original_site,
                           lambda row: shipping.observation(observer(row), self.image.original_site)):
                with self.subTest(changes=changes, reader=reader), self.assertRaises(ValueError):
                    reader(bad)
        for changes in [dict(external=False), dict(external=1), dict(line=166.0),
                        dict(inner_payer="HIR"), dict(text="reserve_active()"),
                        dict(source_sha256="0" * 64), dict(symbol="caller")]:
            with self.subTest(changes=changes), self.assertRaises(ValueError):
                shipping.observation(observer(self.first), lambda f: dict(self.expected, **changes))
        with self.assertRaises(ValueError):
            json.loads('{"line":165,"line":166}', object_pairs_hook=self.catalog.unique)


SHIFT = dict(CATALOG, requested=136, remaining=132, floor=8, line=82)
STATIC = (shipping.STATIC + "sequential uncached forecast: 13 earlier module(s) retain 65509592 "
          "bytes of filtered output, and resolving `dependencies/std.data.json/0.1.0/json.spx` "
          "adds its complete 1713940-byte forecast, which exceeds the 67108864-byte budget. "
          "Each complete module forecast is charged only while that module resolves; reducing "
          "the admitted source of `dependencies/std.data.json/0.1.0/json.spx` or the output "
          "retained by earlier modules can reduce this peak.")


def shift_row(first, **fields):
    row = json.loads(observer(first).removeprefix(shipping.ROW))
    row.update(modules=16, forecast=56476933, mode=6)
    row.update(fields)
    return shipping.SHIFT_ROW + json.dumps(row)


def shifted(help_text, rows):
    """Use exactly the unmodified harness order and the three-owner tap order."""
    name = shipping.SHIFT
    status = DENIED if help_text else "passed"
    def section(observed):
        lines = harness(name, rows if observed else (), help_text)
        if observed and not rows:
            lines[2:2] = ["successes:", "successes:"]
        return "\n".join(lines).replace("tests/project/shift.rs:218:6", shipping.SHIFT_OWNER)

    old = "\n".join(harness(name, help_text="the static admission pre-charge refused"))
    original = log(False).replace(old, section(False)).replace("- ShiftSim15 — " + DENIED,
                                                               "- ShiftSim15 — " + status)
    traced = log(True).replace(observer(NORMAL), section(True) + "\n" + observer(NORMAL))
    traced = traced.replace("- Normalizer —", f"- ShiftSim15 — {status}\n- Normalizer —")
    return original, traced


class ShiftSim(unittest.TestCase):
    def setUp(self):
        with patch.object(sys, "path", [str(Path(__file__).resolve().parents[1]), *sys.path]):
            import opt3387_image as image
        self.image = image
        self.prior = shift_row(None, mode=1, forecast=12345678)
        self.final = shift_row(SHIFT)
        self.original, self.traced = shifted(live(SHIFT, 16), [self.prior, self.final])

    def test_exact_owner_retains_distinct_test_layout_and_first_live_site(self):
        image = self.image
        data = shipping.read(self.original, self.traced, mapped, require_shift=True)
        actual = data["ShiftSim15"]
        self.assertEqual(actual["outcome"], "live_refused")
        self.assertEqual(actual["first"], {**SHIFT, **mapped(SHIFT)})
        self.assertEqual(actual["consumed"], CAP - SHIFT["remaining"])
        self.assertEqual((actual["modules"], actual["forecast"]), (16, 56476933))
        # The two concrete layouts can hit different first payers.
        probe = image.forecasts
        alternate = live(dict(NORMAL, remaining=630101), 16)
        owner = dict(code="SPX-G171", message=probe.LIMIT, help=alternate,
                     directory_fixed=240, directory_entry=16)
        step = dict(module_index=None, sorted_step=None, full_cost=None, retained_cost=None,
                    phase="later_validation", retained_before=56476933, maximum_scratch_bytes=0,
                    directory_bytes=0, additional=0, total=56476933, would_refuse=False)
        modules = [dict(covered_functions=0, maximum_covered_function=0, path="src/request.spx",
                        full_cost=20429104)] + [dict(covered_functions=0, maximum_covered_function=0,
                                                    path=f"{i}.spx", full_cost=100) for i in range(15)]
        def compare():
            return probe.later_window(probe.SHIFT, owner, step, modules, {"retained_sum": 56476933},
                                      self.original, live=lambda *args: image.bind_layouts(data, *args))
        result = compare()
        self.assertEqual((result["test_layout_help"], result["shipping_help"]),
                         (alternate, live(SHIFT, 16)))
        for bad in [live(NORMAL, 12), alternate.replace("56476933", "56476934"),
                    alternate.replace("630101", "785301"), alternate + " Reservation caller: a:1:1.",
                    alternate.replace("synthetic AST", "other")]:
            owner["help"] = bad
            with self.assertRaises(ValueError):
                compare()
        owner["help"] = alternate
        modules[0]["path"] = "src/response.spx"
        with self.assertRaises(ValueError):
            compare()

    def test_shift_static_and_clear_success_are_separate_from_refused_core(self):
        for rows in [[], [self.prior]]:
            old, new = shifted(STATIC, rows)
            data = shipping.read(old, new, mapped, require_shift=True)["ShiftSim15"]
            self.assertEqual(data["outcome"], "static_refused")
            self.assertIsNone(data["consumed"])
            self.assertIsNone(data["first"])
        for rows in [[self.prior], [self.prior, shift_row(None)]]:
            old, new = shifted(None, rows)
            data = shipping.read(old, new, mapped)["ShiftSim15"]
            self.assertEqual(data["outcome"], "passed")
            self.assertIsNone(data["consumed"])
        for text, rows in [(STATIC, [self.final]), (None, [self.final]),
                           (live(SHIFT, 16), []), (live(SHIFT, 16), [self.prior])]:
            with self.assertRaises(ValueError):
                shipping.read(*shifted(text, rows), mapped, require_shift=True)

    def test_shift_cannot_be_substituted_truncated_or_downgraded(self):
        for replacement in [
            self.final + "\n" + self.final, observer(SHIFT), observer(CATALOG), observer(NORMAL),
            shift_row(SHIFT, mode=5), shift_row(SHIFT, modules=18), shift_row(SHIFT, forecast=56476934),
            shift_row(SHIFT, mode=6.0), shift_row(SHIFT, modules=True), shift_row(SHIFT, extra=None),
            shift_row(dict(SHIFT, floor=7)), shift_row(dict(SHIFT, requested=137)),
            shift_row(dict(SHIFT, remaining=131)), shift_row(dict(SHIFT, column=0)),
            shift_row(dict(SHIFT, stage=NORMAL["stage"])), shift_row(dict(SHIFT, file="../a.rs")),
            self.final[:-1], self.final.replace('"mode": 6', '"mode": 1, "mode": 6'),
        ]:
            with self.subTest(replacement=replacement), self.assertRaises(ValueError):
                shipping.read(self.original, self.traced.replace(self.final, replacement), mapped)
        for word, replacement in [(shipping.SHIFT_OWNER, shipping.OWNER),
                                  ("218:6:", "219:6:"), ("16 module(s)", "18 module(s)"),
                                  (shipping.CASES["ShiftSim15"], shipping.CASES["Catalog23"]),
                                  ("- ShiftSim15 —", "- Catalog23 —")]:
            for original, traced in [(self.original.replace(word, replacement), self.traced),
                                     (self.original, self.traced.replace(word, replacement))]:
                with self.subTest(word=word), self.assertRaises(ValueError):
                    shipping.read(original, traced, mapped, require_shift=True)
        with self.assertRaises(ValueError):
            shipping.read(self.original, log(True), mapped)
        with self.assertRaises(ValueError):
            shipping.read(log(False), log(True), mapped, require_shift=True)

    def test_only_the_original_archive_replays_without_the_new_panel(self):
        image = self.image
        root = Path(__file__).resolve().parents[2] / "docs/evidence/opt-legacy-20261227/forecast-d57ffc5cb"
        raw = (root / "shipping-image.json").read_bytes()
        revision = json.loads(raw)["revision"]
        trace = (root / "shipping.txt").read_bytes()
        self.assertTrue(image.archived_pair(revision, raw, trace))
        self.assertFalse(image.archived_pair("a" * 40, raw, trace))
        for receipt, observed in [(raw + b" ", trace), (raw, trace + b"\n")]:
            with self.assertRaises(ValueError):
                image.archived_pair(revision, receipt, observed)
        original = (root / "measure.txt").read_text()
        source = b"\n" * 100 + b"    if reserve(Some(budget), bytes) {\n"
        with patch.object(image.catalog, "git", return_value=source):
            data = shipping.read(original, trace.decode(), image.original_site)
        report = json.loads((root / "report.json").read_text())
        self.assertEqual(data, report["shipping"])
        hashes = json.loads((root / "catalog-patch.json").read_bytes())["patch"]
        digest = image.catalog.source_digest(Path(__file__).resolve().parents[2] /
                                             "examples/catalog-scoped-record-successor")
        with patch.object(image.catalog, "source_digest", return_value=digest):
            check = image.catalog.compare(image.catalog.owner(original.encode()), hashes,
                                          root / "catalog-trace.txt", root / "catalog-selected.txt",
                                          live=lambda *args: image.bind_layouts(data, *args))
        self.assertEqual(check, report["test_layout_catalog"])

    def test_scope_and_source_binding(self):
        image = self.image
        root = Path(__file__).resolve().parents[2]
        pin = (root / shipping.SHIFT_OWNER.split(":")[0]).read_bytes()
        source = image.catalog.source_digest(root / "examples" / image.forecasts.SHIFT)
        self.assertEqual(source, image.forecasts.OWNERS[image.forecasts.SHIFT][1])
        for owner, digest, valid in [(pin, source, True), (pin + b" ", source, False),
                                     (pin, "a" * 64, False)]:
            with patch.object(Path, "read_bytes", return_value=owner), \
                    patch.object(image.catalog, "source_digest", return_value=digest):
                if valid:
                    binding = image.shift_binding()
                    self.assertEqual(binding["selector"], shipping.CASES["ShiftSim15"])
                else:
                    with self.assertRaises(ValueError):
                        image.shift_binding()
