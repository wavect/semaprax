"""Compare structural and annotation admission on pinned upstream groups."""

import argparse
import hashlib
import json
from pathlib import Path
import sys

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import suite  # noqa: E402

g = suite.g
PINS = {
    "unevaluatedItems.json": "f2c32c81fe7904d84b54d1e20b5aa17acf0dc7719e9052fa39b6644e43449eb2",
    "unevaluatedProperties.json": "4f327c9f671266d2a3c23e57fb7b1810285ed9d16750287c7c1dd120f17b5eb2",
}
ROOT = HERE / "upstream/annotations/validation/tests"


def groups():
    for name, digest in sorted(PINS.items()):
        data = (ROOT / name).read_bytes()
        suite.require(hashlib.sha256(data).hexdigest() == digest, name)
        for index, group in enumerate(json.loads(data)["tests"]):
            tag = group.get("compatibility")
            suite.require(
                tag in ("2019", "2020", "=2020", "=2019", "9999"), (name, index, tag)
            )
            if tag in ("2019", "2020", "=2020"):
                yield f"{Path(name).stem}/{index}", group


def admission(raw, **profile):
    try:
        g.Schema(raw, **profile)
        return {"admitted": True}
    except g.Refusal as error:
        return {"admitted": False, "refusal": {"code": error.code, "path": error.path}}


def measure(run):
    records = {}
    counts = {
        "selected": 0,
        "structural_admitted": 0,
        "annotation_admitted": 0,
        "executed": 0,
        "refused": 0,
        "matched": 0,
        "mismatched": 0,
    }
    for key, group in groups():
        raw, values = suite.inputs(group)
        expected = [test["valid"] for test in group["tests"]]
        suite.require(len(expected) > 0 and all(type(x) is bool for x in expected), key)
        old = admission(raw, structural=True)
        new = admission(raw, annotations=True)
        row = {"expected": expected, "structural": old, "annotations": new}
        records[key] = row
        counts["selected"] += len(expected)
        counts["structural_admitted"] += len(expected) if old["admitted"] else 0
        counts["annotation_admitted"] += len(expected) if new["admitted"] else 0
        if not new["admitted"]:
            counts["refused"] += len(expected)
            continue
        codes = []
        for start in range(0, len(values), 9):
            try:
                chunk = values[start : start + 9]
                codes.extend(run(key, start, raw, chunk))
            except Exception as error:
                error.add_note(f"while processing {key}, starting at case {start}")
                raise
        suite.require(len(codes) == len(expected), key)
        suite.require(
            all(type(c) is int and (c == 0 or 3 <= c < 99) for c in codes), key
        )
        row["codes"] = codes
        counts["executed"] += len(codes)
        counts["matched"] += sum(
            (code == 0) == valid for code, valid in zip(codes, expected)
        )
        counts["mismatched"] += sum(
            (code == 0) != valid for code, valid in zip(codes, expected)
        )
    return {
        "revision": suite.REVISION,
        "files": PINS,
        "profile": "semaprax.schema.v4",
        "groups": records,
        "counts": counts,
    }


def check(saved):
    rows = json.loads(saved)["groups"]

    def replay(key, start, raw, chunk):
        codes = rows[key]["codes"]
        suite.require(len(codes) == len(rows[key]["expected"]), key)
        gen = g.Generator(g.Schema(raw, annotations=True))
        gen.source()
        suite.require(all(type(c) is int and c < len(gen.rows) for c in codes), key)
        return codes[start : start + len(chunk)]

    report = measure(replay)
    suite.require(suite.encode(report) == saved, "capture drift")
    suite.require(
        report["counts"]["matched"] == report["counts"]["selected"], "incomplete replay"
    )
    return report


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--compiler", type=Path, required=True)
    parser.add_argument("--scratch", type=Path, required=True)
    args = parser.parse_args()
    suite.require(
        args.compiler.is_absolute() and args.compiler.is_file(),
        "absolute compiler required",
    )
    suite.require(
        args.scratch.is_absolute() and args.scratch.is_dir(),
        "absolute scratch required",
    )
    report = measure(
        lambda key, start, raw, values: suite.execute(
            args.compiler, args.scratch, raw, values, annotations=True
        )
    )
    sys.stdout.buffer.write(suite.encode(report))
    return int(report["counts"]["matched"] != report["counts"]["selected"])


if __name__ == "__main__":
    sys.exit(main())
