"""Measure checked text lookups and appointment round trips with explicit zone inputs."""

import argparse
import hashlib
import json
from pathlib import Path
import platform
import shutil
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))

import generate  # noqa: E402

NAMES = [
    "America/New_York",
    "Australia/Lord_Howe",
    "Pacific/Apia",
    "Asia/Kathmandu",
    "America/Edmonton",
    "America/Montreal",
    "America/Winnipeg",
    "Europe/Amsterdam",
]
YEARS = "1969..2026"
ENTRY = """
@id("bench.main")
fn main() -> i64
    uses { process.args.read }
{
    let name = arg_utf8(0usize);
    let mode = arg_utf8(1usize);
    let entered = arg_utf8(2usize);
    if str_starts_with(mode, str"control") { if str_len_bytes(name) == 16 && str_len_bytes(entered) == 32 { 0 } else { 1 } } else { if str_starts_with(mode, str"lookup") { if zone_named(name) == key_america_new_york() { 0 } else { 2 } } else { let saved = submit(name, entered, policy_later()); let displayed = reopen(name, saved); if saved.fault == 0 && saved.milliseconds == 1730615400007 && displayed == "2024-11-03T01:30:00.007-0500 EST" { 0 } else { 3 } } }
}
"""


def measure(compiler, node, zones, version):
    pins = generate.make_pins(version, zones)
    source, metadata = generate.generate("app.zones", YEARS, pins, zones, text=True)
    schedule = (
        (HERE / "schedule.spx.in").read_text().split('@id("schedule.example")')[0]
    )
    with tempfile.TemporaryDirectory() as work:
        root = Path(work)
        path, site = root / "probe.spx", root / "site"
        path.write_text(
            source.replace(
                "module app.zones;",
                "module app.zones;\n\npermit { process.args.read }",
                1,
            )
            + schedule
            + ENTRY
        )
        subprocess.run(
            [compiler, "build", path, "--target", "web", "-o", site],
            check=True,
            stdout=sys.stderr,
            timeout=180,
        )
        shutil.copyfile(HERE / "probe.mjs", site / "probe.mjs")
        result = subprocess.run(
            [node, "probe.mjs"],
            cwd=site,
            check=True,
            stdout=subprocess.PIPE,
            timeout=180,
        )
    return {
        "count": len(zones),
        "module_bytes": metadata["source_bytes"],
        "rules_sha256": metadata["rules_sha256"],
        **json.loads(result.stdout),
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--compiler", required=True)
    parser.add_argument("--node", required=True)
    parser.add_argument("--zone", action="append", required=True, metavar="NAME=PATH")
    parser.add_argument("--pins", required=True)
    args = parser.parse_args()
    zones = generate.read_zones(args.zone)
    pins = generate.load_json(
        args.pins, generate.PINS_SCHEMA, ["tzdb_version", "zones"]
    )
    generate.check_pins(pins, zones)
    if set(zones) != set(NAMES):
        parser.error(f"provide each of {NAMES}")
    with open(args.compiler, "rb") as binary:
        compiler_hash = hashlib.file_digest(binary, "sha256").hexdigest()
    report = {
        "pins": pins,
        "order": NAMES,
        "years": YEARS,
        "platform": platform.platform(),
        "compiler_sha256": compiler_hash,
        "samples": [],
    }
    for count in (1, 4, 8):
        selected = {name: zones[name] for name in NAMES[:count]}
        report["samples"].append(
            measure(args.compiler, args.node, selected, pins["tzdb_version"])
        )
    print(json.dumps(report, indent=2, sort_keys=True))


if __name__ == "__main__":
    main()
