"""Focused native recording check and overhead samples. Run with Python -IB."""
import argparse
from copy import deepcopy
from pathlib import Path
import platform
import sys
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
import schedule
from recording import compare, decode, digest, encode, require, seal, validate
from explore import explore
import test_replay

FAILURE = """module schedule.failure;
@id("left") fn left(n: i64) -> i64 { 4 / n }
@id("right") fn right(n: i64) -> i64 { 5 % n }
@id("combine") fn combine(a: i64, b: i64) -> i64 { a + b }
@id("main") fn main() -> i64 {
    tasks {
        let a = left(0);
        let b = right(0);
        let total = combine(a, b);
        join total
    }
}
"""


def refuse(reason, fn, *args):
    try:
        fn(*args)
    except ValueError as error:
        if reason in str(error):
            return
        raise
    raise AssertionError(f"missing rejection for {reason}")


def check_trace(record):
    for key, value, reason in [
        ("events", record["events"][:-1], "schedule ends"),
        ("events", record["events"][:2] + record["events"][1:], "event 2"),
        ("events", [record["events"][0]] * 133, "event budget"),
        ("wakes", [[1, 0, 1]] * 1025, "wait budget"),
        ("wakes", [[1, record["events"][1][3], -1]], "wait edge 0"),
        ("schema", "unknown", "unsupported"), ("providers", "live", "unsupported"),
        ("workers", True, "workers"), ("schedule", "0" * 64, "digest mismatch"),
        ("payload", "example", "unexpected fields"),
    ]:
        refuse(reason, validate, dict(record, **{key: value}))
    refuse("duplicate key", decode, b'{"events":[],"events":[]}')
    refuse("byte limit", decode, b" " * 65537)
    bad = deepcopy(record)
    bad["events"][2][3] ^= 1
    refuse("event 2", validate, seal(bad))
    require(all(compare(record, decode(encode(record))).values()), "round trip mismatch")


def check_model():
    case = explore([0, 0, 3], 2, [0, 1])
    require(case["coverage"]["exhaustive"] and case["verified"]["schedules"] == 3,
            "incomplete competing failure exploration")
    deadlines = [item["deadlines"] for item in case["schedules"]]
    require(sum(row["races"] for row in deadlines) == 13 and
            all(row["outcomes"]["timeout"] and row["outcomes"]["failure"] for row in deadlines),
            "missing deadline races")
    success = explore([0], 1, [])["schedules"][0]["deadlines"]
    require(success["outcomes"]["success"] == 1, "deadline replaced success")
    for item in case["faults"].values():
        require(item["reduced"]["locally_minimal"], "unreduced witness")
    for bound in ("max_schedules", "max_steps"):
        require(explore([0, 0, 3], 2, [], **{bound: 1})["coverage"]["stopped_by"] == bound,
                "missing exploration bound")
    require(explore([0, 1], 2, [0, 1])["faults"]["first_settled_failure"]["status"]
            == "impossible", "dependent failures cannot race")
    third = explore([0, 1, 1, 0], 2, [1, 2, 3])["faults"]["first_settled_failure"]
    chosen = third["original"]["faulty_outcome"]["task"]
    require(third["reduced"]["original_tasks"] == [1, chosen], "wrong racing pair")
    return case


def native(options, root, source, failure):
    options.source = root / "input.spx"
    options.source.write_text(source)
    plain, forced = root / "plain_build", root / "forced_build"
    plain.mkdir()
    forced.mkdir()
    metadata = schedule.build(options, plain)
    record, first = schedule.capture(plain, metadata)
    check_trace(record)
    report = validate(record)
    require(report["first_failure"] == (0 if failure else len(record["dependencies"])),
            "wrong native failure")
    samples = []
    for index in range(2 if failure else 6):
        other, times = schedule.capture(plain, metadata, reverse=bool(index % 2))
        comparison = compare(record, other)
        require(comparison["same_result"], "unstable result across launches")
        samples.append(dict(times, **comparison, trace_bytes=len(encode(other))))
    options.source.write_text(source + "\n")
    refuse("stale source", schedule.build, options, forced, record)
    options.source.write_text(source)
    schedule.build(options, forced, record)
    result, _, elapsed = schedule.observe(forced / "forced")
    require(result == record["result"], "wrong native replay result")
    if failure:
        # Force the opposite settlement order, including a failure after
        # cancellation, against real callbacks of this same checked program.
        from test_replay import COMPETING
        raced = seal(dict(record, events=COMPETING, started=1, wakes=[]))
        race_dir = root / "race"
        race_dir.mkdir()
        schedule.build(options, race_dir, raced)
        require(schedule.observe(race_dir / "forced")[0] == record["result"],
                "competing failures changed the selected outcome")
        # A re-sealed valid success schedule for the same graph must still
        # diverge on the first real division, even with matching inputs.
        rows = [list(row) for row in COMPETING[:3]]
        rows += [
            [3, "success", 0, 0, 4, 0, 2, 3], [4, "success", 1, 0, 4, 1, 1, 3],
            [5, "dispatch", 2, 4, 4, 3, 0, 3], [6, "drain", -1, 0, 0, 3, 1, 3],
            [7, "success", 2, 0, 0, 3, 1, 3], [8, "join", -1, 0, 0, 7, 0, 3],
            [9, "cleanup", 2, 0, 0, 7, 0, 3], [10, "cleanup", 1, 0, 0, 7, 0, 3],
            [11, "cleanup", 0, 0, 0, 7, 0, 3], [12, "close", -1, 0, 0, 7, 0, 3],
        ]
        altered = seal(dict(record, events=rows, started=1, wakes=[[4, 0, 1], [7, 0, -1]]))
        require(compare(record, altered) == dict(same_result=True, same_schedule=False),
                "schedule and result conflated")
        variant = root / "altered"
        variant.mkdir()
        schedule.build(options, variant, altered)
        refuse("event 3", schedule.observe, variant / "forced")
    return dict(first_pair_ns=first, pairs=samples, forced_ns=elapsed, recording=record)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("compiler", "clang", "scratch"):
        parser.add_argument("--" + name, type=Path, required=True)
    options = parser.parse_args()
    suite = unittest.defaultTestLoader.loadTestsFromModule(test_replay)
    require(unittest.TextTestRunner().run(suite).wasSuccessful(), "replay tests failed")
    receipt = dict(host=platform.platform(), model=check_model())
    case = schedule.measure.generate("wide", 200000)
    for name, source, workers in [("wide", case.task_source, 4), ("failure", FAILURE, 2)]:
        with tempfile.TemporaryDirectory(dir=options.scratch.resolve()) as path:
            options.workers = workers
            receipt[name] = native(options, Path(path), source, name == "failure")
    expected = digest(encode([0, f"{case.expected}\n", ""]))
    require(receipt["wide"]["recording"]["result"] == expected, "wrong reference output")
    print(encode(receipt).decode())


if __name__ == "__main__":
    main()
