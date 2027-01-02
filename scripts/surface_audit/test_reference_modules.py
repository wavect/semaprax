import copy
from pathlib import Path
import re
import subprocess
import sys
import unittest

import audit
import reference_modules as ref

# Counts quoted from the v1.10.0 stability page. None means it states no count.
CITED = {
    "std/io": (221, 28),
    "std/list": (126, 21),
    "std/string": (106, 20),
    "std/result": (65, None),
    "std/option": (57, None),
    "std/json": (34, None),
    "std/bytes": (29, None),
    "std/fs": (20, None),
    "std/env": (12, None),
    "std/array": (11, 4),
    "std/math": (8, None),
    "std/map": (7, None),
    "std/clock": (6, None),
    "std/rand": (5, None),
    "std/iter": (4, None),
    "std/datetime": (4, None),
    "std/set": (3, 1),
}


class ReferenceModules(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.inventory = audit.parse(ref.INVENTORY.read_bytes())
        cls.result = ref.report(cls.inventory)
        cls.rows = {row["reference"]: row for row in cls.result["rows"]}

    def refuse(self, change, message):
        changed = copy.deepcopy(self.inventory)
        change({row["reference"]: row for row in changed["rows"]}, changed)
        with self.assertRaisesRegex(ValueError, message):
            ref.report(changed)

    def test_reference_counts_are_the_cited_ones(self):
        cited = {
            name: (
                row["reference_evidence"]["examples"],
                row["reference_evidence"]["benchmarks"],
            )
            for name, row in self.rows.items()
        }
        self.assertEqual(cited, CITED)

    def test_status_and_targets_come_from_the_catalog(self):
        catalog = audit.parse(audit.CATALOG.read_bytes())
        live = {module["module"]: module for module in catalog["modules"]}
        for row in self.rows.values():
            for entry in row["modules"]:
                module = live[entry["module"]]
                self.assertEqual(entry["status"], module["status"])
                self.assertEqual(entry["declared_targets"], module["targets"])
        self.assertFalse(self.result["executed"])

    def test_missing_packages_and_examples_stay_visible(self):
        compiler = {n for n, row in self.rows.items() if row["route"] == "compiler"}
        self.assertEqual(compiler, {"std/result", "std/map", "std/iter", "std/set"})
        bare = {n for n, row in self.rows.items() if not row["example_files"]}
        self.assertEqual(bare, set())
        self.assertEqual(self.rows["std/set"]["example_files"], ["scripts/surface_audit/set-example.spx"])
        for name in compiler:
            self.assertEqual(self.rows[name]["importing_example_files"], 0)

    def test_examples_do_not_count_comment_or_text_as_calls(self):
        code = ref.code_text('// map_set(x)\nlet text = "map_set(x)"; /* map_set(x) */')
        self.assertFalse(ref.calls(code, "map_set"))
        self.assertTrue(ref.calls(ref.code_text('map_set<i64, i64>(m, 1, 2)'), "map_set"))

    def test_drift_is_refused(self):
        def unknown_id(rows, _):
            rows["std/option"]["operations"][0]["ids"][0] = "std.option.absent"

        def unknown_builtin(rows, _):
            rows["std/set"]["operations"][0]["builtins"][0] = "set_absent_operation"

        def unrelated_example(rows, _):
            rows["std/option"]["example_files"] = ["std/time/src/examples.spx"]

        def missing_owner(rows, _):
            rows["std/fs"]["gaps"][0]["owner"] = "docs/ABSENT-OWNER.md"

        def escaping_owner(rows, _):
            rows["std/fs"]["gaps"][0]["owner"] = "../outside.md"

        def no_gaps(rows, _):
            rows["std/fs"]["gaps"] = []

        def dropped_row(_, changed):
            changed["rows"].pop()

        def altered_count(rows, _):
            rows["std/io"]["examples"] = 222

        def invented_module(rows, _):
            rows["std/io"]["reference"] = "std/invented"

        def altered_version(_, changed):
            changed["reference"]["version"] = "v0.0.0"

        def consumer_gap(_, changed):
            del changed["consumer"]["uses"]["std/set"]

        def consumer_unlisted(_, changed):
            changed["consumer"]["uses"]["std/fs"] = ["fs_absent"]

        def consumer_uncalled(_, changed):
            changed["consumer"]["uses"]["std/fs"] = ["std.fs.read"]

        for change, message in (
            (consumer_gap, "every reference module"),
            (consumer_unlisted, "std/fs: unlisted fs_absent"),
            (consumer_uncalled, "std/fs: not called std.fs.read"),
            (unknown_id, "unknown ID"),
            (unknown_builtin, "undocumented builtin"),
            (unrelated_example, "mentions no listed operation call"),
            (missing_owner, "missing file"),
            (escaping_owner, "leaves checkout"),
            (no_gaps, "gaps must be stated"),
            (dropped_row, "17 distinct modules"),
            (invented_module, "17 distinct modules"),
            (altered_count, "reference counts changed"),
            (altered_version, "reference identity"),
        ):
            with self.subTest(change=change.__name__):
                self.refuse(change, message)

    def test_application_drift_is_refused(self):
        original = audit.parse(ref.APPLICATION_INVENTORY.read_bytes())

        changed = copy.deepcopy(original)
        inspector = next(a for a in changed["applications"] if a["path"].endswith("/release-inspector"))
        operation = next(op for op in inspector["operations"] if "library" in op)
        operation["library"][0] = "std.crypto.hmac_sha256"
        with self.assertRaisesRegex(ValueError, "missing library call"):
            ref.report(self.inventory, application_inventory=changed)

        def missing_id(app):
            app["operations"][0]["ids"][0] = "fieldwork.absent"

        def declared_not_called(app):
            app["operations"][2]["calls"] = ["outbox_slot_absent"]

        def missing_hook(app):
            app["operations"][5]["functions"] = ["observation_absent"]

        def stale_limit(app):
            app["limits"][0]["quote"] = "At most nine entries wait."

        def no_limits(app):
            app["limits"] = []

        def no_open_evidence(app):
            del app["open_evidence"]

        def foreign_source(app):
            app["operations"][0]["source"] = "std/time/src/examples.spx"

        def renamed(app):
            app["path"] = "examples/other"

        for change, message in (
            (missing_id, "ids not found: fieldwork.absent"),
            (declared_not_called, "calls not found"),
            (missing_hook, "functions not found"),
            (stale_limit, "limits quote not found: At most nine entries wait"),
            (no_limits, "limits must be stated"),
            (no_open_evidence, "open_evidence must be stated"),
            (foreign_source, "source outside application"),
            (renamed, "reference applications"),
        ):
            with self.subTest(change=change.__name__):
                changed = copy.deepcopy(original)
                change(changed["applications"][0])
                with self.assertRaisesRegex(ValueError, message):
                    ref.report(self.inventory, application_inventory=changed)
        pattern = ref.APPLICATION_PATTERNS["calls"].format("staff")
        self.assertIsNone(re.search(pattern, "fn staff(role: Role)"))
        self.assertIsNotNone(re.search(pattern, "if staff(role) {"))

    def test_missing_quotations_are_refused_in_every_application(self):
        original = audit.parse(ref.APPLICATION_INVENTORY.read_bytes())
        _, index = ref.find_library.inventory(audit.CATALOG.read_bytes())
        # The unchanged inventory passes, so each refusal below is the edit's.
        ref.applications(original, index)
        for position, app in enumerate(original["applications"]):
            for group in ref.APPLICATION_QUOTES:
                for quote in ("This sentence is in no application source.", " "):
                    with self.subTest(app=app["path"], group=group, quote=quote):
                        changed = copy.deepcopy(original)
                        changed["applications"][position][group][-1]["quote"] = quote
                        message = re.escape(
                            "{}: {} quote not found: {}".format(
                                app["path"], group, quote.strip()
                            )
                        )
                        with self.assertRaisesRegex(ValueError, message):
                            ref.applications(changed, index)

        # The two claims that went stale in #4244.
        for suffix, group, quote in (
            ("/support-desk", "measurements", "296 HTTP requests passed in 3.412 seconds."),
            ("/release-inspector", "limits", "Entry names inside a `tar.gz` are not inspected"),
        ):
            with self.subTest(quote=quote):
                changed = copy.deepcopy(original)
                app = next(a for a in changed["applications"] if a["path"].endswith(suffix))
                app[group][0]["quote"] = quote
                with self.assertRaisesRegex(ValueError, re.escape("quote not found: " + quote)):
                    ref.applications(changed, index)

    def test_checked_in_application_section_is_current(self):
        def section(text):
            return text.split("\n## Applications\n", 1)[1].split("\n## Limits\n", 1)[0]

        saved = audit.ROOT / ref.REPORT_DIRECTORY / "REFERENCE-COVERAGE.md"
        self.assertEqual(
            section(saved.read_text(encoding="utf-8")),
            section(ref.markdown(self.result).decode()),
            "regenerate REFERENCE-COVERAGE.md; see REFERENCE_MODULES.md",
        )

    def test_markdown_matches_the_report_and_links_resolve(self):
        text = ref.markdown(self.result).decode()
        for name, row in self.rows.items():
            self.assertIn("\n### " + name + "\n", text)
            for entry in row["modules"]:
                self.assertIn(
                    "- Package `{module}` is {status} under ".format(**entry), text
                )
            for gap in row["gaps"]:
                self.assertIn("- **Gap** — " + gap["missing"], text)
        for entry in self.result["applications"]:
            for group, title in ref.APPLICATION_QUOTES.items():
                for cited in entry[group]:
                    self.assertIn('- **{}** — "{}" ('.format(title, cited["quote"]), text)
        directory = audit.ROOT / ref.REPORT_DIRECTORY
        links = [t for t in re.findall(r"\]\(([^)]+)\)", text) if "://" not in t]
        self.assertTrue(links)
        for target in set(links):
            self.assertTrue((directory / target).is_file(), target)

    def test_command_line(self):
        tool = str(Path(ref.__file__).resolve())

        def run(*args):
            return subprocess.run(
                [sys.executable, "-I", "-B", tool, *args],
                capture_output=True,
                timeout=60,
            )

        reply = run("std/map", "--json")
        self.assertEqual(reply.returncode, 0, reply.stderr)
        self.assertEqual(audit.parse(reply.stdout)["rows"], [self.rows["std/map"]])
        reply = run("--workflow", "error")
        self.assertEqual(reply.returncode, 0, reply.stderr)
        self.assertIn(b"std/result  [error]", reply.stdout)
        self.assertNotIn(b"std/map", reply.stdout)
        reply = run("--markdown")
        self.assertEqual(reply.returncode, 0, reply.stderr)
        self.assertEqual(reply.stdout, ref.markdown(self.result))
        self.assertEqual(run("--json", "--markdown").returncode, 2)
        reply = run("--help")
        self.assertEqual(reply.returncode, 0, reply.stderr)
        for row in self.rows.values():
            line = "  {}: {}\n".format(row["reference"], ref.scope(row))
            self.assertIn(line.encode(), reply.stdout)
        for path in ref.APPLICATIONS:
            self.assertIn(path.encode(), reply.stdout)
        reply = run("std/absent")
        self.assertEqual((reply.returncode, reply.stdout), (2, b""))
        self.assertIn(b"unknown reference module", reply.stderr)


if __name__ == "__main__":
    unittest.main()
