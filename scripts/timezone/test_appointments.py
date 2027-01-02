"""Cross-engine appointment form checks using independent zoneinfo readers."""

from datetime import datetime, timedelta, timezone
from io import BytesIO
import json
import os
from pathlib import Path
import tempfile
import unittest
from zoneinfo import ZoneInfo

import generate
from test_timezone import (
    SPX,
    TMPDIR,
    TOOLS,
    TZDB_VERSION,
    TZIF_FILES,
    SYNTHETIC,
    Targets,
    tzif,
    utc,
)
from tzif import ZoneError

HERE = Path(__file__).resolve().parent
NY = "America/New_York"
HOWE = "Australia/Lord_Howe"
APIA = "Pacific/Apia"
BASE = "%Y-%m-%dT%H:%M:%S"
FULL = BASE + ".%L%z %Z"
YEARS = "1969..2026"
EPOCH = datetime(1970, 1, 1, tzinfo=timezone.utc)
SCHEDULE = (HERE / "schedule.spx.in").read_text()
ZONES = {
    NY: SYNTHETIC[NY],
    HOWE: SYNTHETIC[HOWE],
    APIA: tzif(
        [(utc(2011, 12, 30, 10), 1)],
        [(-36000, 0, "-10"), (50400, 0, "+14")],
        "<+14>-14",
    ),
    "Asia/Kathmandu": SYNTHETIC["Asia/Kathmandu"],
}


def rules(zones, version):
    pins = generate.make_pins(version, zones)
    return generate.generate("app.zones", YEARS, pins, zones, text=True)


class Generation(unittest.TestCase):
    def test_text_selection(self):
        text, metadata = rules(ZONES, "2026a")
        self.assertEqual(
            (text, metadata), rules(dict(reversed(list(ZONES.items()))), "2026a")
        )
        scalar, original = generate.generate(
            "app.zones", YEARS, generate.make_pins("2026a", ZONES), ZONES
        )
        self.assertNotIn("fn parse_appointment(", scalar)
        self.assertNotIn("{{", text)
        self.assertEqual(original["rules_identity"], metadata["rules_identity"])
        self.assertEqual(metadata["source_sha256"], generate.sha256(text.encode()))
        for file in ("parse.spx.in", "format.spx.in", "text.spx.in"):
            self.assertEqual(
                metadata["text_templates"][file],
                generate.sha256((HERE / file).read_bytes()),
            )
        for name in ('Bad"Name', "A" * 129):
            with self.assertRaises(ZoneError):
                rules({name: ZONES[NY]}, "2026a")


def comparisons(zones):
    readers = {
        name: ZoneInfo.from_file(BytesIO(data), key=name)
        for name, data in zones.items()
    }
    checks = ["schedule_example()"]

    def rendered(name, ms, layout):
        local = (EPOCH + timedelta(milliseconds=ms)).astimezone(readers[name])
        return local.strftime(layout.replace("%L", f"{local.microsecond // 1000:03}"))

    def check(name, entered, layout, policy, expected=0, fault=0):
        label = f"str{json.dumps(name)}"
        args = f'{label}, str"{entered}", str"{layout}", {policy}'
        checks.append(f"accepts({args}, {expected}, {fault})")

    # Round-trip both sides of each discontinuity, with the oracle selecting
    # the correct pass of any repeated local time.
    for name, transition in (
        (NY, utc(2024, 3, 10, 7)),
        (NY, utc(2024, 11, 3, 6)),
        (HOWE, utc(2024, 4, 6, 15)),
        (HOWE, utc(2024, 10, 5, 15, 30)),
        (APIA, utc(2011, 12, 30, 10)),
    ):
        for milliseconds in (transition * 1000 - 1, transition * 1000):
            local = (EPOCH + timedelta(milliseconds=milliseconds)).astimezone(
                readers[name]
            )
            text = rendered(name, milliseconds, FULL)
            check(name, text, FULL, 2 if local.fold else 1, milliseconds)
            checks.append(
                f'format_appointment(str"{name}", {milliseconds}, str"{FULL}") == "{text}"'
            )

    for flags in range(8):
        layout = (
            BASE
            + (".%L" if flags & 1 else "")
            + ("%z" if flags & 2 else "")
            + (" %Z" if flags & 4 else "")
        )
        name = "Asia/Kathmandu" if flags < 4 else NY
        ms = 1709222399007 if flags < 4 else -1
        text = rendered(name, ms, layout)
        check(name, text, layout, 0, ms if flags & 1 else ms // 1000 * 1000)
        checks.append(
            f'format_appointment(str"{name}", {ms}, str"{layout}") == "{text}"'
        )

    for name, wall in (
        (NY, "2024-03-10T02:05:00"),
        (NY, "2024-11-03T01:05:00"),
        (HOWE, "2024-10-06T02:10:00"),
        (APIA, "2011-12-30T12:00:00"),
    ):
        local = datetime.fromisoformat(wall).replace(tzinfo=readers[name])
        options = [int(local.replace(fold=fold).timestamp()) * 1000 for fold in (0, 1)]
        check(name, wall, BASE, 0, fault=5)
        for policy, value in enumerate((min(options), max(options), options[0]), 1):
            check(name, wall, BASE, policy, value)

    good = "2024-01-02T03:04:05"
    for malformed in (
        good + "!",
        good[:-1],
        good.replace("T", " "),
        "x" * 65,
        "é" + good[1:],
    ):
        check(NY, malformed, BASE, 0, fault=3)
    check(NY, good + ".12", BASE + ".%L", 0, fault=3)
    check(NY, good + "-0060", BASE + "%z", 0, fault=3)
    check(NY, good + "-0400", BASE + "%z", 0, fault=7)
    check(NY, good + " EDT", BASE + " %Z", 0, fault=8)
    check("", good + " CST", BASE + " %Z", 0, fault=6)
    check("america/New_York", good, BASE, 0, fault=1)
    check(NY, good, "%Q", 0, fault=2)
    check(NY, good, BASE, 4, fault=5)
    check(NY, "1968-12-31T23:59:59", BASE, 0, fault=4)
    check(NY, "2023-02-29T12:00:00", BASE, 0, fault=4)
    check(NY, "2024-11-03T01:05:00-0400", BASE + "%z", 2, fault=7)
    checks += [
        f'format_fault(str"{NY}", -9223372036854775808, str"{BASE}") == 4',
        f'format_fault(str"{NY}", 9223372036854775807, str"{BASE}") == 4',
        f'format_fault(str"{NY}", 0, str"%Q") == 2',
        f'format_appointment(str"Missing", 0, str"{BASE}") == ""',
    ]
    if "Test/Seconds" in zones:
        check("Test/Seconds", good + "+0000", BASE + "%z", 0, fault=7)
        checks.append(f'format_fault(str"Test/Seconds", 0, str"{BASE}%z") == 7')
        checks.append(
            f'format_appointment(str"Test/Seconds", 0, str"{BASE} %Z") == "1970-01-01T00:00:17 LMT"'
        )
    return checks


def program(text, checks):
    helper = """
@id("tests.accepts")
fn accepts(name: borrow str, entered: borrow str, layout: borrow str, policy: i64, ms: i64, fault: i64) -> bool
{
    let parsed = parse_appointment(name, entered, layout, policy);
    parsed.fault == fault && parsed.milliseconds == ms && parsed.identity == rules_identity() && parsed.zone == zone_named(name)
}
"""
    body = "\n    ".join(
        f"if failed == 0 && !({expr}) {{ failed = {i}; }}"
        for i, expr in enumerate(checks, 1)
    )
    return (
        text
        + SCHEDULE.split('@id("schedule.main")')[0]
        + helper
        + generate.function(
            "tests",
            "main",
            "() -> i64",
            "let mut failed = 0;\n    " + body + "\n    failed",
        )
    )


@unittest.skipUnless(TOOLS, "absolute SPX, TMPDIR and NODE required")
class Appointments(Targets, unittest.TestCase):
    def verify(self, zones, version):
        text, metadata = rules(zones, version)
        checks = comparisons(zones)
        with tempfile.TemporaryDirectory(dir=TMPDIR) as tmp:
            root = Path(tmp)
            source = root / "schedule.spx"
            source.write_text(program(text, checks))
            self.succeed(root, SPX, "fmt", source)
            formatted = source.read_bytes()
            self.succeed(root, SPX, "fmt", source)
            self.assertEqual(source.read_bytes(), formatted)
            for engine in ("interpreter", "native", "wasm"):
                with self.subTest(engine=engine):
                    if engine == "wasm":
                        result = self.wasm(root, source, "appointments")
                    else:
                        args = (
                            ["--native"]
                            if engine == "native"
                            else ["--max-steps", "5000000"]
                        )
                        result = self.succeed(root, SPX, "run", source, *args)
                    index = int(result)
                    self.assertEqual(
                        index,
                        0,
                        checks[index - 1] if 0 < index <= len(checks) else result,
                    )
            print(
                f"{len(checks)} comparisons per engine, rules {metadata['rules_sha256']}"
            )

    def test_synthetic(self):
        self.verify(
            {**ZONES, "Test/Seconds": tzif([], [(17, 0, "LMT")], "LMT-0:00:17")},
            "2026a",
        )

    @unittest.skipUnless(
        TZIF_FILES and TZDB_VERSION and os.environ.get("TZIF_APIA"),
        "pinned zone files required",
    )
    def test_pinned(self):
        supplied = generate.read_zones(
            TZIF_FILES + [f"{APIA}={os.environ['TZIF_APIA']}"]
        )
        self.verify({name: supplied[name] for name in ZONES}, TZDB_VERSION)
