"""Measure reuse of immutable string searches on the pinned delimiter inputs."""

import argparse
import hashlib
import json
from pathlib import Path
import re
import subprocess
import sys
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parent))
import delimiter
from packed_reads import identity, require

UNITS = {
    "before": dict(
        size=68081,
        sha256="c0d2912e9a599866979cd6a31ce5bee4780f7fa161156af5b0530923bd6592d8",
    ),
    "after": dict(
        size=69722,
        sha256="68aa94a924930102c70aa00002148f0d51cdefd8fca32e7fe3a652e3e0afeff6",
    ),
    "bend": dict(
        size=80255,
        sha256="456be147ebe6c13f6e8869231c3f34225558a47a796cd206290043c49e65cec6",
    ),
}


def check_search(before, after):
    for name, data in (("before", before), ("after", after)):
        require(
            hashlib.sha256(data).hexdigest() == UNITS[name]["sha256"],
            "unexpected C unit",
        )
    init = (
        b"    spx_find_interval_v1 __attribute__((unused)) spx_find_range_12 = {0};\n"
    )
    require(
        after.count(init + b"    for (;;) {") == 1
        and after.count(b"= spx_string_find_interval_v1(spx_ctx,") == 1,
        "missing loop-local interval",
    )
    # Remove the pinned helper and undo just the additional local and call.
    first = after.index(b"/* One immutable pair and one loop invocation.")
    tail = after.index(b"#include <limits.h>", first)
    prefix, loop = (after[:first] + after[tail:]).split(init)
    loop = loop.replace(
        b"spx_string_find_interval_v1(", b"spx_string_find_v1("
    ).replace(b", &spx_find_range_12);", b");")

    def undo_shift(match):
        n = int(match[2])
        return match[1] + str(n - 1).encode() if n > 12 else match[0]

    require(
        prefix + re.sub(rb"(spx_(?:internal|local)_)([0-9]+)", undo_shift, loop)
        == before,
        "unrelated change in emitted code",
    )


def capture(args):
    runner = identity(Path(__file__))
    # Reuse the exact single-process timing driver recorded in the older
    # receipt. Only the expected difference in generated C changes.
    with patch.object(delimiter, "check_search", check_search):
        report = delimiter.capture(args)
    require(runner == identity(Path(__file__)), "interval runner drift")
    require(
        all(
            report["arms"][name]["translation_unit"] == unit
            for name, unit in UNITS.items()
        ),
        "unit drift",
    )
    report["tools"]["core"] = report["tools"]["runner"]
    report["tools"]["runner"] = runner
    report["schema"] = "semaprax.delimiter-interval.native.v1"
    return report


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("scratch", "bend", "bun", "emitter", "before"):
        parser.add_argument("--" + name, type=Path, required=True)
    try:
        print(
            json.dumps(
                capture(parser.parse_args()), sort_keys=True, separators=(",", ":")
            )
        )
    except (ValueError, OSError, subprocess.SubprocessError) as error:
        sys.exit(str(error))
