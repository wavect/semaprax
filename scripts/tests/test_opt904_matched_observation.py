"""Replay the closed observation rows without building either Rust image."""
import gzip
import json
from pathlib import Path
import runpy
import sys
import tempfile
import unittest
from unittest.mock import patch


SCRIPTS = Path(__file__).resolve().parents[1]
PACKAGE = SCRIPTS / "opt904-matched-observation"
with patch.object(sys, "path", [str(SCRIPTS), *sys.path]):
    RUNNER = runpy.run_path(str(PACKAGE.with_suffix(".py")))
MANIFEST = {**json.loads((PACKAGE / "manifest.json").read_bytes()),
            "fixtures": 1, "records_per_image": 6}
CASE_NAMES = ("full", "exact", "short", "zero", "floor", "hostile")
SOURCE = ('module variant_witness; @id("shape.type") variant Shape {@id("shape.dot") Dot,'
          '@id("shape.box") Box {width:i64,},} @id("main") fn main()->i64 '
          '{match Shape::Box {width:4} {Shape::Dot {}=>0,Shape::Box {width}=>width,}}')


def image_records(image):
    """Use a frozen authored fixture with representative measurements."""
    graph = '{"functions":[{"id":"main"}]}'
    full_paid = 16_384
    cap = 64 << 20
    limits = (cap, full_paid, full_paid - 1, 0, full_paid, cap)
    paid = (full_paid, full_paid, full_paid - 48, 0, full_paid - 48, 8192)
    rows = {}
    old = image["name"] == "old"
    for case, limit, invoice in zip(CASE_NAMES, limits, paid):
        refused = case in ("short", "zero", "floor")
        attack = case == "hostile"
        floor = int(case == "floor")
        size = 0 if case == "zero" else (248 if old else 224)
        requests = [8, 24] if size else []
        acquired = requests[:1] if refused else requests.copy()
        joins, views, arms, finishes = (0, 0, 0, 0) if old or not size else (2, 1, 2, 1)
        units = [204, 202, 183, 220]
        allocated = 1024 if size else 16
        rows[case] = {
            "image_base": image["record_base"], "owning_immediate_old": old,
            **image["record_bindings"],
            "compiler_toolchain_env": None if old else MANIFEST["rust"],
            "required_rust": MANIFEST["rust"],
            "source_sha256": RUNNER["digest"](SOURCE.encode()),
            "source_bytes": len(SOURCE.encode()), "source": SOURCE, "attack": attack, "case": case,
            "accepted_graph_sha256": RUNNER["digest"](graph.encode()),
            "accepted_graph_bytes": len(graph.encode()), "accepted_graph": graph if case == "full" else None,
            "limit": limit, "floor": floor, "paid": invoice, "refused": refused,
            "first_refusal": ({"requested": 64, "remaining": limit - invoice, "floor": floor,
                               "stage": None if case == "zero" else "HirValidation"} if refused else None),
            "diagnostics": [{
                "code": "SPX-H006" if refused else "SPX-H001", "severity": "error",
                "message": "compiler budget refused" if refused else "invalid body ownership",
                "path": None, "span": [0, 4, 1, 1] if attack else None, "help": None,
            }] if attack or refused else [],
            "frame_size": size, "frame_align": 8 if size else 0,
            "requested_capacities": requests, "acquired_capacities": acquired,
            "full_frame_backing": sum(acquired) * size,
            "joins": joins, "variant_views": views, "arm_views": arms, "finishes": finishes,
            "replacement_units": units,
            "replacement_bill": sum(count * unit for count, unit in zip((joins, views, arms, finishes), units)),
            "allocated": allocated, "freed": allocated, "live": 0, "highwater": allocated,
            "physical_within_paid": allocated <= invoice,
            "allocations": 5 if size else 1, "reallocations": int(bool(size)),
            "matched_old_image_required": True, "application_admission_proven": False,
        }
    return rows


def write_log(log, image, rows):
    selector = MANIFEST["selector"]
    lines = [f"\nrunning {image['tests']} tests\n",
             f"test {selector}actual_image_cold_public_caller_invoices_diagnostics_refusals_and_drop ... "]
    lines.extend(RUNNER["MARKER"] + json.dumps(row) + "\n" for row in rows.values())
    lines += ["ok\n", f"test {selector}complete_actual_image_source_and_observer_inverse_refuse_drift ... ok\n"]
    if image["name"] == "old":
        lines += [f"test {selector}complete_immediate_old_method_and_storage_restore_exact_original_source ... ok\n"]
    lines += [f"\ntest result: ok. {image['tests']} passed; 0 failed; 0 ignored; 0 measured; "
              "2413 filtered out; finished in 0.03s\n"]
    log.write_text("".join(lines), encoding="utf-8")


class MatchedObservation(unittest.TestCase):
    def test_both_images_preserve_supported_raw_rows(self):
        groups = []
        with tempfile.TemporaryDirectory() as directory:
            log = Path(directory) / "tests.log"
            for image in MANIFEST["images"]:
                rows = image_records(image)
                write_log(log, image, rows)
                group = RUNNER["read_records"](log, image, MANIFEST)
                self.assertEqual(list(group.values()), [rows])
                self.assertFalse(rows["zero"]["physical_within_paid"])
                groups.append(group)
        RUNNER["compare"](*groups)

    def test_qualification_requires_real_backing_in_each_image(self):
        with tempfile.TemporaryDirectory() as directory:
            log = Path(directory) / "tests.log"
            for image in MANIFEST["images"]:
                rows = image_records(image)
                write_log(log, image, rows)
                self.assertEqual(list(RUNNER["read_records"](log, image, MANIFEST).values()), [rows])
                # Keep the two traces identical and recompute each invoice.
                # Equality alone cannot detect an omitted observation.
                for requested, acquired, message in (
                    ([], [], "missing successful frame backing"),
                    ([0], [0], "zero successful frame capacity"),
                    ([1, 0], [1, 0], "zero successful frame capacity"),
                    ([1, 3], [1], "successful full backing incomplete"),
                ):
                    with self.subTest(image=image["name"], requested=requested, acquired=acquired):
                        for case in ("full", "exact"):
                            row = rows[case]
                            row.update(requested_capacities=requested, acquired_capacities=acquired,
                                       full_frame_backing=sum(acquired) * row["frame_size"])
                        write_log(log, image, rows)
                        with self.assertRaisesRegex(RuntimeError, message):
                            RUNNER["read_records"](log, image, MANIFEST)

    def test_closed_rows_refuse_false_evidence(self):
        image = MANIFEST["images"][0]
        faults = (
            ("full", {"added": 0}, "record fields"),
            ("full", {"owning_immediate_old": 1}, "must be a boolean"),
            ("full", {"allocated": float(1024)}, "must be an unsigned integer"),
            ("hostile", {"paid": -1}, "must be an unsigned integer"),
            ("zero", {"physical_within_paid": True}, "differs from measured bytes"),
            ("zero", {"paid": 1}, "ledger exceeded"),
            ("full", {"frame_align": 3}, "invalid enum layout"),
            ("exact", {"reallocations": 6}, "allocation counters"),
            ("exact", {"requested_capacities": [24, 8]}, "do not follow requests"),
            ("exact", {"full_frame_backing": 1}, "complete frame backing invoice"),
            ("exact", {"replacement_bill": 1}, "replacement invoice"),
            ("exact", {"replacement_units": [201, 202, 183, 220]}, "units changed"),
            ("zero", {"first_refusal": {"requested": 64, "remaining": 1, "floor": 0, "stage": None}},
             "first receipt exceeds"),
            ("hostile", {"limit": 1 << 20}, "hostile boundary"),
            ("hostile", {"accepted_graph": "{}"}, "non-full case carries"),
        )
        with tempfile.TemporaryDirectory() as directory:
            log = Path(directory) / "tests.log"
            for case, updates, message in faults:
                with self.subTest(case=case, updates=updates):
                    rows = image_records(image)
                    rows[case].update(updates)
                    write_log(log, image, rows)
                    with self.assertRaisesRegex(RuntimeError, message):
                        RUNNER["read_records"](log, image, MANIFEST)

    def test_frame_layout_and_exact_trace_are_bound_in_both_images(self):
        with tempfile.TemporaryDirectory() as directory:
            log = Path(directory) / "tests.log"
            for image in MANIFEST["images"]:
                full = image_records(image)["full"]
                size = full["frame_size"]
                # Keep every altered backing and replacement invoice locally
                # consistent so only the missing observation or replay fails.
                faults = (
                    ("short", {"frame_align": 4}, "layout changed"),
                    ("hostile", {"frame_size": size + 8, "full_frame_backing": 32 * (size + 8)},
                     "layout changed"),
                    ("floor", {"frame_size": 0, "frame_align": 0, "full_frame_backing": 0},
                     "before frame work"),
                    ("zero", {"joins": 1, "replacement_bill": full["replacement_units"][0]},
                     "before frame work"),
                    ("exact", {"requested_capacities": [24, 8], "acquired_capacities": [24, 8]},
                     "trace differs: requested_capacities"),
                    ("exact", {"acquired_capacities": [8], "full_frame_backing": 8 * size},
                     "trace differs: acquired_capacities"),
                )
                for case, updates, message in faults:
                    with self.subTest(image=image["name"], case=case, updates=updates):
                        rows = image_records(image)
                        rows[case].update(updates)
                        write_log(log, image, rows)
                        with self.assertRaisesRegex(RuntimeError, message):
                            RUNNER["read_records"](log, image, MANIFEST)
                for role, unit in zip(RUNNER["_ROLES"], full["replacement_units"]):
                    with self.subTest(image=image["name"], role=role):
                        rows = image_records(image)
                        rows["exact"][role] += 1
                        rows["exact"]["replacement_bill"] += unit
                        write_log(log, image, rows)
                        with self.assertRaisesRegex(RuntimeError, f"trace differs: {role}"):
                            RUNNER["read_records"](log, image, MANIFEST)

    def test_layout_is_image_wide_and_early_refusals_do_not_choose_it(self):
        manifest = {**MANIFEST, "fixtures": 2, "records_per_image": 12}
        with tempfile.TemporaryDirectory() as directory:
            log = Path(directory) / "tests.log"
            for image in manifest["images"]:
                rows = image_records(image)
                rows = {"zero": rows.pop("zero"), **rows}
                # Different heap measurements on success are permitted.
                rows["exact"].update(allocated=2048, freed=2048, highwater=2048)
                other = image_records(image)
                source = SOURCE + " "
                for row in other.values():
                    row.update(source=source, source_bytes=len(source.encode()),
                               source_sha256=RUNNER["digest"](source.encode()))
                rows.update({f"other-{case}": row for case, row in other.items()})
                write_log(log, image, rows)
                self.assertEqual(len(RUNNER["read_records"](log, image, manifest)), 2)
                for row in other.values():
                    if row["frame_size"]:
                        row["frame_align"] = 4
                write_log(log, image, rows)
                with self.assertRaisesRegex(RuntimeError, "layout changed"):
                    RUNNER["read_records"](log, image, manifest)

    def test_refusal_diagnostics_keep_all_six_fields_typed(self):
        image = MANIFEST["images"][1]
        with tempfile.TemporaryDirectory() as directory:
            log = Path(directory) / "tests.log"
            for updates, message in (
                ({"span": [0, True, 1, 1]}, "unsigned coordinates"),
                ({"help": []}, "help must be null or text"),
                ({"message": "é" * 2049}, "exceeds observer capacity"),
                ({"code": "SPX-H001"}, "differ from SPX-H006"),
            ):
                with self.subTest(field=next(iter(updates))):
                    rows = image_records(image)
                    rows["short"]["diagnostics"][0].update(updates)
                    write_log(log, image, rows)
                    with self.assertRaisesRegex(RuntimeError, message):
                        RUNNER["read_records"](log, image, MANIFEST)


class OldSourceProof(unittest.TestCase):
    def test_exact_inverse_authenticates_the_whole_original_driver(self):
        digest = RUNNER["digest"]
        path = "validation.rs"
        body = b"result: Option<(ResolvedType, OwnershipMode)>\n" * 5 + b"post\n"
        observer = "// observer\n"
        original = "pre-é\n".encode() + body
        current = "pré\n".encode() + body + observer.encode()
        proof = {
            "path": path, "observer_inverse": "binding.json", "bytes": len(original), "sha256": digest(original),
            **{name: {"start": 0, "end": len(original), "lines": len(original.splitlines()),
                      "sha256": digest(original)} for name in ("driver", "frame")},
        }
        edits = [
            {"start": 2, "end": 4, "current": "é", "before": "e-é"},
            {"start": len(current) - len(observer.encode()), "end": len(current), "current": observer, "before": ""},
        ]
        base_row = {"length": len(current), "sha256": digest(current),
                    "before_length": len(original), "before_sha256": digest(original), "edits": edits}
        eof = {"start": len(current), "end": len(current), "current": "", "before": ""}
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / path).write_bytes(current)

            def bound_proof(row, *, drift=False):
                binding = json.dumps({"rows": {path: row}}).encode()
                (root / proof["observer_inverse"]).write_bytes(binding + (b"\n" if drift else b""))
                image = {"base": "recorded-old", "record_bindings": {"source_binding_sha256": digest(binding)}}
                verify = RUNNER["old_source_proof"]
                with patch.dict(verify.__globals__, {"git": lambda *_: original}):
                    verify(root, root, image, proof)

            bound_proof({**base_row, "edits": [*edits, eof]})
            with self.assertRaisesRegex(RuntimeError, "binding drift"):
                bound_proof(base_row, drift=True)
            controls = (
                ({**base_row, "before_length": len(original) + 1}, "predecessor drift"),
                ({**base_row, "edits": [*edits, {**eof, "start": len(current) + 1, "end": len(current) + 1}]},
                 "invalid inverse byte range"),
                ({**base_row, "edits": [{**eof, "start": 3, "end": 3}, edits[1]]}, "inverse refused"),
                ({**base_row, "edits": list(reversed(edits))}, "invalid inverse byte range"),
                ({**base_row, "edits": [{**edits[0], "current": "xx"}, edits[1]]}, "current bytes differ"),
                ({**base_row, "edits": [{**edits[0], "before": "x"}, edits[1]]}, "changed the complete old driver"),
            )
            for row, message in controls:
                with self.subTest(message=message), self.assertRaisesRegex(RuntimeError, message):
                    bound_proof(row)


class DiagnosticCallsLast(unittest.TestCase):
    """The two moved fixtures can be observed without qualifying the failed pair."""

    def setUp(self):
        self.manifest = json.loads((PACKAGE / "manifest.json").read_bytes())
        self.primary = self.manifest["selector"] + "actual_image_cold_public_caller_invoices_diagnostics_refusals_and_drop"
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.log = Path(directory.name) / "diagnostic.log"

    def observer(self, image):
        patch_bytes = (PACKAGE / image["patch"]["path"]).read_bytes()
        header = b"+++ b/src/hir/validation/lexical_exit/matched_observation.rs\n"
        self.assertEqual(patch_bytes.count(header), 1)
        hunk = patch_bytes.split(header)[1].split(b"diff --git ", 1)[0].splitlines(keepends=True)
        self.assertEqual(hunk[0], f"@@ -0,0 +1,{len(hunk) - 1} @@\n".encode())
        self.assertTrue(all(line.startswith(b"+") for line in hunk[1:]))
        body = b"".join(line[1:] for line in hunk[1:])
        self.assertEqual(RUNNER["digest"](body), image["record_bindings"]["observation_source_sha256"])
        return body

    def test_exact_rotation_and_fixture_bytes_on_both_frozen_observers(self):
        transform = RUNNER["diagnostic_observer"]
        old, current = self.manifest["images"]
        for image, foreign in [(old, current), (current, old)]:
            original = self.observer(image)
            lines = original.splitlines(keepends=True)
            at = next(i for i, line in enumerate(lines) if b'format!("module calls;' in line)
            self.assertIn(b"module variant_witness;", lines[at + 1])
            self.assertIn(b"module generic_guard;", lines[at + 2])
            rotated = transform(original, image)
            self.assertEqual(rotated, b"".join(lines[:at] + lines[at + 1:at + 3] + [lines[at]] + lines[at + 3:]))
            self.assertEqual(RUNNER["digest"](rotated), RUNNER["DIAGNOSTIC_HASHES"][image["name"]])
            for bad in [rotated, original + b" ", original[:-1], self.observer(foreign)]:
                with self.assertRaises(RuntimeError):
                    transform(bad, image)

            # Replay only the three literal format! arguments. Decode all
            # other rows from the frozen source, independent of the runner.
            nested = "0"
            for _ in range(16):
                nested = "match 0 {0=>" + nested + ", _=>0,}"
            values = {"nested": nested, "binary": "(" * 64 + "1" + "+1)" * 64,
                      "calls": "+".join(["f(0)"] * 64)}
            expected = []
            for line in lines[at - 8:at + 3]:
                literal = line.decode().strip().removesuffix(",")
                if literal.startswith("format!("):
                    expected.append(json.loads(literal[len("format!("):-1]).format(**values))
                else:
                    expected.append(json.loads(literal.removesuffix(".to_owned()")))
            self.assertEqual(RUNNER["diagnostic_sources"](), expected[:8] + expected[9:] + [expected[8]])

    def transcript(self, image):
        sources = RUNNER["diagnostic_sources"]()
        rows = []
        for source in sources[:-1]:
            for row in image_records(image).values():
                row.update(source=source, source_bytes=len(source.encode()),
                           source_sha256=RUNNER["digest"](source.encode()),
                           observation_source_sha256=RUNNER["DIAGNOSTIC_HASHES"][image["name"]])
                rows.append(row)
        if image["name"] == "old":
            paid, requested, remaining = 67108842, 48, 22
            reason = "cleanup replay physical reservation exhausted during ordinary plan shared suffix pattern probe"
        else:
            paid, requested, remaining = 67108693, 2536, 171
            reason = "ordinary builder already failed"
        diagnostic = {"code": "SPX-H006", "severity": "error", "span": None, "path": None, "help": None,
                      "message": "cleanup plan for function `main` failed independent replay: " + reason}
        errors = json.dumps([diagnostic], separators=(",", ":"), sort_keys=True)
        panic = (f"assertion `left == right` failed: source={sources[-1]}; diagnostics={errors}; "
                 f"refused=true; paid={paid}; first=Some(ReservationRefusal {{ requested: {requested}, "
                 f"remaining: {remaining}, floor: 0, stage: Some(HirValidation) }})")
        tail = [panic, "  left: 1", " right: 0", "FAILED", "", "failures:", "", "    " + self.primary, "",
                f"test result: FAILED. {image['tests'] - 1} passed; 1 failed; 0 ignored; 0 measured; "
                "2413 filtered out; finished in 0.03s"]
        return rows, tail, diagnostic, paid, requested, remaining

    def write(self, rows, tail):
        lines = [RUNNER["MARKER"] + json.dumps(row) for row in rows]
        lines[0] = f"test {self.primary} ... " + lines[0]
        self.log.write_text("\n".join(lines + tail) + "\n", encoding="utf-8")

    def test_complete_diagnostic_keeps_calls_refusal_and_never_qualifies(self):
        paired = []
        for image in self.manifest["images"]:
            rows, tail, error, paid, requested, remaining = self.transcript(image)
            self.write(rows, tail)
            groups, refusal = RUNNER["read_diagnostic"](self.log, image, self.manifest)
            self.assertEqual(len(groups), 10)
            for row in rows:
                self.assertEqual(groups[row["source_sha256"]][row["case"]], row)
            source = RUNNER["diagnostic_sources"]()[-1]
            self.assertEqual(refusal["source"], source)
            self.assertEqual(refusal["source_sha256"], RUNNER["digest"](source.encode()))
            self.assertEqual(refusal["diagnostics"], [error])
            self.assertEqual((refusal["paid"], refusal["limit"], refusal["floor"]), (paid, 64 << 20, 0))
            self.assertIs(refusal["refused"], True)
            self.assertEqual(refusal["first_refusal"], {"requested": requested, "remaining": remaining,
                                                        "floor": 0, "stage": "HirValidation"})
            paired.append(groups)
            with self.assertRaises(RuntimeError):
                RUNNER["read_records"](self.log, image, self.manifest)
        RUNNER["compare"](*paired)
        for source in RUNNER["diagnostic_sources"]()[8:10]:
            errors = paired[1][RUNNER["digest"](source.encode())]["hostile"]["diagnostics"]
            with patch.dict(errors[0], {"help": "changed between images"}):
                with self.assertRaisesRegex(RuntimeError, "six-field"):
                    RUNNER["compare"](*paired)

    def test_both_readers_reject_ambiguous_records_and_graphs(self):
        for image in self.manifest["images"]:
            for diagnostic in (False, True):
                if diagnostic:
                    rows, tail, *_ = self.transcript(image)
                    reader, manifest = RUNNER["read_diagnostic"], self.manifest
                    self.write(rows, tail)
                else:
                    cases = image_records(image)
                    rows = list(cases.values())
                    reader, manifest = RUNNER["read_records"], MANIFEST
                    write_log(self.log, image, cases)
                reader(self.log, image, manifest)
                original = self.log.read_text(encoding="utf-8")
                # A last-key-wins decoder would keep the legitimate value.
                for field, duplicate in (
                    ('"paid":', '"paid": -1, "paid":'),
                    ('"requested":', r'"reque\u0073ted": 0, "requested":'),
                ):
                    with self.subTest(image=image["name"], diagnostic=diagnostic, field=field):
                        self.assertIn(field, original)
                        self.log.write_text(original.replace(field, duplicate, 1), encoding="utf-8")
                        with self.assertRaisesRegex(RuntimeError, "ambiguous observation JSON"):
                            reader(self.log, image, manifest)

                # Rebind the entire fixture so every graph digest and byte
                # length agrees even though the nested identity is ambiguous.
                graph = r'{"functions":[{"\u0069d":"other","id":"main"}]}'
                for row in rows[:len(CASE_NAMES)]:
                    row.update(accepted_graph_sha256=RUNNER["digest"](graph.encode()),
                               accepted_graph_bytes=len(graph.encode()))
                rows[0]["accepted_graph"] = graph
                if diagnostic:
                    self.write(rows, tail)
                else:
                    write_log(self.log, image, cases)
                with self.subTest(image=image["name"], diagnostic=diagnostic, field="graph"):
                    with self.assertRaisesRegex(RuntimeError, "ambiguous observation JSON"):
                        reader(self.log, image, manifest)

    def test_missing_old_trace_is_diagnostic_only(self):
        for image in self.manifest["images"]:
            rows, tail, *_ = self.transcript(image)
            for row in rows:
                if row["case"] in ("full", "exact"):
                    row.update(requested_capacities=[], acquired_capacities=[], full_frame_backing=0)
            self.write(rows, tail)
            if image["name"] == "old":
                groups, refusal = RUNNER["read_diagnostic"](self.log, image, self.manifest)
                self.assertEqual(len(groups), 10)
                self.assertTrue(refusal["refused"])
                for cases in groups.values():
                    self.assertEqual(cases["full"]["requested_capacities"], [])
            else:
                with self.assertRaisesRegex(RuntimeError, "missing successful frame backing"):
                    RUNNER["read_diagnostic"](self.log, image, self.manifest)

    def test_diagnostic_rejects_drift_in_rows_and_refusal(self):
        for image in self.manifest["images"]:
            rows, tail, _, paid, requested, _ = self.transcript(image)
            panic = tail[0]
            faults = {
                "original prefix only": (rows[:48], tail),
                "swapped fixtures": (rows[:48] + rows[54:] + rows[48:54], tail),
                "duplicate fixture": (rows[:54] + rows[48:54], tail),
                "wrong observer": (rows[:-1] + [{**rows[-1], **image["record_bindings"]}], tail),
                "moved exact trace": (rows[:49] + [{**rows[49], "requested_capacities": [8, 24, 32]}] + rows[50:], tail),
                "missing panic": (rows, tail[1:]),
                "two panics": (rows, [panic] + tail),
                "different source": (rows, [panic.replace("module calls;", "module stale;")] + tail[1:]),
                "wrong diagnostic": (rows, [panic.replace("SPX-H006", "SPX-H007")] + tail[1:]),
                "wrong paid": (rows, [panic.replace(f"paid={paid}", "paid=0")] + tail[1:]),
                "wrong request": (rows, [panic.replace(f"requested: {requested}", "requested: 0")] + tail[1:]),
                "wrong failed test": (rows, tail[:7] + ["    another_test"] + tail[8:]),
                "false success": (rows, tail[:-1] + [f"test result: ok. {image['tests']} passed; 0 failed; "
                                                      "0 ignored; 0 measured; 2413 filtered out"]),
            }
            for label, (bad_rows, bad_tail) in faults.items():
                with self.subTest(image=image["name"], fault=label):
                    self.write(bad_rows, bad_tail)
                    with self.assertRaises(RuntimeError):
                        RUNNER["read_diagnostic"](self.log, image, self.manifest)

    def registered_sources(self):
        with patch.object(sys, "path", [str(SCRIPTS), *sys.path]):
            import opt904_registered as overlay
        self.assertEqual(RUNNER["file_digest"](Path(overlay.__file__)), RUNNER["REGISTERED_SHA"])
        self.assertEqual(RUNNER["file_digest"](PACKAGE / "manifest.json"), overlay.MANIFEST)
        old = self.manifest["images"][0]
        raw = RUNNER["authenticated_file"](PACKAGE, old["patch"])
        # No checkout or Git commands needed. Reconstruct the frozen files
        # from the included predecessors and the literal indexed splices.
        files = {}
        for fragment in raw.split(b"diff --git ")[1:]:
            if b"--- /dev/null\n" in fragment:
                name, body = fragment.split(b"+++ b/", 1)[1].split(b"\n", 1)
                files[name.decode()] = b"".join(line[1:] for line in body.splitlines(True)[1:])
        original = json.loads(files[overlay.BINDING])["rows"]
        for path, row in original.items():
            body, = [v for v in files.values() if RUNNER["digest"](v) == row["before_sha256"]]
            for edit in row["edits"]:
                start = edit["start"]
                end = start + len(edit["before"].encode())
                self.assertEqual(body[start:end], edit["before"].encode())
                body = body[:start] + edit["current"].encode() + body[end:]
            files[path] = body

        changed = overlay.overlay(old, files, RUNNER["diagnostic_observer"])
        return overlay, old, files, original, changed

    def test_registered_old_frame_replay_keeps_duplicate_graph_rejected(self):
        overlay, old, _, _, changed = self.registered_sources()
        bindings = dict(old["record_bindings"],
                        observation_source_sha256=overlay.digest(changed[overlay.OBSERVER]),
                        compiled_primary_source_sha256=overlay.digest(changed[overlay.ROOT]),
                        source_binding_sha256=overlay.digest(changed[overlay.BINDING]))
        image = dict(old, record_bindings=bindings)
        fixture = SCRIPTS.parent / "docs/evidence/opt-legacy-20261227/registered-frame.log.gz"
        with gzip.open(fixture) as stream:
            log = stream.read(507605)
        self.assertEqual(overlay.digest(log), "b166bbe44331969bff33f443fe2d8bdc2b73599d7efb9800e59c2ec47cbcea52")
        self.log.write_bytes(log)
        read = RUNNER["calls_last_records"]
        with self.assertRaisesRegex(RuntimeError, "ambiguous observation JSON"):
            read(self.log, image, self.manifest)
        groups, refusal = read(self.log, image, self.manifest, frame_only=True)
        overlay.compare(groups, refusal, overlay.receipt()["old"])
        for cases in groups.values():
            self.assertNotIn("accepted_graph", cases["full"])
        self.assertEqual(len(groups), 10)
        rows, _ = RUNNER["collect_records"](self.log, 60)
        graph, = [r["accepted_graph"] for r in rows if r["source_sha256"] == RUNNER["REJECTED_SOURCE"]
                  and r["case"] == "full"]
        for other in (graph + " ", graph.replace("ownership_mode", "changed", 1),
                      '{"key":1,"key":2}', '{}'):
            with self.assertRaisesRegex(RuntimeError, "historical graph bytes changed"):
                RUNNER["check_rejected_match_graph"](other)
        with self.assertRaisesRegex(RuntimeError, "registered earlier observer"):
            read(self.log, old, self.manifest, frame_only=True)

    def test_registered_old_overlay_restores_all_predecessors_and_rejects_drift(self):
        overlay, old, files, original, changed = self.registered_sources()
        self.assertEqual(set(changed), {overlay.LEXICAL, overlay.ROOT, overlay.BINDING, overlay.OBSERVER})
        self.assertIn(b"std::any::type_name::<Frame<'static>>()", changed[overlay.ROOT])
        self.assertNotIn(b'ends_with("::validate_expr_iterative_effects::Frame")', changed[overlay.LEXICAL])
        self.assertEqual(changed[overlay.LEXICAL].count(b"report.registered) == Some("), 2)
        self.assertIn(overlay.CONTROL.encode(), changed[overlay.OBSERVER])
        self.assertIn(overlay.digest(changed[overlay.BINDING]).encode(), changed[overlay.OBSERVER])
        for path, row in json.loads(changed[overlay.BINDING])["rows"].items():
            current = changed.get(path, files[path])
            self.assertEqual(overlay.inverse(current, row), overlay.inverse(files[path], original[path]))
            with self.assertRaises(RuntimeError):
                overlay.inverse(current + b" ", row)
        for path in changed:
            with patch.dict(files, {path: files[path] + b" "}), self.assertRaises(RuntimeError):
                overlay.overlay(old, files, RUNNER["diagnostic_observer"])

    def test_registered_old_requires_positive_replay_and_identical_retained_outcomes(self):
        with patch.object(sys, "path", [str(SCRIPTS), *sys.path]):
            import opt904_registered as overlay
        old = self.manifest["images"][0]
        rows, tail, *_ = self.transcript(old)
        image = dict(old, record_bindings={**old["record_bindings"],
                                          "observation_source_sha256": "a" * 64})
        for row in rows:
            row.update(image["record_bindings"])
        self.write(rows, tail)
        groups, refusal = RUNNER["calls_last_records"](self.log, image, self.manifest)
        retained = overlay.receipt()["old"]
        self.assertEqual(refusal, retained["calls64_refusal"])
        self.assertEqual(list(groups), [r["source_sha256"] for r in retained["records"]])
        with patch.dict(rows[0], requested_capacities=[], acquired_capacities=[], full_frame_backing=0), \
                patch.dict(rows[1], requested_capacities=[], acquired_capacities=[], full_frame_backing=0):
            self.write(rows, tail)
            with self.assertRaisesRegex(RuntimeError, "missing successful frame backing"):
                RUNNER["calls_last_records"](self.log, image, self.manifest)
        for requested, acquired in [([0], [0]), ([8, 24], [8]), ([8, 32], [8, 32])]:
            with patch.dict(rows[1], requested_capacities=requested, acquired_capacities=acquired,
                            full_frame_backing=sum(acquired) * rows[1]["frame_size"]):
                self.write(rows, tail)
                with self.assertRaises(RuntimeError):
                    RUNNER["calls_last_records"](self.log, image, self.manifest)
        # Compare only the fields retained in the original compact receipt.
        by_source = {}
        for record in retained["records"]:
            cases = {name: dict(outcome) for name, outcome in record["cases"].items()}
            cases["full"].update(record)
            by_source[record["source_sha256"]] = cases
        overlay.compare(by_source, refusal, retained)
        first = next(iter(by_source.values()))
        for case in CASE_NAMES:
            with patch.dict(first[case], paid=-1), self.assertRaises(RuntimeError):
                overlay.compare(by_source, refusal, retained)
        with self.assertRaises(RuntimeError):
            overlay.compare(by_source, {**refusal, "paid": 0}, retained)
