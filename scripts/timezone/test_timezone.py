"""Named-zone generator regression: parser, refusals, zoneinfo oracle, targets.

The synthetic zones below reproduce the rules the demo cases need. Set
TZIF_FILES and TZDB_VERSION to repeat the checks on real pinned files, and SPX,
NODE and TMPDIR to run the generated module on every target.
"""

from datetime import datetime, timedelta, timezone
import io
import json
import os
from pathlib import Path
import re
import shutil
import struct
import subprocess
import tempfile
import unittest
from unittest import mock
from zoneinfo import ZoneInfo

import generate
from tzif import DAY, ZoneError, epoch_day, parse

HERE = Path(__file__).resolve().parent
CASES = HERE / "demo_cases.json"
SPX = os.environ.get("SPX", "")
TMPDIR = os.environ.get("TMPDIR", "")
NODE = os.environ.get("NODE") or shutil.which("node") or ""
TZIF_FILES = [part for part in os.environ.get("TZIF_FILES", "").split(";") if part]
TZDB_VERSION = os.environ.get("TZDB_VERSION", "")
TOOLS = all(p and Path(p).is_absolute() for p in (SPX, TMPDIR, NODE))
YEARS = "2016..2026"
START = epoch_day(2016, 1, 1) * DAY - DAY
END = epoch_day(2027, 1, 1) * DAY + DAY
EPOCH = datetime(1970, 1, 1)
PROBE = """import {readFile} from 'node:fs/promises';
import {instantiateBytes, semanticStatus} from './semaprax.js';
const {instance} = await instantiateBytes(await readFile('./app.wasm'));
let result;
try { result = String(instance.exports.semaprax_main()); }
catch (error) {
  if (semanticStatus(error) === null) throw error;
  result = 'refused';
}
console.log(result);
"""


def utc(*fields):
    return int(datetime(*fields, tzinfo=timezone.utc).timestamp())


def tzif(transitions, types, footer, version=b"2", leap=0):
    """Encode a version 2+ file with the minimal legacy block."""
    names, ttinfo = b"", b""
    for offset, dst, name in types:
        ttinfo += struct.pack(">iBB", offset, dst, len(names))
        names += name.encode() + b"\0"

    def header(*counts):
        return b"TZif" + version + bytes(15) + struct.pack(">6I", *counts)

    return b"".join(
        [
            header(0, 0, 0, 0, 1, 1) + bytes(7),
            header(0, 0, leap, len(transitions), len(types), len(names)),
            *(struct.pack(">q", instant) for instant, _ in transitions),
            bytes(index for _, index in transitions),
            ttinfo + names + bytes(12 * leap),
            b"\n" + footer.encode() + b"\n",
        ]
    )


EST = [(-18000, 0, "EST"), (-14400, 1, "EDT")]
SYNTHETIC = {
    "America/New_York": tzif(
        [(utc(2007, 11, 4, 6), 0)], EST, "EST5EDT,M3.2.0,M11.1.0"
    ),
    "Australia/Lord_Howe": tzif(
        [(utc(2008, 4, 5, 15), 0)],
        [(37800, 0, "+1030"), (39600, 1, "+11")],
        "<+1030>-10:30<+11>-11,M10.1.0,M4.1.0",
    ),
    "America/Sao_Paulo": tzif(
        [
            (utc(2017, 10, 15, 3), 1),
            (utc(2018, 2, 18, 2), 0),
            (utc(2018, 11, 4, 3), 1),
            (utc(2019, 2, 17, 2), 0),
        ],
        [(-10800, 0, "-03"), (-7200, 1, "-02")],
        "<-03>3",
    ),
    "Asia/Kathmandu": tzif(
        [(utc(1985, 12, 31, 18, 30), 1)],
        [(19800, 0, "+0530"), (20700, 0, "+0545")],
        "<+0545>-5:45",
    ),
}


def build(zones, version="2026a", cases=None, years=YEARS, module="app.zones"):
    pins = generate.make_pins(version, zones)
    return generate.generate(module, years, pins, zones, cases)


def demo_cases():
    return json.loads(CASES.read_text())


def evaluate(tree, value):
    """Walk a generated decision tree without the SEMAPRAX toolchain."""
    while match := re.match(r"if value < (-?\d+) \{ ", tree):
        depth, at = 1, match.end()
        while depth:
            depth += {"{": 1, "}": -1}.get(tree[at], 0)
            at += 1
        low = tree[match.end() : at - 2]
        high = tree[at + len(" else { ") : -2]
        tree = low if value < int(match[1]) else high
    return int(tree)


def compare_with_oracle(test, name, data):
    """Compare every boundary exactly, and every day as a completeness check."""
    window = parse(data).window(START, END)
    trees = generate.tables(window)
    oracle = ZoneInfo.from_file(io.BytesIO(data), key=name)

    def offset(moment):
        return int(moment.utcoffset().total_seconds())

    instants = set(range(START, END, DAY // 2))
    locals_ = set(range(START + DAY, END - DAY, DAY // 2))
    before = window.initial
    for instant, after in window.changes:
        instants |= {instant - 1, instant, instant + 1}
        low, high = instant + min(before, after), instant + max(before, after)
        locals_ |= {low - 1, low, (low + high) // 2, high - 1, high}
        before = after
    for instant in instants:
        moment = datetime.fromtimestamp(0, timezone.utc) + timedelta(seconds=instant)
        expected = offset(moment.astimezone(oracle))
        test.assertEqual(evaluate(trees["rules_at"], instant), expected, instant)
    for local in locals_:
        wall = (EPOCH + timedelta(seconds=local)).replace(tzinfo=oracle)
        for fold, table in enumerate(("rules_before", "rules_after")):
            expected = offset(wall.replace(fold=fold))
            test.assertEqual(evaluate(trees[table], local), expected, (local, fold))


class Generator(unittest.TestCase):
    def test_synthetic_rules_match_zoneinfo(self):
        for name, data in SYNTHETIC.items():
            with self.subTest(zone=name):
                compare_with_oracle(self, name, data)

    def test_footer_rules(self):
        permanent = tzif([], EST, "XXX3EDT4,0/0,J365/23")
        window = parse(permanent).window(START, END)
        self.assertEqual((window.initial, window.changes), (-14400, ()))
        # Negative DST: winter time is the DST half of the Irish rule.
        dublin = tzif(
            [(utc(2015, 10, 25, 1), 1)],
            [(3600, 0, "IST"), (0, 1, "GMT")],
            "IST-1GMT0,M10.5.0,M3.5.0/1",
        )
        compare_with_oracle(self, "Europe/Dublin", dublin)

    def test_output_is_deterministic_and_bound_to_its_inputs(self):
        source, manifest = build(SYNTHETIC)
        again, same = build(dict(sorted(SYNTHETIC.items(), reverse=True)))
        self.assertEqual((source, manifest), (again, same))
        self.assertEqual(manifest["source_sha256"], generate.sha256(source.encode()))
        self.assertNotIn("{{", source)
        self.assertNotIn("fn main", source)
        _, later = build(SYNTHETIC, version="2026b")
        self.assertNotEqual(manifest["rules_identity"], later["rules_identity"])
        _, shorter = build(SYNTHETIC, years="2016..2025")
        self.assertNotEqual(manifest["rules_identity"], shorter["rules_identity"])
        _, single = build({"Asia/Kathmandu": SYNTHETIC["Asia/Kathmandu"]})
        self.assertEqual(
            single["zones"]["Asia/Kathmandu"]["key"],
            manifest["zones"]["Asia/Kathmandu"]["key"],
        )

    def test_corrupt_or_unsupported_data_is_refused(self):
        good = SYNTHETIC["America/New_York"]
        old = [(utc(2007, 11, 4, 6), 0)]
        refused = {
            "not a TZif": b"",
            "truncated": good[:100],
            "version": good[:4] + b"9" + good[5:],
            "footer": good + b"x",
            "leap-second": tzif(old, EST, "EST5", leap=1),
            "unknown local time type": tzif([(0, 2)], EST, "EST5"),
            "ascending": tzif([(5, 0), (5, 1)], EST, "EST5"),
            "contradicts": tzif(old, EST, "CST6"),
            "POSIX": tzif(old, EST, "EST5EDT,M3.2"),
            "no DST dates": tzif(old, EST, "EST5EDT"),
            "month rule": tzif(old, EST, "EST5EDT,M13.2.0,M11.1.0"),
        }
        for message, data in refused.items():
            with self.subTest(message), self.assertRaisesRegex(ZoneError, message):
                parse(data)

    def test_missing_rule_coverage_is_refused(self):
        old = [(utc(2007, 11, 4, 6), 0)]
        unspecified = [(0, 0, "-00"), *EST]
        late = [(utc(2020, 1, 1), 1)]
        for data in (
            tzif(old, EST, ""),
            tzif(late, unspecified, "EST5"),
            tzif([], [(0, 0, "-00")], "<-00>0"),
        ):
            with self.assertRaisesRegex(ZoneError, "insufficient rule coverage"):
                parse(data).window(START, END)

    def test_transitions_that_overlap_locally_are_refused(self):
        first = utc(2020, 1, 1)
        data = tzif([(first, 1), (first + 600, 0)], EST, "EST5")
        with self.assertRaisesRegex(ZoneError, "too close"):
            build({"Test/Overlap": data})

    def test_pin_and_request_mismatches_are_refused(self):
        name = "Asia/Kathmandu"
        zones = {name: SYNTHETIC[name]}

        def attempt(message, years=YEARS, supplied=zones, **change):
            pins = generate.make_pins("2026a", zones)
            pins["zones"][name].update(change)
            with self.assertRaisesRegex(ZoneError, message):
                generate.generate("app.zones", years, pins, supplied)

        attempt("SHA-256 mismatch", sha256="0" * 64)
        attempt("key mismatch", key=1)
        attempt("differ", supplied=SYNTHETIC)
        attempt("ascend", years="2026..2016")
        attempt("ascend", years="1900..2026")
        attempt("years must look", years="2016-2026")
        cases = demo_cases()
        with self.assertRaisesRegex(ZoneError, "unknown zone"):
            build(zones, cases=cases)

    def test_command_writes_new_files_from_explicit_paths(self):
        with tempfile.TemporaryDirectory() as work:
            root = Path(work)
            operands = []
            for name, data in SYNTHETIC.items():
                path = root / name.replace("/", "_")
                path.write_bytes(data)
                operands += ["--zone", f"{name}={path}"]
            pins = str(root / "pins.json")
            command = ["pin", "--tzdb-version", "2026a", "--output", pins]
            self.assertEqual(generate.main(command + operands), 0)
            outputs = []
            for number, order in enumerate((operands, operands[6:] + operands[:6])):
                out = root / f"zones{number}.spx"
                command = ["generate", "--pins", pins, "--years", YEARS]
                command += ["--output", str(out), "--manifest", f"{out}.json"]
                self.assertEqual(generate.main(command + order), 0)
                outputs.append((out.read_bytes(), Path(f"{out}.json").read_bytes()))
            self.assertEqual(outputs[0], outputs[1])
            with mock.patch("sys.stderr", io.StringIO()):
                self.assertEqual(generate.main(command + order), 1)
            self.assertEqual(out.read_bytes(), outputs[1][0])


def oracle_cases(zones):
    """Instant cases on both sides of changes, with zoneinfo as the authority."""
    sides = []
    for name, data in zones.items():
        oracle = ZoneInfo.from_file(io.BytesIO(data), key=name)
        changes = parse(data).window(START, END).changes
        # The last few changes per zone keep the module within the case limit.
        for instant, _ in changes[-(generate.MAX_CASES // 2 // len(zones)) :]:
            for side in (instant - 1, instant):
                moment = datetime.fromtimestamp(side, timezone.utc)
                local = moment.astimezone(oracle).replace(tzinfo=None)
                if 2016 <= local.year <= 2026:
                    sides.append(
                        {
                            "zone": name,
                            "instant": moment.strftime("%Y-%m-%dT%H:%M:%SZ"),
                            "local": local.isoformat(timespec="seconds"),
                        }
                    )
    return {"schema": generate.CASES_SCHEMA, "local": [], "instants": sides}


class Targets:
    """Shared checks that run one generated module on all three engines."""

    def run_tool(self, root, *arguments):
        return subprocess.run(
            list(map(str, arguments)), cwd=root, capture_output=True, timeout=300
        )

    def succeed(self, root, *arguments):
        out = self.run_tool(root, *arguments)
        self.assertEqual(out.returncode, 0, (arguments, out.stdout, out.stderr))
        return out.stdout

    def wasm(self, root, source, label):
        site = root / f"web-{label}"
        self.succeed(root, SPX, "build", source, "--target", "web", "-o", site)
        (site / "probe.mjs").write_text(PROBE)
        return self.succeed(site, NODE, "probe.mjs")

    def check_targets(self, zones, version, cases, refusals):
        with tempfile.TemporaryDirectory(prefix="timezone-", dir=TMPDIR) as work:
            root = Path(work).resolve()
            source = root / "zones.spx"
            text, _ = build(zones, version, cases)
            source.write_text(text)
            self.succeed(root, SPX, "fmt", source)
            formatted = source.read_text()
            self.succeed(root, SPX, "fmt", source)
            self.assertEqual(source.read_text(), formatted)
            self.succeed(root, SPX, "check", source)
            for native in ([], ["--native"]):
                with self.subTest(native=native):
                    out = self.succeed(root, SPX, "run", source, *native)
                    self.assertEqual(out, b"0\n")
            self.assertEqual(self.wasm(root, source, "cases"), b"0\n")
            entry = "{\n    verify_cases()\n}"
            self.assertEqual(text.count(entry), 1)
            for number, expression in enumerate(refusals):
                with self.subTest(refusal=expression):
                    probe = root / f"refusal{number}.spx"
                    probe.write_text(text.replace(entry, f"{{\n    {expression}\n}}"))
                    self.succeed(root, SPX, "check", probe)
                    for native in ([], ["--native"]):
                        out = self.run_tool(root, SPX, "run", probe, *native)
                        self.assertNotEqual(out.returncode, 0, out.stdout)
                    self.assertEqual(self.wasm(root, probe, number), b"refused\n")


@unittest.skipUnless(TOOLS, "absolute SPX, TMPDIR and NODE required")
class SyntheticTargets(Targets, unittest.TestCase):
    def test_demo_cases_and_refusals_agree(self):
        zone = "key_america_new_york()"
        self.check_targets(
            SYNTHETIC,
            "2026a",
            demo_cases(),
            [
                "to_local(0, 1700000000)",
                f"resolve({zone}, local_time(2024, 11, 3, 1, 30, 0), policy_reject())",
                f"to_local({zone}, {utc(2027, 1, 1, 5)})",
            ],
        )


@unittest.skipUnless(
    TZIF_FILES and TZDB_VERSION, "TZIF_FILES and TZDB_VERSION required"
)
class PinnedFiles(Targets, unittest.TestCase):
    def setUp(self):
        self.zones = generate.read_zones(TZIF_FILES)
        self.assertEqual(set(self.zones), set(SYNTHETIC), "supply the demo zones")

    def test_pinned_rules_match_zoneinfo(self):
        for name, data in self.zones.items():
            with self.subTest(zone=name):
                compare_with_oracle(self, name, data)

    @unittest.skipUnless(TOOLS, "absolute SPX, TMPDIR and NODE required")
    def test_pinned_cases_agree_on_every_target(self):
        for cases in (demo_cases(), oracle_cases(self.zones)):
            self.check_targets(self.zones, TZDB_VERSION, cases, [])


if __name__ == "__main__":
    unittest.main()
