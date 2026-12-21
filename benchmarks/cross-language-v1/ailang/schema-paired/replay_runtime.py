"""Replay the pinned upstream sample through the data-driven runtime engine."""

import argparse
import json
from pathlib import Path
import sys
import tempfile

HERE = Path(__file__).resolve().parent
SUITE = HERE.parent / "schema-suite"
ROOT = HERE.parents[3]
sys.path.insert(0, str(SUITE))
sys.path.insert(0, str(ROOT / "scripts/json_schema"))
import annotations  # noqa: E402
import suite  # noqa: E402
from admission import Refusal  # noqa: E402
import runtime_plan  # noqa: E402
import runtime_session  # noqa: E402


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--engine", type=Path, required=True)
    parser.add_argument("--engine-pin", required=True)
    parser.add_argument("--scratch", type=Path, required=True)
    args = parser.parse_args()
    if not args.scratch.is_absolute() or not args.scratch.is_dir():
        parser.error("--scratch must be an existing absolute directory")
    records = {}
    counts = dict(
        selected=0,
        admitted=0,
        refused=0,
        executed=0,
        matched=0,
        mismatched=0,
        execution_failed=0,
    )
    keywords = {}
    refusal_control = None
    # Materialize before execution: missing or modified sources fail before a partial run.
    groups = [("suite/" + key, group) for key, group in suite.groups()]
    groups += [("annotations/" + key, group) for key, group in annotations.groups()]
    with tempfile.TemporaryDirectory(dir=args.scratch) as name:
        work = Path(name)
        try:
            with runtime_session.engine_factory(
                args.engine, args.engine_pin, work
            ) as prepare:
                try:
                    prepare(b'{"unknownKeyword":true}', work)
                except Refusal as error:
                    refusal_control = {"code": error.code, "path": error.path}
        except Exception as error:
            refusal_control = {"execution_error": str(error)}
        for key, group in groups:
            raw, documents = suite.inputs(group)
            expected = [test["valid"] for test in group["tests"]]
            if not all(type(value) is bool for value in expected):
                raise ValueError(f"non-boolean expectation: {key}")
            count = len(documents)
            family = key.split("/")[1]
            tally = keywords.setdefault(
                family,
                dict(
                    selected=0,
                    admitted=0,
                    refused=0,
                    matched=0,
                    mismatched=0,
                    execution_failed=0,
                ),
            )
            counts["selected"] += count
            tally["selected"] += count
            row = records[key] = {"expected": expected}
            try:
                runtime_plan.lower(raw)
            except Refusal as error:
                row["refusal"] = {"code": error.code, "path": error.path}
                counts["refused"] += count
                tally["refused"] += count
                continue
            counts["admitted"] += count
            tally["admitted"] += count
            try:
                # A fresh channel per group stays below its exchange bound.
                with runtime_session.engine_factory(
                    args.engine, args.engine_pin, work
                ) as prepare:
                    session = prepare(raw, work)
                    words = []
                    for start in range(0, count, 32):
                        words.extend(session.run(documents[start : start + 32]))
                if len(words) != count:
                    raise ValueError("result count mismatch")
                if any(not result or result[0] in (1, 2) for result in words):
                    raise ValueError(f"invalid document or runtime limit: {words}")
                actual = [result == [0] for result in words]
                row.update(words=words, actual=actual)
                counts["executed"] += count
                matched = sum(a == b for a, b in zip(actual, expected, strict=True))
                counts["matched"] += matched
                counts["mismatched"] += count - matched
                tally["matched"] += matched
                tally["mismatched"] += count - matched
            except Exception as error:
                row["execution_error"] = f"{type(error).__name__}: {error}"
                counts["execution_failed"] += count
                tally["execution_failed"] += count
    # Pin the execution boundary as well as the fixtures. A regression that
    # refuses an entire family must never improve the reported pass rate.
    expected_refusals = {key for key, _ in groups if key.startswith("annotations/")} | {
        "suite/not/8"
    }
    refusals = {key: row["refusal"] for key, row in records.items() if "refusal" in row}
    success = (
        refusal_control == {"code": "keyword", "path": "/unknownKeyword"}
        and counts["selected"] == 354
        and counts["matched"] == 147
        and refusals.keys() == expected_refusals
        and all(reason["code"] == "runtime-keyword" for reason in refusals.values())
        and counts["mismatched"] == 0
        and counts["execution_failed"] == 0
        and counts["selected"] == counts["refused"] + counts["executed"]
    )
    report = dict(
        revision=suite.REVISION,
        suite_pins=suite.PINS,
        annotation_pins=annotations.PINS,
        engine_pin=args.engine_pin,
        counts=counts,
        keywords=keywords,
        groups=records,
        unknown_keyword=refusal_control,
        success=success,
    )
    print(json.dumps(report, indent=2, sort_keys=True))
    return 0 if success else 1


if __name__ == "__main__":
    sys.exit(main())
