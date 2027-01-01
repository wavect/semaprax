"""Downstream accounting checks. External records here are fictitious fixtures."""

import copy
from datetime import date
import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import downstream  # noqa: E402

EXAMPLE = HERE.parents[1] / "examples/base64url-project"
INPUTS = ("semaprax.toml", "src/app.spx", "src/codec.spx", "src/tests.spx", "src/web.spx")
TODAY = date(2027, 1, 1)
REVISION = hashlib.sha1(b"fictitious revision").hexdigest()


def pin(label):
    return "sha256:" + hashlib.sha256(label.encode()).hexdigest()


def committed():
    return json.loads((HERE / "downstream.json").read_bytes())


def external(name, **changes):
    entry = {
        "id": name,
        "origin": "external",
        "consent": {
            "status": "approved",
            "approved_on": "2026-12-01",
            "expires_on": "2027-06-01",
        },
        "maintainer": f"{name}-owner",
        "domain": "fictitious",
        "license": "MIT",
        "revision": REVISION,
        "inclusion": "all-sources",
        "targets": ["interpreter", "native"],
        "expected": 7,
        "expected_failures": [],
        "locks": [],
        "files": {"external": [pin(name)]},
    }
    return entry | changes


def report(entry, **results):
    cases = []
    for name in sorted(downstream.CASES):
        result = results.get(name, "passed")
        row = {"case": name, "result": result}
        if name in downstream.TARGETS and result != "unmeasured":
            row["observation"] = "matched" if result == "passed" else "wrong_value"
            row["exit"] = 0
        cases.append(row)
    cases += [{"case": n, "result": r, **({"observation": n.removeprefix("control_")} if r == "passed" else {})} for n, r in downstream.CONTROLS.items()]
    return {
        "schema": downstream.REPORT,
        "authority": "explicit-local-execution",
        "revision": REVISION,
        "revision_attestation": "caller supplied",
        "workload": entry["id"],
        "expected": entry["expected"],
        "sources": {f"f{i}": p for i, p in enumerate(downstream.digests(entry))},
        "tools": {"compiler": pin("compiler"), "node": pin("node")},
        "cases": cases,
        "memory": "fixture",
    }


def account(entries, reports=()):
    corpus = committed()
    corpus["entries"] = corpus["entries"] + entries
    return downstream.account(corpus, list(reports), TODAY, REVISION)


class Downstream(unittest.TestCase):
    def refused(self, entries, reports=(), code=""):
        with self.assertRaises(downstream.Refusal) as caught:
            account(entries, reports)
        self.assertTrue(str(caught.exception).startswith(code), str(caught.exception))
        return str(caught.exception)

    def test_committed_corpus_is_current_and_has_no_external_coverage(self):
        corpus = committed()
        self.assertEqual([e["origin"] for e in corpus["entries"]], ["first-party", "first-party"])
        live = [downstream_digest(EXAMPLE / name) for name in INPUTS]
        self.assertCountEqual(downstream.digests(corpus["entries"][0]), live)
        result = downstream.account(corpus, [], TODAY)
        self.assertEqual(result["files"]["declared"]["unique"]["external"], 0)
        self.assertEqual(sum(result["files"]["checked"]["unique"].values()), 0)
        self.assertEqual(
            result["independent"], {"goal": 8, "declared": 0, "measured": 0, "remaining": 8}
        )
        self.assertEqual(result["statuses"]["missing"], 2)

    def test_bundled_pipeline_report_is_measured_but_not_independent(self):
        corpus = committed()
        report = json.loads((HERE / "pipeline-macos.json").read_bytes())
        result = downstream.account(corpus, [report], TODAY, report["revision"])
        self.assertEqual(result["statuses"]["measured"], 1)
        self.assertEqual(result["entries"][-1]["outcome"], "as-expected")
        self.assertEqual(result["files"]["checked"]["unique"]["first-party"], 2)
        self.assertEqual(result["files"]["checked"]["unique"]["fixture"], 1)
        self.assertEqual(result["independent"]["measured"], 0)

    def test_real_workload_report_is_consumed(self):
        """Run the #3984 producer with a stub compiler that refuses everything."""
        entry = committed()["entries"][0]
        with tempfile.TemporaryDirectory() as name:
            work = Path(name).resolve()
            project, scratch = work / "project", work / "scratch"
            scratch.mkdir()
            pins = {}
            for item in INPUTS:
                target = project / item
                target.parent.mkdir(parents=True, exist_ok=True)
                target.write_bytes((EXAMPLE / item).read_bytes())
                pins[item] = downstream_digest(target)
            manifest = project / "workload.json"
            manifest.write_text(
                json.dumps({"name": entry["id"], "expected": entry["expected"], "files": pins})
            )
            compiler = work / "stub"
            compiler.write_text("#!/bin/sh\nexit 3\n")
            compiler.chmod(0o700)
            command = [sys.executable, "-IB", str(HERE / "application_workload.py")]
            command += ["--compiler", str(compiler), "--revision", REVISION]
            command += ["--scratch", str(scratch), "--workload", str(manifest), "--execute"]
            made = subprocess.run(command, capture_output=True, timeout=60)
            self.assertEqual(made.returncode, 1, made.stderr)
            saved = work / "report.json"
            saved.write_bytes(made.stdout)
            command = [sys.executable, "-IB", str(HERE / "downstream.py")]
            command += ["--as-of", "2027-01-01", "--revision", REVISION]
            done = subprocess.run(
                command + ["--report", str(saved)], capture_output=True, timeout=60
            )
        self.assertEqual(done.returncode, 0, done.stderr)
        result = json.loads(done.stdout)
        row = result["entries"][0]
        # Node was not supplied, so the declared Wasm target stays unmeasured.
        self.assertEqual((row["status"], row["reason"]), ("blocked", "unmeasured-cases"))
        self.assertEqual(row["unmeasured_cases"], ["wasm"])
        self.assertIn("interpreter", row["failed_cases"])
        self.assertEqual(result["independent"]["measured"], 0)

    def test_copies_and_shared_owners_do_not_inflate_counts(self):
        shipped = downstream.digests(committed()["entries"][0])[0]
        one = external("one", files={"external": [pin("one"), shipped], "vendored": [pin("v")]})
        copied = external("copy", files={"external": [pin("one")]})
        sibling = external("sibling", maintainer="ONE-owner")
        entries = [one, copied, sibling]
        result = account(entries, [report(e) for e in entries])
        self.assertEqual(result["files"]["declared"]["unique"]["external"], 2)
        self.assertEqual(result["files"]["declared"]["duplicates"], 2)
        self.assertEqual(result["files"]["checked"]["unique"]["external"], 2)
        self.assertEqual(result["files"]["checked"]["unique"]["first-party"], 1)
        self.assertEqual(result["independent"]["measured"], 1)
        self.assertEqual(result["independent"]["remaining"], 7)

    def test_unmeasured_first_party_copy_never_counts_as_independent(self):
        shipped = downstream.digests(committed()["entries"][0])[0]
        copied = external("copy", files={"external": [shipped]})
        result = account([copied], [report(copied)])
        self.assertEqual(result["files"]["checked"]["unique"]["external"], 0)
        self.assertEqual(result["independent"]["measured"], 0)

    def test_withheld_and_stale_entries_stay_visible_but_uncounted(self):
        old = external("old")
        old["consent"] |= {"expires_on": "2027-01-01"}
        entries = [
            {"id": "gone", "origin": "external", "consent": {"status": "revoked"}},
            {"id": "asked", "origin": "external", "consent": {"status": "pending"}},
            old,
            external("silent"),
        ]
        result = account(entries, [report(old)])
        rows = {row["id"]: (row["status"], row["reason"]) for row in result["entries"]}
        self.assertEqual(rows["gone"], ("excluded", "consent-revoked"))
        self.assertEqual(rows["asked"], ("blocked", "consent-pending"))
        self.assertEqual(rows["old"], ("excluded", "consent-stale"))
        self.assertEqual(rows["silent"], ("missing", "no-report"))
        self.assertEqual(result["files"]["declared"]["unique"]["external"], 1)
        self.assertEqual(result["independent"]["measured"], 0)

    def test_drift_and_failures(self):
        entry = external("app")
        for field, value in (
            ("sources", {"f0": pin("drift")}),
            ("expected", 8),
            ("revision", "0" * 40),
        ):
            stale = report(entry) | {field: value}
            row = account([entry], [stale])["entries"][-1]
            self.assertEqual(row["reason"], "stale-report", field)
        row = account([entry], [report(entry, native="failed")])["entries"][-1]
        self.assertEqual((row["outcome"], row["route_to"]), ("unexpected", "app-owner"))
        # An undeclared target does not affect the outcome.
        row = account([entry], [report(entry, wasm="failed")])["entries"][-1]
        self.assertEqual(row["outcome"], "as-expected")
        known = external("app", expected_failures=["native"])
        row = account([known], [report(known, native="failed")])["entries"][-1]
        self.assertEqual((row["outcome"], row["failed_cases"]), ("as-expected", ["native"]))

    def test_hostile_entries_are_refused_without_echo(self):
        secret = "/Users/private/secret"
        cases = [
            ({"maintainer": secret}, "fields"),
            ({"domain": "https://example.invalid"}, "fields"),
            ({"note": secret}, "fields"),
            ({"maintainer": "Wavect"}, "origin"),
            ({"revision": None}, "fields"),
            ({"revision": "main"}, "fields"),
            ({"expected": True}, "fields"),
            ({"targets": [["native"]]}, "fields"),
            ({"files": {"external": [secret]}}, "files"),
            ({"files": {"first-party": [pin("x")]}}, "files"),
            ({"files": {"external": [pin("x")] * 257}}, "files"),
            ({"locks": [pin("absent")]}, "fields"),
            ({"consent": {"status": "approved"}}, "fields"),
            ({"consent": {"status": "first-party"}}, "fields"),
            ({"consent": {"status": "revoked"}}, "consent"),
            ({"id": "base64url"}, "duplicate"),
        ]
        for changes, code in cases:
            with self.subTest(changes=list(changes), code=code):
                self.assertNotIn(secret, self.refused([external("app", **changes)], code=code))
        for start, end in (("2027-01-02", "2027-06-01"), ("2026-01-01", "2028-01-01")):
            consent = {"status": "approved", "approved_on": start, "expires_on": end}
            self.refused([external("app", consent=consent)], code="consent")

    def test_hostile_reports_are_refused(self):
        entry = external("app")
        good = report(entry)
        for field, value in (
            ("schema", "semaprax.application-workload.v2"),
            ("authority", "signed"),
            ("workload", "unknown"),
            ("tools", {}),
            ("cases", good["cases"][1:]),
            ("cases", good["cases"] + good["cases"][:1]),
        ):
            with self.subTest(field=field):
                self.refused([entry], [good | {field: value}], "report")
        false_pass = copy.deepcopy(good)
        for row in false_pass["cases"]:
            if row["case"] == "native":
                row["observation"] = "crash"
        self.refused([entry], [false_pass], "report")
        broken = copy.deepcopy(good)
        for row in broken["cases"]:
            if row["case"] == "control_crash":
                row["result"] = "failed"
        self.refused([entry], [broken], "report")
        no_node = copy.deepcopy(good)
        del no_node["tools"]["node"]
        self.refused([entry], [no_node], "report")
        no_build = copy.deepcopy(good)
        no_build["cases"] = [row for row in no_build["cases"] if row["case"] != "wasm_build"]
        self.refused([entry], [no_build], "report")
        false_control = copy.deepcopy(good)
        for row in false_control["cases"]:
            if row["case"] == "control_crash":
                row["observation"] = "matched"
        self.refused([entry], [false_control], "report")
        self.refused([entry], [good, good], "duplicate")
        other = external("other")
        mixed = report(other) | {"tools": {"compiler": pin("another compiler")}}
        self.refused([entry, other], [good, mixed], "report")

    def test_command_refuses_duplicate_keys(self):
        with tempfile.TemporaryDirectory() as name:
            path = Path(name) / "corpus.json"
            path.write_text('{"schema":"a","schema":"b"}')
            command = [sys.executable, "-IB", str(HERE / "downstream.py")]
            done = subprocess.run(
                command + ["--as-of", "2027-01-01", "--corpus", str(path)],
                capture_output=True,
                timeout=30,
            )
        self.assertEqual((done.returncode, done.stdout), (2, b""))
        self.assertIn(b"refused: duplicate", done.stderr)


def downstream_digest(path):
    return "sha256:" + hashlib.sha256(path.read_bytes()).hexdigest()


if __name__ == "__main__":
    unittest.main()
