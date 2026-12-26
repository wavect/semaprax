"""python3 -IB range_capture.py DRIVER OUTPUT

Run the trusted Rust test exporter and write one Lean replay file. Compile
OUTPUT separately with the matching RangeReplay and RangeWords libraries.
"""

import argparse
import os
from pathlib import Path
import re
import runpy
import subprocess
import tempfile


# R = raw instruction, C = checked. Order is the HIR walk, not span order.
MASKS = {
    "omission": "C",
    "underflow": "C",
    "cycle": "CC",
    "remainder": "RR",
    "mutual": "C",
    "depth": "RR",
    "cold": "RC",
    "warm": "RR",
    "counter": "RRC",
    "counter_write": "RCC",
    "copy_write": "RCC",
    "unsigned_counter": "RRC",
    "unsigned_counter_write": "RCC",
    "unsigned_copy_write": "RCC",
    "nested": "C",
    "branch": "C",
}
ROWS = "private def rows : List Decision := [\n"
ROW = re.compile(r"  ⟨(?:true|false), \.(?:add|sub|mul|div|rem), .+, (true|false)⟩,?")
STORE = "[(.expr (.literal (9223372036854775807)))]"


def replay(name: str, source: str, text: str) -> tuple[str, str]:
    span = "unsigned" if "fn probe() -> usize" in source else "signed"
    command = f"verify 256 {span} defs"
    guard = f"#guard {command} rows"
    defs, separator, body = text.strip().partition(ROWS)
    data, end, check = body.partition("\n]\n")
    if (
        not defs.startswith("private def defs : Inventory")
        or not separator
        or not end
        or check.strip() != guard
    ):
        raise ValueError(f"{name}: malformed inventory, rows or guard")

    rows = data.splitlines()
    mask = ""
    guards = []
    for index, row in enumerate(rows):
        match = ROW.fullmatch(row)
        if not match:
            raise ValueError(f"{name}: malformed decision {row!r}")
        raw = match[1] == "true"
        mask += "R" if raw else "C"
        # Retain every preceding decision and its cache effects. Flip only
        # the last field of one row, leaving the guard and operands intact.
        changed = rows.copy()
        changed[index] = row[:match.start(1)] + str(not raw).lower() + row[match.end(1):]
        guards.append(f"#guard !({command} [\n" + "\n".join(changed) + "\n])")
    if not mask or mask != MASKS[name]:
        raise ValueError(f"{name}: expected {MASKS[name]}, got {mask!r}")
    return mask, "\n".join([text.strip(), *guards])


def capture(driver: Path, output: Path) -> None:
    # Isolated Python (-I) does not add the script directory to sys.path.
    fixtures = runpy.run_path(str(Path(__file__).with_name("range_fixtures.py")))
    cases = fixtures["cases"]()
    if cases.keys() != MASKS.keys():
        raise ValueError("fixture names differ from the expected inventory")
    parts = [
        "import RangeReplay\nimport RangeWords",
        "open RangeReplay RangeExpression RangeBinding RangeWords",
    ]
    masks = {}
    with tempfile.TemporaryDirectory(prefix="range-", dir=output.parent) as scratch:
        root = Path(scratch)
        for name, source in {**cases, "unsupported": fixtures["unsupported"]()}.items():
            (root / f"{name}.spx").write_text(source, encoding="utf-8")
        subprocess.run(
            [str(driver), "--test-threads=1", "range_walk::", "export_"],
            env={**os.environ, "RANGE_CASES": str(root)}, check=True,
        )
        if {path.stem for path in root.glob("*.txt")} != cases.keys():
            raise ValueError("missing or unexpected exports, including unsupported calls")
        for index, (name, source) in enumerate(cases.items()):
            text = (root / f"{name}.txt").read_text(encoding="utf-8")
            masks[name], block = replay(name, source, text)
            parts.append(f"-- {name}\nnamespace Case{index}\n{block}\nend Case{index}")
            if name == "omission":
                guard = "#guard verify 256 signed defs rows"
                if text.count(STORE) != 1 or text.count(guard) != 1:
                    raise ValueError("omission: expected exactly one MAX store and guard")
                missing = text.strip().replace(STORE, "[]").replace(
                    guard, "#guard !(verify 256 signed defs rows)"
                )
                extra = f"Case{len(cases)}"
                parts.append(f"-- omitted store\nnamespace {extra}\n{missing}\nend {extra}")
        if masks["cold"] == masks["warm"]:
            raise ValueError("the cache did not change the cutoff decision")
        staged = root / "capture.lean"
        staged.write_text("\n\n".join(parts) + "\n", encoding="utf-8")
        staged.replace(output)

    count = sum(map(len, masks.values()))
    print(f"{len(cases)} cases, {count} decisions, {count} flips, 1 omitted store")
    print(" ".join(f"{name}={mask}" for name, mask in masks.items()))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("driver", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    capture(args.driver.resolve(strict=True), args.output.absolute())
