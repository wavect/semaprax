"""Replay the closed observation rows without building either Rust image."""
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
